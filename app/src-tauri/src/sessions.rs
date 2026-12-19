//! The app's runs: start a message in a chat, stop it, answer its approvals, and attach a view to
//! it. Knows nothing of Tauri. Reading and renaming saved chats is in `catalog`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lm_core::agent::Agent;
use lm_core::conversation::Conversation;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use lm_core::setup::{SetupOptions, setup};
use lm_store::{ConversationId, Store, title_from_goal};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};
use ts_rs::TS;

use crate::approvals::Approvals;
use crate::error::AppError;
use crate::pump::{self, PumpSpec, Sink};
use crate::run::{self, Live, Registry};

/// What the stream keeps.
pub struct StreamOptions {
    /// How many events a subscriber may fall behind by before it lags.
    pub capacity: usize,
    /// Test seam: makes every approval request panic, so a test can check that a run which
    /// panics still closes.
    #[doc(hidden)]
    pub panic_on_approval: bool,
}

impl Default for StreamOptions {
    fn default() -> StreamOptions {
        StreamOptions {
            capacity: lm_core::events::STREAM_CAPACITY,
            panic_on_approval: false,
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

/// An agent built for one message, and the conversation it continues.
struct Built {
    agent: Agent,
    conv: Conversation,
    conversation: String,
}

impl Sessions {
    pub fn open(store: &Path) -> Result<Sessions, AppError> {
        Sessions::open_with(store, StreamOptions::default())
    }

    pub fn open_with(store: &Path, options: StreamOptions) -> Result<Sessions, AppError> {
        if let Some(parent) = store.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::Store(format!("cannot create {}: {e}", parent.display())))?;
        }
        let opened = Store::open(store)?;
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
        let approvals = Arc::new(Approvals::new(self.shared.options.panic_on_approval));
        let claim = match &a.conversation {
            Some(id) => Some(self.shared.registry.claim(id, approvals.clone())?),
            None => None,
        };
        let goal = a.goal.clone();
        let built = self
            .build(config_dir.to_path_buf(), a, approvals.clone())
            .await?;
        let turn = built.conv.turns + 1;
        let run = match claim {
            Some(claim) => claim.keep(),
            None => self.shared.registry.insert(&built.conversation, approvals),
        };

        let agent = Arc::new(built.agent);
        let rx = agent.subscribe();
        run.set_live(Live {
            turn,
            agent: Arc::downgrade(&agent),
        });
        let (announce, first) = oneshot::channel();
        pump::spawn(PumpSpec {
            rx,
            sink,
            store: self.shared.store.clone(),
            run: run.clone(),
            conversation: built.conversation.clone(),
            turn,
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

    pub async fn answer(
        &self,
        conversation: &str,
        call_id: &str,
        a: ApprovalAnswer,
    ) -> Result<(), AppError> {
        let run = self
            .shared
            .registry
            .find(conversation)
            .ok_or(AppError::NotRunning)?;
        run.approvals.answer(call_id, a).await
    }

    /// Sends the running turn to `sink` from its first stored event, then live. Must be called
    /// inside a Tokio runtime, since it starts the sink's pump.
    pub fn attach(&self, conversation: &str, sink: Arc<dyn Sink>) -> Result<(), AppError> {
        let run = self
            .shared
            .registry
            .find(conversation)
            .ok_or(AppError::NotRunning)?;
        let (turn, agent) = run.live().ok_or(AppError::NotRunning)?;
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
            replay: true,
            announce: None,
        });
        Ok(())
    }

    /// The conversations with a run in progress, sorted.
    pub fn running(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .shared
            .registry
            .all()
            .iter()
            .map(|r| r.conversation.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Cancels every run and waits up to `wait` for each to free its slot. Returns how many are
    /// still running after that.
    pub async fn stop_all(&self, wait: Duration) -> usize {
        let runs = self.shared.registry.all();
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

    /// Everything `start` needs that blocks (files, SQLite) is done off the runtime's threads.
    async fn build(
        &self,
        config_dir: PathBuf,
        a: StartArgs,
        approvals: Arc<Approvals>,
    ) -> Result<Built, AppError> {
        let shared = self.shared.clone();
        tokio::task::spawn_blocking(move || build_agent(&shared, &config_dir, a, approvals))
            .await
            .map_err(|_| AppError::Setup("Labmate couldn't prepare this chat.".into()))?
    }
}

fn build_agent(
    shared: &Shared,
    config_dir: &Path,
    a: StartArgs,
    approvals: Arc<Approvals>,
) -> Result<Built, AppError> {
    let (workspace, resume) = match &a.conversation {
        Some(id) => {
            let key = ConversationId(id.clone());
            let (row, _) = shared
                .store
                .conversation(&key)?
                .ok_or_else(|| AppError::NotFound(id.clone()))?;
            if !Path::new(&row.workspace).is_dir() {
                return Err(AppError::FolderMissing(row.workspace));
            }
            (None, Some(id.clone()))
        }
        None => {
            if !a.workspace.is_dir() {
                return Err(AppError::NewFolderMissing(
                    a.workspace.display().to_string(),
                ));
            }
            (Some(a.workspace.clone()), None)
        }
    };
    let setup = setup(&SetupOptions {
        workspace,
        model: Some(a.model.clone()),
        config_dir: config_dir.to_path_buf(),
        store_path: shared.store_path.clone(),
        deadline_s: None,
        sets: Vec::new(),
        permission: Some(a.mode),
        default_mode: a.mode,
        turn_budget: a.turn_budget,
        resume,
    })?;
    let mode = setup.mode;
    let agent = setup.agent;
    let (conversation, conv) = match a.conversation {
        Some(id) => {
            let conv = agent.resume(&id, mode)?;
            (id, conv)
        }
        None => {
            // The chat's row is made here, not by the first turn, so the conversation's id is
            // known before the run starts: a pump that falls behind can always find its turn.
            let id = shared
                .store
                .new_conversation(
                    &title_from_goal(&a.goal),
                    &setup.workspace.display().to_string(),
                    &a.model,
                )
                .map_err(|_| AppError::CannotSave(shared.store_path.display().to_string()))?;
            let conv = agent.resume(&id.0, mode)?;
            (id.0, conv)
        }
    };
    let agent = agent
        .with_approver(approvals)
        .with_stream_capacity(shared.options.capacity);
    Ok(Built {
        agent,
        conv,
        conversation,
    })
}
