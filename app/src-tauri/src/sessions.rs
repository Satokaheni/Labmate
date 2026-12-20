//! The app's runs: start a message in a chat, stop it, answer its approvals, and attach a view to
//! it. Knows nothing of Tauri. Reading and renaming saved chats is in `catalog`; building the
//! agent for a message is in `build`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use lm_store::Store;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};
use ts_rs::TS;

use crate::approvals::Approvals;
use crate::build::{build_agent, refused_new_chat};
use crate::error::{AppError, from_store};
use crate::pump::{self, PumpSpec, Sink};
use crate::run::{self, Live, Registry};

/// What the stream keeps.
pub struct StreamOptions {
    /// How many events a subscriber may fall behind by before it lags.
    pub capacity: usize,
}

impl Default for StreamOptions {
    fn default() -> StreamOptions {
        StreamOptions {
            capacity: lm_core::events::STREAM_CAPACITY,
        }
    }
}

/// One message to send. `conversation` is `None` for a new chat. For an existing chat the
/// recorded folder is used, and `workspace` is ignored.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct StartArgs {
    pub conversation: Option<String>,
    #[ts(type = "string")]
    pub workspace: PathBuf,
    pub goal: String,
    pub model: String,
    pub turn_budget: Option<u32>,
    #[ts(type = "\"read-only\" | \"workspace-write\" | \"full-access\"")]
    pub mode: PermissionMode,
}

/// The run that a start began.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Started {
    pub conversation: String,
    pub session: String,
    pub turn: u32,
}

#[derive(Clone)]
pub struct Sessions {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    pub store: Arc<Store>,
    pub store_path: PathBuf,
    pub options: StreamOptions,
    pub registry: Arc<Registry>,
}

impl Sessions {
    pub fn open(store: &Path) -> Result<Sessions, AppError> {
        Sessions::open_with(store, StreamOptions::default())
    }

    pub fn open_with(store: &Path, options: StreamOptions) -> Result<Sessions, AppError> {
        if let Some(parent) = store.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| {
                eprintln!("store error: cannot create {}: {e}", parent.display());
                AppError::Store {
                    path: store.display().to_string(),
                }
            })?;
        }
        let opened = Store::open(store).map_err(|e| from_store(e, store))?;
        Ok(Sessions {
            shared: Arc::new(Shared {
                store: Arc::new(opened),
                store_path: store.to_path_buf(),
                options,
                registry: Arc::new(Registry::new()),
            }),
        })
    }

    /// Starts `a` as a run. Returns once the run's first stored event names its session.
    pub async fn start(
        &self,
        config_dir: &Path,
        a: StartArgs,
        sink: Arc<dyn Sink>,
    ) -> Result<Started, AppError> {
        let approvals = Arc::new(Approvals::new());
        // An existing chat's slot is claimed before the build, so a second start is refused
        // while this one is still in setup.
        let claim = match &a.conversation {
            Some(id) => Some(self.shared.registry.claim(id, approvals.clone())?),
            None => None,
        };
        let goal = a.goal.clone();
        let built = {
            let shared = self.shared.clone();
            let config_dir = config_dir.to_path_buf();
            let approvals = approvals.clone();
            tokio::task::spawn_blocking(move || build_agent(&shared, &config_dir, a, approvals))
                .await
                .map_err(|_| AppError::Setup("Labmate couldn't prepare this chat.".into()))??
        };
        let run = match claim {
            Some(claim) => claim.keep(),
            None => match self.shared.registry.claim(&built.conversation, approvals) {
                Ok(claim) => claim.keep(),
                Err(e) => return Err(refused_new_chat(&self.shared, &built.conversation, e)),
            },
        };

        let agent = Arc::new(built.agent);
        let rx = agent.subscribe();
        crate::run::watch_writes(run.clone(), agent.subscribe());
        run.set_live(Live {
            turn: built.turn,
            skip: built.skip.clone(),
            agent: Arc::downgrade(&agent),
        });
        let (announce, first) = oneshot::channel();
        pump::spawn(PumpSpec {
            rx,
            sink,
            store: self.shared.store.clone(),
            run: run.clone(),
            conversation: built.conversation.clone(),
            turn: built.turn,
            skip: built.skip,
            replay: false,
            announce: Some(announce),
        });
        run::spawn(self.shared.registry.clone(), run, agent, built.conv, goal);

        let (session, turn) = first.await.map_err(|_| AppError::EndedBeforeStart)?;
        Ok(Started {
            conversation: built.conversation,
            session,
            turn,
        })
    }

    pub(crate) fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Cancels the run of `conversation`. Returns at once; false when it has no run.
    pub fn stop(&self, conversation: &str) -> bool {
        match self.shared.registry.find(conversation) {
            Some(run) => {
                run.cancel.cancel();
                true
            }
            None => false,
        }
    }

    /// Answers the question for `call_id`. `command` is the command the card showed: the answer
    /// is applied only to a question about that same command.
    pub async fn answer(
        &self,
        conversation: &str,
        call_id: &str,
        command: &str,
        a: ApprovalAnswer,
    ) -> Result<(), AppError> {
        let run = self
            .shared
            .registry
            .find(conversation)
            .ok_or(AppError::NotRunning)?;
        run.approvals.answer(call_id, command, a).await
    }

    /// True while a start or a run holds the chat's slot.
    pub fn busy(&self, conversation: &str) -> bool {
        self.shared.registry.find(conversation).is_some()
    }

    /// Sends the running turn to `sink` from its first stored event, then live. Must be called
    /// inside a Tokio runtime, since it starts the sink's pump.
    pub fn attach(&self, conversation: &str, sink: Arc<dyn Sink>) -> Result<(), AppError> {
        let run = self
            .shared
            .registry
            .find(conversation)
            .ok_or(AppError::NotRunning)?;
        let (turn, skip, agent) = run.live().ok_or(AppError::NotRunning)?;
        // Subscribe before the replay reads the store: anything stored after this point is in
        // the receiver too, and the pump drops what it has already sent.
        let rx = agent.subscribe();
        drop(agent);
        pump::spawn(PumpSpec {
            rx,
            sink,
            store: self.shared.store.clone(),
            run,
            conversation: conversation.to_string(),
            turn,
            skip,
            replay: true,
            announce: None,
        });
        Ok(())
    }

    /// The conversations with a run in progress, sorted. A start still in setup is not listed.
    pub fn running(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .shared
            .registry
            .all()
            .iter()
            .filter(|r| r.is_live())
            .map(|r| r.conversation.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Begins shutdown: cancels every run, refuses new starts, and waits up to `wait` for each
    /// slot to be freed. Returns how many are still running after that.
    pub async fn stop_all(&self, wait: Duration) -> usize {
        let runs = self.shared.registry.close();
        for run in &runs {
            run.cancel.cancel();
        }
        let deadline = Instant::now() + wait;
        let mut unfinished = 0;
        for run in runs {
            let mut done = run.done.subscribe();
            if timeout_at(deadline, done.wait_for(|d| *d)).await.is_err() {
                unfinished += 1;
            }
        }
        unfinished
    }
}
