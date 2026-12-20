//! The agent loop: one goal as a series of model calls and tool calls, every step logged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lm_model::{
    ChatRequest, ChatResponse, Delta, Finish, Message, ModelClient, ModelError, ToolCall, ToolSpec,
    Usage,
};
use lm_store::{ConversationId, EventKind, SessionId, Store, StoreError, title_from_goal};
use lm_tools::{Registry, ToolCtx, ToolOutput, cap, command_preview};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::config::{ContextConfig, HarnessConfig};
use crate::context::{
    Estimator, Facts, Limits, NOT_RUN, TrimReport, TrimRules, count_masked, kept_turns_start,
    place_note, recent_results, replace_with_summary, request_chars, retire_notes, summary_request,
    trim,
};
use crate::conversation::{self, Conversation, ResumeError};
use crate::events::{RunEvent, STREAM_CAPACITY, StoredEvent};
use crate::finish;
use crate::guards::{Guards, LoopSignal, Verdict, workspace_relative};
use crate::keep::{KeptBlock, KeptFiles};
use crate::permissions::{
    Access, AllowList, ApprovalAnswer, ApprovalRequest, Approver, NoApprover, PermissionMode,
    access,
};

const NUDGE: &str = "Reply with a tool call, or call finish with your answer.";
/// How long a tool gets to wind down (kill its process tree) after the deadline cancels it.
const TOOL_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    Blocked,
    Cancelled,
    ModelError,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Done => "done",
            Status::Blocked => "blocked",
            Status::Cancelled => "cancelled",
            Status::ModelError => "model_error",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunStats {
    pub model_calls: u32,
    pub tool_calls: u32,
    pub failed_tool_calls: u32,
    /// Final answers a guard sent back (`refuse` actions only; nudges and stops are logged, not counted).
    pub guard_refusals: u32,
    /// Times the harness trimmed old tool results to make room.
    pub compactions: u32,
    /// Times the harness had the model summarize older history.
    pub summaries: u32,
    pub usage: Usage,
    pub elapsed_s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunResult {
    pub status: Status,
    pub answer: String,
    pub session: SessionId,
    /// The conversation this turn belongs to; `None` if the store could not create it.
    pub conversation: Option<ConversationId>,
    pub stats: RunStats,
    /// True only when the turn's history was saved to the conversation. False for a turn that
    /// lost a race with another writer, one the store couldn't save (a write failed), and one
    /// with no conversation. A turn cut off before it ended is never saved either, but it has no
    /// result to say so: its session stays `running` or `interrupted` in the store.
    pub saved: bool,
}

pub struct Agent {
    model: Box<dyn ModelClient>,
    registry: Registry,
    store: Store,
    cfg: HarnessConfig,
    system_prompt: String,
    model_name: String,
    model_fingerprint: String,
    limits: Option<Limits>,
    summary_prompt: Option<String>,
    events: broadcast::Sender<RunEvent>,
    approver: Arc<dyn Approver>,
}

/// The context budget of one run: its settings, and what it keeps across the turns.
struct CtxRun<'a> {
    /// The model's limits; `None` when context management is off for this run.
    limits: Option<Limits>,
    cfg: &'a ContextConfig,
    /// The workspace path, as text.
    workspace: String,
    /// The stage 2 instruction; `None` turns stage 2 off.
    summary_prompt: Option<&'a str>,
    /// Index of this run's goal message.
    goal_start: usize,
    specs: &'a [ToolSpec],
    est: Estimator,
    facts: Facts,
    /// Call id -> workspace-relative path (as written when outside the workspace), for each successful `read_file` and `read_symbol`.
    read_paths: HashMap<String, String>,
    /// The task's own files, kept in the context note; `None` when keeping is off.
    kept: Option<KeptFiles>,
    /// The estimate when the last pass ended.
    last_pass_end: Option<u64>,
}

/// The prompt room and the compaction thresholds, in estimated tokens.
#[derive(Clone, Copy)]
struct Room {
    limit: u64,
    trigger: u64,
    target: u64,
}

/// The run's clock: wall time since it started, less the time spent waiting for approvals.
/// Deadlines run on `active`; `stats.elapsed_s` stays wall time.
struct Clock {
    started: Instant,
    paused_us: AtomicU64,
}

impl Clock {
    fn new(started: Instant) -> Clock {
        Clock {
            started,
            paused_us: AtomicU64::new(0),
        }
    }
    fn active(&self) -> Duration {
        self.started.elapsed().saturating_sub(self.paused())
    }
    fn paused(&self) -> Duration {
        Duration::from_micros(self.paused_us.load(Ordering::Relaxed))
    }
    fn pause(&self, d: Duration) {
        self.paused_us
            .fetch_add(d.as_micros() as u64, Ordering::Relaxed);
    }
}

/// How a run calls the model: within its deadline, honouring its cancel token, logged and counted.
struct Caller<'a> {
    model: &'a dyn ModelClient,
    /// The run's token, which the deadline also cancels.
    cancel: &'a CancellationToken,
    clock: &'a Clock,
    deadline: Duration,
    log: &'a Log<'a>,
}

/// What the checks before a tool call decided.
enum Gate {
    Run,
    /// The call does not run; this is the error the model sees.
    Deny(String),
    /// The user cancelled the run while the call waited for an answer.
    Cancelled,
}

/// The result of a call the user cancelled the run over.
const CANCELLED_WAITING: &str = "cancelled while waiting for approval";

/// Event logging that never fails the run: the first store error warns on stderr, later ones are silent.
/// Every event is also published on the agent's stream, after it is stored.
struct Log<'a> {
    store: &'a Store,
    session: &'a SessionId,
    conversation: Option<ConversationId>,
    turn: u32,
    events: &'a broadcast::Sender<RunEvent>,
    warned: AtomicBool,
}

impl Log<'_> {
    fn event(&self, kind: EventKind, payload: Value) {
        let copy = payload.clone();
        let seq = match self.store.append(self.session, kind, payload) {
            Ok(seq) => Some(seq),
            Err(e) => {
                self.warn_once(&e);
                None
            }
        };
        // No receivers is normal; a send never waits.
        let _ = self.events.send(RunEvent::Stored(Arc::new(StoredEvent {
            conversation: self.conversation.clone(),
            session: self.session.clone(),
            turn: self.turn,
            seq,
            kind,
            payload: copy,
        })));
    }

    fn delta(&self, delta: Delta) {
        let _ = self.events.send(RunEvent::Delta {
            session: self.session.clone(),
            delta,
        });
    }
}

/// Stable 64-bit FNV-1a hash (hex), stored with each session, of everything that shapes a run:
/// the harness config, the model name and its full settings (no secrets), and the prompt texts.
fn config_hash(
    cfg: &HarnessConfig,
    model_name: &str,
    model_fingerprint: &str,
    system_prompt: &str,
    summary_prompt: Option<&str>,
) -> String {
    let mut text = format!("{cfg:?}|{model_name}|{model_fingerprint}|{system_prompt}");
    if let Some(s) = summary_prompt {
        text.push('|');
        text.push_str(s);
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Why a turn ended the run early.
enum Stop {
    Blocked(String),
    /// A guard ended the run; `answer` is what the model last claimed.
    GuardBlocked {
        reason: String,
        answer: String,
    },
    /// The loop guard ended the run after repeated identical calls.
    Loop(String),
    Cancelled,
    ModelError(String),
}

impl Agent {
    /// `model_name` labels the session in the store and feeds the config hash.
    pub fn new(
        model: Box<dyn ModelClient>,
        registry: Registry,
        store: Store,
        cfg: HarnessConfig,
        system_prompt: String,
        model_name: String,
    ) -> Agent {
        Agent {
            model,
            registry,
            store,
            cfg,
            system_prompt,
            model_name,
            model_fingerprint: String::new(),
            limits: None,
            summary_prompt: None,
            events: broadcast::channel(STREAM_CAPACITY).0,
            approver: Arc::new(NoApprover),
        }
    }

    /// Who answers the calls that need the user's approval. Without one, such calls are refused.
    pub fn with_approver(mut self, approver: Arc<dyn Approver>) -> Agent {
        self.approver = approver;
        self
    }

    /// Replaces the live stream's buffer size (default `STREAM_CAPACITY`). A subscriber that
    /// falls further behind than this lags and misses events; the run is never held up.
    /// Set it before subscribing.
    pub fn with_stream_capacity(mut self, n: usize) -> Agent {
        self.events = broadcast::channel(n.max(1)).0;
        self
    }

    /// A live stream of everything the loop stores, in stored order, plus the model's deltas.
    /// Events sent before this call are not seen.
    pub fn subscribe(&self) -> broadcast::Receiver<RunEvent> {
        self.events.subscribe()
    }

    /// The stage 2 instruction (`summary.md`). Without it stage 2 is off, and a prompt that
    /// trimming cannot bring under the room ends the run.
    pub fn with_summary_prompt(mut self, text: String) -> Agent {
        self.summary_prompt = Some(text);
        self
    }

    /// Turns on context management for a model with this window. `max_tokens` is the reply room
    /// kept free; `summary_budget` is the thinking budget of the stage 2 summary call. Without
    /// this, history is sent unchanged.
    pub fn with_context_limits(
        mut self,
        context_window: u32,
        max_tokens: u32,
        summary_budget: u32,
    ) -> Agent {
        self.limits = Some(Limits {
            context_window,
            max_tokens,
            summary_budget,
        });
        self
    }

    /// Records the selected model's full settings (see `ModelConfig::fingerprint`, which leaves
    /// secrets out) in the session's config hash.
    pub fn with_model_fingerprint(mut self, fingerprint: String) -> Agent {
        self.model_fingerprint = fingerprint;
        self
    }

    /// The hash stored with each session: harness config, model settings and prompt text.
    pub fn config_hash(&self) -> String {
        config_hash(
            &self.cfg,
            &self.model_name,
            &self.model_fingerprint,
            &self.system_prompt,
            self.summary_prompt.as_deref(),
        )
    }

    /// Enabled tool names plus `finish`, as the system prompt's `{tools}` shows them.
    fn tool_list(&self) -> String {
        let mut names = self.registry.names();
        names.push(finish::NAME.to_string());
        names.join(", ")
    }

    /// One goal as a conversation of one turn.
    pub async fn run(&self, goal: &str, ws: &Path, cancel: CancellationToken) -> RunResult {
        let mut conv = Conversation::new(ws.to_path_buf(), PermissionMode::FullAccess);
        self.run_turn(&mut conv, goal, cancel).await
    }

    /// Resumes a saved conversation under `mode`. `key` is `latest`, an id, or a prefix of one.
    /// The conversation's sessions still running after its last saved turn are marked
    /// interrupted. Its always-allow answers are read back from the store.
    pub fn resume(&self, key: &str, mode: PermissionMode) -> Result<Conversation, ResumeError> {
        let mut ids = self.store.resolve_conversation(key)?;
        let id = match ids.len() {
            0 => return Err(ResumeError::NotFound(key.to_string())),
            1 => ids.remove(0),
            _ => return Err(ResumeError::Ambiguous(key.to_string())),
        };
        let (row, saved) = self
            .store
            .conversation(&id)?
            .ok_or_else(|| ResumeError::NotFound(key.to_string()))?;
        let history = match saved {
            Some(text) => conversation::decode(&text).map_err(|error| ResumeError::Corrupt {
                id: id.0.clone(),
                error,
            })?,
            // Created, but its first turn never finished: there is nothing to carry over.
            None if row.turns == 0 => Vec::new(),
            None => return Err(ResumeError::NoHistory(id.0)),
        };
        let workspace = PathBuf::from(row.workspace);
        let mut allowed = AllowList::default();
        for ev in self.store.conversation_events(&id, EventKind::Approval)? {
            let p = &ev.payload;
            if p["phase"] == "answer" && p["answer"] == "always" {
                allowed.allow(&ApprovalRequest {
                    call_id: p["call_id"].as_str().unwrap_or_default().to_string(),
                    tool: p["tool"].as_str().unwrap_or_default().to_string(),
                    command: p["command"].as_str().unwrap_or_default().to_string(),
                    folder: workspace.clone(),
                });
            }
        }
        self.store.mark_interrupted(&id, row.turns)?;
        Ok(Conversation::resumed(
            id, workspace, history, row.turns, mode, allowed,
        ))
    }

    /// One turn of `conv`: `goal` on top of its history. The history is saved to the store when
    /// the turn ends, whatever the status.
    pub async fn run_turn(
        &self,
        conv: &mut Conversation,
        goal: &str,
        cancel: CancellationToken,
    ) -> RunResult {
        let started = Instant::now();
        let clock = Clock::new(started);
        let ws = conv.workspace.clone();
        if conv.history.is_empty() {
            conv.history.push(Message::System {
                text: self
                    .system_prompt
                    .replace("{tools}", &self.tool_list())
                    .replace("{workspace}", &ws.display().to_string()),
            });
        }
        let goal_start = conv.history.len();
        conv.history.push(Message::User { text: goal.into() });

        let session = self.open_turn(conv, goal);
        let log = Log {
            store: &self.store,
            session: &session,
            conversation: conv.id().cloned(),
            turn: conv.turns + 1,
            events: &self.events,
            warned: AtomicBool::new(false),
        };
        log.event(
            EventKind::Goal,
            json!({
                "goal": goal,
                "workspace": ws.display().to_string(),
                "model": self.model_name,
                "max_iterations": self.cfg.max_iterations,
                "deadline_s": self.cfg.deadline_s,
                "permission_mode": conv.mode.as_str(),
            }),
        );

        let mut stats = RunStats {
            model_calls: 0,
            tool_calls: 0,
            failed_tool_calls: 0,
            guard_refusals: 0,
            compactions: 0,
            summaries: 0,
            usage: Usage::default(),
            elapsed_s: 0.0,
        };
        let mut guards = Guards::new(&self.cfg.guards, goal, &ws);
        let kept = (self.cfg.context.enabled && self.cfg.context.keep_files)
            .then(|| KeptFiles::new(goal, &ws));
        let outcome = self
            .drive(
                &mut conv.history,
                goal_start,
                &ws,
                &cancel,
                &clock,
                conv.mode,
                &mut conv.allowed,
                &log,
                &mut stats,
                &mut guards,
                kept,
            )
            .await;
        let history = &conv.history;
        let (status, answer) = match outcome {
            Ok(answer) => (Status::Done, answer),
            Err(Stop::Cancelled) => {
                log.event(EventKind::Cancel, json!({}));
                (Status::Cancelled, "Cancelled.".to_string())
            }
            Err(Stop::ModelError(m)) => (Status::ModelError, m),
            Err(Stop::GuardBlocked { reason, answer }) => (
                Status::Blocked,
                format!(
                    "{}\n\nThe model's last answer (not verified): {answer}",
                    blocked_answer(&reason, &history[goal_start..])
                ),
            ),
            Err(Stop::Loop(reason)) => (
                Status::Blocked,
                blocked_answer(&reason, &history[goal_start..]),
            ),
            Err(Stop::Blocked(reason)) => {
                log.event(EventKind::Budget, json!({ "reason": reason }));
                (
                    Status::Blocked,
                    blocked_answer(&reason, &history[goal_start..]),
                )
            }
        };
        stats.elapsed_s = started.elapsed().as_secs_f64();
        log.event(
            EventKind::End,
            json!({
                "status": status.as_str(),
                "answer": answer,
                "stats": {
                    "model_calls": stats.model_calls,
                    "tool_calls": stats.tool_calls,
                    "failed_tool_calls": stats.failed_tool_calls,
                    "guard_refusals": stats.guard_refusals,
                    "compactions": stats.compactions,
                    "summaries": stats.summaries,
                    "usage": stats.usage,
                    "elapsed_s": stats.elapsed_s,
                    "approval_wait_s": clock.paused().as_secs_f64(),
                },
            }),
        );
        let saved = self.end_turn(conv, &session, status, &log);
        RunResult {
            status,
            answer,
            session,
            conversation: conv.id().cloned(),
            stats,
            saved,
        }
    }

    /// Starts the turn's session. The conversation's row is created on its first turn. A store
    /// failure warns on stderr and gives an empty session id, so the run goes on unlogged.
    fn open_turn(&self, conv: &mut Conversation, goal: &str) -> SessionId {
        if conv.id().is_none() {
            match self.store.new_conversation(
                &title_from_goal(goal),
                &conv.workspace.display().to_string(),
                &self.model_name,
            ) {
                Ok(id) => conv.set_id(id),
                Err(e) => {
                    eprintln!("warning: could not create session in the event log ({e})")
                }
            }
        }
        let started = conv.id().cloned().map(|id| {
            self.store.new_session(
                &id,
                conv.turns + 1,
                goal,
                &self.model_name,
                &self.config_hash(),
            )
        });
        match started {
            Some(Ok(session)) => session,
            Some(Err(e)) => {
                eprintln!("warning: could not create session in the event log ({e})");
                SessionId(String::new())
            }
            None => SessionId(String::new()),
        }
    }

    /// Ends the turn in the store and saves the history with it. The turn counts only once it is
    /// saved, so a turn that failed to save, or lost a race with another writer, leaves the count
    /// as the store has it. A store failure warns once; a lost race warns every time. Returns
    /// whether the history was saved.
    fn end_turn(
        &self,
        conv: &mut Conversation,
        session: &SessionId,
        status: Status,
        log: &Log<'_>,
    ) -> bool {
        match conv.id().cloned() {
            Some(id) => {
                let saved = conversation::encode(&conv.history)
                    .map_err(|source| StoreError::Json {
                        context: "serialize history",
                        source,
                    })
                    .and_then(|text| {
                        self.store.finish_turn(
                            session,
                            status.as_str(),
                            &id,
                            conv.turns,
                            &self.model_name,
                            &text,
                        )
                    });
                match saved {
                    Ok(true) => {
                        conv.turns += 1;
                        true
                    }
                    Ok(false) => {
                        eprintln!(
                            "warning: conversation {} was continued elsewhere during this turn; this turn is in the store (labmate trace {}) but not in the conversation's saved history",
                            id.0, session.0
                        );
                        false
                    }
                    Err(e) => {
                        log.warn_once(&e);
                        false
                    }
                }
            }
            None => {
                if let Err(e) = self.store.finish(session, status.as_str()) {
                    log.warn_once(&e);
                }
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn drive(
        &self,
        history: &mut Vec<Message>,
        goal_start: usize,
        ws: &Path,
        cancel: &CancellationToken,
        clock: &Clock,
        mode: PermissionMode,
        allowed: &mut AllowList,
        log: &Log<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
        kept: Option<KeptFiles>,
    ) -> Result<String, Stop> {
        let deadline = Duration::from_secs(self.cfg.deadline_s);
        // Cancelled by the parent, or by us when the deadline expires mid-call.
        let child = cancel.child_token();
        let ctx = ToolCtx {
            workspace: ws.to_path_buf(),
            cancel: child.clone(),
            max_output_chars: self.cfg.tool_output_max_chars,
            shell_timeout: Duration::from_secs(self.cfg.shell_timeout_s),
            searxng_url: self.cfg.searxng_url.clone(),
            search_interval: Duration::from_millis(self.cfg.search_interval_ms),
            search_retry_wait: Duration::from_millis(self.cfg.search_retry_ms),
        };
        let mut specs: Vec<ToolSpec> = self.registry.specs();
        specs.push(finish::spec());
        let caller = Caller {
            model: self.model.as_ref(),
            cancel: &child,
            clock,
            deadline,
            log,
        };
        let mut cx = CtxRun {
            limits: self.context_limits(),
            cfg: &self.cfg.context,
            workspace: ws.to_string_lossy().into_owned(),
            summary_prompt: self.summary_prompt.as_deref(),
            goal_start,
            specs: &specs,
            est: Estimator::new(),
            facts: Facts::new(),
            read_paths: HashMap::new(),
            kept,
            last_pass_end: None,
        };
        let mut nudged = false;

        loop {
            if cancel.is_cancelled() {
                return Err(Stop::Cancelled);
            }
            if stats.model_calls >= self.cfg.max_iterations {
                return Err(Stop::Blocked(format!(
                    "iteration budget of {} model calls used up",
                    self.cfg.max_iterations
                )));
            }
            if clock.active() >= deadline {
                return Err(Stop::Blocked("deadline".into()));
            }

            cx.manage(history, &caller, stats, guards).await?;

            // A request the server rejects as too long gets one compaction and one retry.
            let mut retried = false;
            let resp = loop {
                let req = ChatRequest {
                    messages: history.clone(),
                    tools: specs.clone(),
                    max_tokens: None,
                    thinking_budget: None,
                };
                match caller.call(&req, stats, None).await? {
                    Ok(resp) => {
                        if cx.enabled() {
                            let req_chars = request_chars(&req.messages, &req.tools);
                            cx.est.calibrate(req_chars, resp.usage.prompt);
                        }
                        break resp;
                    }
                    Err(e) if e.is_context_overflow() && cx.enabled() => {
                        if retried {
                            return Err(Stop::Blocked(
                                "context window full: the server rejected the request after \
                                 compaction"
                                    .into(),
                            ));
                        }
                        retried = true;
                        cx.recover_overflow(history, &caller, stats, guards, &e)
                            .await?;
                    }
                    Err(e) => return Err(Stop::ModelError(e.to_string())),
                }
            };
            if resp.finish == Finish::Refusal {
                let detail = if resp.text.is_empty() {
                    String::new()
                } else {
                    format!(": {}", resp.text)
                };
                return Err(Stop::ModelError(format!(
                    "model refused the request{detail}"
                )));
            }
            history.push(Message::Assistant {
                text: resp.text.clone(),
                reasoning: resp.reasoning.clone(),
                tool_calls: resp.tool_calls.clone(),
            });

            if resp.tool_calls.is_empty() {
                if !resp.text.trim().is_empty() {
                    match guards.check_finish(&resp.text) {
                        Verdict::Allow => return Ok(resp.text),
                        Verdict::Refuse { guard, message } => {
                            log_guard(log, guard, "refuse", &message);
                            stats.guard_refusals += 1;
                            history.push(Message::User { text: message });
                            continue;
                        }
                        Verdict::Block { guard, reason } => {
                            log_guard(log, guard, "block", &reason);
                            return Err(Stop::GuardBlocked {
                                reason,
                                answer: resp.text,
                            });
                        }
                    }
                }
                if nudged {
                    return Err(Stop::Blocked(
                        "the model replied with neither a tool call nor an answer".into(),
                    ));
                }
                nudged = true;
                history.push(Message::User { text: NUDGE.into() });
                continue;
            }

            // Loop nudges wait until every result of this turn is in history.
            let mut nudges: Vec<String> = Vec::new();
            for (i, tc) in resp.tool_calls.iter().enumerate() {
                // Never dispatch a tool with an already-cancelled token.
                if child.is_cancelled() {
                    pad_unrun(history, &resp.tool_calls[i..], "the run was cancelled");
                    return Err(Stop::Cancelled);
                }
                let outcome = self
                    .run_call(
                        tc,
                        &ctx,
                        &child,
                        clock,
                        deadline,
                        mode,
                        allowed,
                        log,
                        stats,
                        history,
                        guards,
                        &mut cx,
                        &mut nudges,
                    )
                    .await;
                match outcome {
                    Ok(None) => {}
                    Ok(Some(answer)) => {
                        pad_unrun(
                            history,
                            &resp.tool_calls[i + 1..],
                            "the run already finished",
                        );
                        return Ok(answer);
                    }
                    Err(stop) => {
                        pad_unrun(history, &resp.tool_calls[i + 1..], "the run stopped");
                        return Err(stop);
                    }
                }
            }
            if !nudges.is_empty() {
                history.push(Message::User {
                    text: nudges.join("\n\n"),
                });
            }
        }
    }

    /// The model's limits when context management is on for this run.
    fn context_limits(&self) -> Option<Limits> {
        self.limits
            .filter(|l| self.cfg.context.enabled && l.prompt_room() > 0)
    }

    /// Runs one tool call and records its result. Returns `Some(answer)` when it was a valid `finish`.
    #[allow(clippy::too_many_arguments)]
    async fn run_call(
        &self,
        tc: &ToolCall,
        ctx: &ToolCtx,
        child: &CancellationToken,
        clock: &Clock,
        deadline: Duration,
        mode: PermissionMode,
        allowed: &mut AllowList,
        log: &Log<'_>,
        stats: &mut RunStats,
        history: &mut Vec<Message>,
        guards: &mut Guards,
        cx: &mut CtxRun<'_>,
        nudges: &mut Vec<String>,
    ) -> Result<Option<String>, Stop> {
        log.event(
            EventKind::ToolCall,
            json!({ "id": tc.id, "name": tc.name, "arguments": tc.arguments }),
        );
        stats.tool_calls += 1;
        let t0 = Instant::now();
        let paused0 = clock.paused();

        let raw = if tc.arguments.trim().is_empty() {
            "{}"
        } else {
            &tc.arguments
        };
        let mut finished = None;
        let mut deadline_hit = false;
        let mut refused = false;
        let mut cancelled = false;
        let mut observed: Option<Value> = None;
        let out = match serde_json::from_str::<Value>(raw) {
            Err(e) => {
                // Hash the raw text, so a repeated malformed call has one signature.
                if tc.name != finish::NAME {
                    observed = Some(Value::String(raw.to_string()));
                }
                ToolOutput::err(format!(
                    "could not parse arguments for `{}` as JSON: {e}",
                    tc.name
                ))
            }
            Ok(args) if tc.name == finish::NAME => match finish::answer(&args) {
                Ok(a) => {
                    finished = Some(a);
                    ToolOutput::ok("finished")
                }
                Err(e) => ToolOutput::err(e),
            },
            Ok(args) => match self.registry.get(&tc.name) {
                None => {
                    observed = Some(args);
                    ToolOutput::err(format!("unknown tool `{}`", tc.name))
                }
                Some(tool) => {
                    observed = Some(args.clone());
                    match self
                        .gate(tc, &args, ctx, child, clock, mode, allowed, log, guards)
                        .await
                    {
                        Gate::Deny(message) => ToolOutput::err(message),
                        Gate::Cancelled => {
                            cancelled = true;
                            observed = None;
                            ToolOutput::err(CANCELLED_WAITING)
                        }
                        Gate::Run => {
                            // Computed after any wait for an answer: the wait is not run time.
                            let remaining = deadline.saturating_sub(clock.active());
                            let fut = tool.call(args, ctx);
                            tokio::pin!(fut);
                            tokio::select! {
                                out = &mut fut => out,
                                _ = tokio::time::sleep(remaining) => {
                                    // Let the tool kill whatever it spawned before we drop it.
                                    child.cancel();
                                    deadline_hit = true;
                                    let _ = tokio::time::timeout(TOOL_GRACE, &mut fut).await;
                                    ToolOutput::err("interrupted: the run deadline passed")
                                }
                                // A stop gets the same grace: a tool that never looks at its
                                // cancel (a search over a huge folder) can't hold it forever. One
                                // that cleans up still finishes, and its output is kept.
                                _ = child.cancelled() => {
                                    match tokio::time::timeout(TOOL_GRACE, &mut fut).await {
                                        Ok(out) => out,
                                        Err(_) => ToolOutput::err("interrupted: the run was cancelled"),
                                    }
                                }
                            }
                        }
                    }
                }
            },
        };

        // A valid `finish` goes through the guards before it counts as one.
        let mut out = out;
        let mut stop = None;
        let mut answer = None;
        if let Some(a) = finished {
            match guards.check_finish(&a) {
                Verdict::Allow => answer = Some(a),
                Verdict::Refuse { guard, message } => {
                    log_guard(log, guard, "refuse", &message);
                    stats.guard_refusals += 1;
                    out = ToolOutput::err(message);
                    refused = true;
                }
                Verdict::Block { guard, reason } => {
                    log_guard(log, guard, "block", &reason);
                    out = ToolOutput::err(format!("Blocked: {reason}"));
                    stop = Some(Stop::GuardBlocked { reason, answer: a });
                }
            }
        } else if let Some(args) = &observed {
            let signal = guards.observe(&tc.id, &tc.name, args, &out);
            for (guard, action, message) in guards.drain_events() {
                log_guard(log, guard, action, &message);
            }
            match signal {
                Some(LoopSignal::Nudge(m)) => {
                    log_guard(log, "loop", "nudge", &m);
                    nudges.push(m);
                }
                Some(LoopSignal::Stop(reason)) => {
                    log_guard(log, "loop", "stop", &reason);
                    stop = Some(Stop::Loop(reason));
                }
                None => {}
            }
        }

        if let Some(args) = &observed {
            cx.facts.observe(&tc.name, args, &out);
            if !out.is_error {
                let path = match tc.name.as_str() {
                    "read_file" => args.get("path").and_then(Value::as_str),
                    "read_symbol" => out.meta.get("path").and_then(Value::as_str),
                    _ => None,
                };
                if let Some(p) = path {
                    let p = workspace_relative(Path::new(&cx.workspace), p)
                        .unwrap_or_else(|| p.to_string());
                    cx.read_paths.insert(tc.id.clone(), p);
                }
            }
        }

        let content = cap(&out.content, self.cfg.tool_result_chars);
        if let (Some(args), Some(kept)) = (&observed, cx.kept.as_mut()) {
            kept.observe(&tc.id, &tc.name, args, &out, &content);
        }
        if out.is_error
            && !refused
            && !cancelled
            && !matches!(stop, Some(Stop::GuardBlocked { .. }))
        {
            stats.failed_tool_calls += 1;
        }
        let mut payload = json!({
            "id": tc.id,
            "name": tc.name,
            "is_error": out.is_error,
            "content": content,
            "meta": out.meta,
            "duration_ms": t0.elapsed().saturating_sub(clock.paused().saturating_sub(paused0)).as_millis() as u64,
        });
        let full_chars = out.content.chars().count();
        if full_chars > self.cfg.tool_result_chars {
            payload["full_content"] = json!(out.content);
            payload["full_chars"] = json!(full_chars);
        }
        log.event(EventKind::ToolResult, payload);
        history.push(Message::ToolResult {
            call_id: tc.id.clone(),
            content,
            is_error: out.is_error,
        });
        if deadline_hit {
            return Err(Stop::Blocked("deadline".into()));
        }
        if cancelled {
            return Err(Stop::Cancelled);
        }
        if let Some(stop) = stop {
            return Err(stop);
        }
        Ok(answer)
    }

    /// The checks before a tool runs, in order: the mode, then the guards (a call a guard denies
    /// is never put to the user), then the user when the mode asks.
    #[allow(clippy::too_many_arguments)]
    async fn gate(
        &self,
        tc: &ToolCall,
        args: &Value,
        ctx: &ToolCtx,
        child: &CancellationToken,
        clock: &Clock,
        mode: PermissionMode,
        allowed: &mut AllowList,
        log: &Log<'_>,
        guards: &mut Guards,
    ) -> Gate {
        if access(mode, &tc.name) == Access::Refuse {
            let message = format!(
                "Refused: `{}` is not allowed in read-only mode. Work with what you can read, and say what you would change.",
                tc.name
            );
            log_guard(log, "permission", "deny", &message);
            return Gate::Deny(message);
        }
        if let Some((guard, message)) = guards.before_call(&tc.name, args) {
            log_guard(log, guard, "deny", &message);
            return Gate::Deny(message);
        }
        if access(mode, &tc.name) == Access::Allow {
            return Gate::Run;
        }
        self.ask(tc, args, ctx, child, clock, allowed, log).await
    }

    /// Asks the user about one call unless the always-allow list covers it. The wait is logged
    /// (request and answer) and paused on the run's clock.
    #[allow(clippy::too_many_arguments)]
    async fn ask(
        &self,
        tc: &ToolCall,
        args: &Value,
        ctx: &ToolCtx,
        child: &CancellationToken,
        clock: &Clock,
        allowed: &mut AllowList,
        log: &Log<'_>,
    ) -> Gate {
        let command = match command_preview(&tc.name, args, &ctx.workspace) {
            Ok(c) => c,
            // The call refuses these arguments itself, so there is nothing to approve.
            Err(_) => return Gate::Run,
        };
        let req = ApprovalRequest {
            call_id: tc.id.clone(),
            tool: tc.name.clone(),
            command,
            folder: ctx.workspace.clone(),
        };
        if allowed.covers(&req) {
            return Gate::Run;
        }
        log.event(
            EventKind::Approval,
            json!({
                "phase": "request",
                "call_id": req.call_id,
                "tool": req.tool,
                "command": req.command,
                "folder": req.folder.display().to_string(),
            }),
        );
        let asked = Instant::now();
        // `None` is a cancel; `Some(answer)` is what the approver said (`None` inside: nothing).
        let heard = tokio::select! {
            a = self.approver.ask(&req) => Some(a),
            _ = child.cancelled() => None,
        };
        let waited = asked.elapsed();
        clock.pause(waited);
        let answer_event = |answer: &str| {
            log.event(
                EventKind::Approval,
                json!({
                    "phase": "answer",
                    "call_id": req.call_id,
                    "tool": req.tool,
                    "command": req.command,
                    "answer": answer,
                    "waited_ms": waited.as_millis() as u64,
                }),
            );
        };
        let Some(answer) = heard else {
            answer_event("cancelled");
            return Gate::Cancelled;
        };
        answer_event(answer.map_or("none", ApprovalAnswer::as_str));
        match answer {
            Some(ApprovalAnswer::AllowOnce) => Gate::Run,
            Some(ApprovalAnswer::AlwaysAllow) => {
                allowed.allow(&req);
                Gate::Run
            }
            Some(ApprovalAnswer::Reject) => Gate::Deny(format!(
                "Refused: the user rejected this `{}` call. Do not retry it; continue without it, or finish and say what you need.",
                tc.name
            )),
            None => Gate::Deny(format!(
                "Refused: `{}` needs the user's approval in workspace-write mode, and nothing here can answer. Do not retry this call.",
                tc.name
            )),
        }
    }
}

impl Caller<'_> {
    /// One model call within the deadline, logged and counted in `stats`. `Err` ends the run
    /// (deadline or cancel); a model error comes back for the caller to judge. `purpose` marks a
    /// call that is not one of the loop's own turns.
    async fn call(
        &self,
        req: &ChatRequest,
        stats: &mut RunStats,
        purpose: Option<&str>,
    ) -> Result<Result<ChatResponse, ModelError>, Stop> {
        let Some(remaining) = self
            .deadline
            .checked_sub(self.clock.active())
            .filter(|d| !d.is_zero())
        else {
            return Err(Stop::Blocked("deadline".into()));
        };
        let mut payload = json!({ "messages": req.messages, "tools": req.tools });
        if let Some(p) = purpose {
            payload["purpose"] = json!(p);
        }
        if let Some(m) = req.max_tokens {
            payload["max_tokens"] = json!(m);
        }
        if let Some(t) = req.thinking_budget {
            payload["thinking_budget"] = json!(t);
        }
        self.log.event(EventKind::ModelRequest, payload);
        stats.model_calls += 1;
        let mut on_delta = |d: Delta| self.log.delta(d);
        let call =
            tokio::time::timeout(remaining, self.model.chat(req, self.cancel, &mut on_delta));
        let resp = match call.await {
            Err(_) => {
                self.cancel.cancel();
                return Err(Stop::Blocked("deadline".into()));
            }
            Ok(Err(ModelError::Cancelled)) => return Err(Stop::Cancelled),
            Ok(Err(e)) => return Ok(Err(e)),
            Ok(Ok(r)) => r,
        };
        stats.usage.prompt += resp.usage.prompt;
        stats.usage.completion += resp.usage.completion;
        stats.usage.cached += resp.usage.cached;
        stats.usage.reasoning += resp.usage.reasoning;
        let mut payload = json!({
            "text": resp.text,
            "reasoning": resp.reasoning,
            "tool_calls": resp.tool_calls,
            "finish": resp.finish,
            "usage": resp.usage,
            "attempts": resp.attempts,
            "elapsed_ms": resp.elapsed_ms,
        });
        if let Some(p) = purpose {
            payload["purpose"] = json!(p);
        }
        self.log.event(EventKind::ModelResponse, payload);
        Ok(Ok(resp))
    }
}

/// What a stage 1 pass did, for the log.
struct PassOutcome {
    report: TrimReport,
    block: KeptBlock,
    /// True when the pass put a note in history (it masked something, or retired an old note to
    /// put the kept files back).
    placed: bool,
}

fn files_json(files: &[(String, usize)]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|(path, chars)| json!({ "path": path, "chars": chars }))
            .collect(),
    )
}

impl CtxRun<'_> {
    fn enabled(&self) -> bool {
        self.limits.is_some()
    }

    fn room(&self) -> Option<Room> {
        let limit = self.limits?.prompt_room();
        Some(Room {
            limit,
            trigger: (self.cfg.compact_at * limit as f64) as u64,
            target: (self.cfg.compact_to * limit as f64) as u64,
        })
    }

    fn estimate(&self, history: &[Message]) -> u64 {
        self.est.estimate(request_chars(history, self.specs))
    }

    /// Before each model call. When the prompt is estimated above the trigger, stage 1 trims old
    /// tool results (no model call); if the prompt is still above the trigger, stage 2 has the
    /// model summarize the older turns. A new pass waits until the prompt has grown by what the
    /// last one freed, unless the prompt no longer fits.
    async fn manage(
        &mut self,
        history: &mut Vec<Message>,
        caller: &Caller<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
    ) -> Result<(), Stop> {
        let Some(room) = self.room() else {
            return Ok(());
        };
        let before = self.estimate(history);
        let grown = self
            .last_pass_end
            .is_none_or(|end| before >= end + (room.trigger - room.target));
        if before > room.trigger && (grown || before > room.limit) {
            // The last request the server saw plus this turn. While it fits the room, the
            // summary is asked about it, so the server reuses its whole cached prompt.
            let untrimmed = history.clone();
            let pass = self.trim_pass(history, room.target, guards, stats);
            if pass.placed {
                caller.log.event(
                    EventKind::Compaction,
                    json!({
                        "stage": "trim",
                        "estimate_before": before,
                        "estimate_after": pass.report.estimate_after,
                        "limit": room.limit,
                        "target": room.target,
                        "masked_results": pass.report.masked_results,
                        "masked_args": pass.report.masked_args,
                        "kept_files": files_json(&pass.block.kept),
                        "listed_files": files_json(&pass.block.listed),
                        "floor_spared": pass.report.floor_spared,
                    }),
                );
            }
            if self.estimate(history) > room.trigger {
                // A pass that masked nothing leaves the request as the last one was, plus this turn.
                let masked = pass.report.masked_results + pass.report.masked_args > 0;
                let base = (before <= room.limit || !masked).then_some(untrimmed.as_slice());
                self.summarize(history, base, caller, stats, guards).await?;
            }
        }
        self.check_fits(history, room)
    }

    /// After the server rejected a request as too long: stage 1 to the target, whatever the
    /// trigger and the growth gate say, then stage 2 if the prompt is still above the trigger.
    /// The summary is asked about the trimmed history: the server just rejected the untrimmed one.
    async fn recover_overflow(
        &mut self,
        history: &mut Vec<Message>,
        caller: &Caller<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
        error: &ModelError,
    ) -> Result<(), Stop> {
        let Some(room) = self.room() else {
            return Ok(());
        };
        let before = self.estimate(history);
        let pass = self.trim_pass(history, room.target, guards, stats);
        let summarized = if self.estimate(history) > room.trigger {
            self.summarize(history, None, caller, stats, guards).await?
        } else {
            false
        };
        caller.log.event(
            EventKind::Compaction,
            json!({
                "stage": "overflow",
                "error": error.to_string(),
                "estimate_before": before,
                "estimate_after": self.estimate(history),
                "limit": room.limit,
                "target": room.target,
                "masked_results": pass.report.masked_results,
                "masked_args": pass.report.masked_args,
                "kept_files": files_json(&pass.block.kept),
                "listed_files": files_json(&pass.block.listed),
                "floor_spared": pass.report.floor_spared,
                "summarized": summarized,
            }),
        );
        self.check_fits(history, room)
    }

    /// The kept files' block for a note, within the share of the room they may use.
    fn kept_block(&self, history: &[Message]) -> KeptBlock {
        let (Some(kept), Some(room)) = (&self.kept, self.room()) else {
            return KeptBlock::default();
        };
        let share = (self.cfg.keep_files_share * room.limit as f64) as u64;
        let recent = recent_results(history, self.cfg.keep_recent);
        kept.block(&recent, self.est.chars_for(share))
    }

    /// Stage 1: masks old tool results down to `target`, then forgets the reads that left the
    /// view and places a note holding the kept files. A pass that masks nothing and finds no
    /// earlier note changes nothing. `estimate_after` includes the note.
    fn trim_pass(
        &mut self,
        history: &mut Vec<Message>,
        target: u64,
        guards: &mut Guards,
        stats: &mut RunStats,
    ) -> PassOutcome {
        let block = self.kept_block(history);
        // The old note goes first only when a new one holding the kept files will replace it. With
        // no kept block, a pass that masks nothing changes nothing, as in S3.
        let retired = !block.text.is_empty() && retire_notes(history);
        let kept_paths: Vec<String> = block.kept.iter().map(|(p, _)| p.clone()).collect();
        let note_tokens = self.est.tokens_for(block.text.chars().count());
        let estimate = |m: &[Message]| self.est.estimate(request_chars(m, self.specs));
        let mut report = trim(
            history,
            self.goal_start,
            &TrimRules {
                keep_recent: self.cfg.keep_recent,
                min_read_chars: self.cfg.min_read_chars,
                workspace: &self.workspace,
                kept: &kept_paths,
            },
            target.saturating_sub(note_tokens),
            &estimate,
            &self.read_paths,
        );
        for p in &report.unread_paths {
            guards.forget_read(p);
        }
        for id in &report.masked_calls {
            guards.forget_call(id);
        }
        let masked = report.masked_results + report.masked_args > 0;
        let placed = masked || retired;
        if placed {
            let mut note = self.facts.note(count_masked(history));
            if !block.text.is_empty() {
                note.push_str("\n\n");
                note.push_str(&block.text);
            }
            place_note(history, &note);
            for p in &kept_paths {
                guards.note_read(p);
            }
            if masked {
                stats.compactions += 1;
            }
            report.estimate_after = self.estimate(history);
            self.last_pass_end = Some(report.estimate_after);
        }
        PassOutcome {
            report,
            block,
            placed,
        }
    }

    /// Stage 2: the model summarizes the work so far, and its summary replaces every turn
    /// before the last `keep_recent`. The request is `untrimmed` when given (the history before
    /// this pass's trim, so the server reuses its whole cached prompt), else `history`. Returns
    /// false, without a model call, when stage 2 is off or no older turn is left to replace, and
    /// after the call when the summary is empty or no shorter than the turns it would replace.
    async fn summarize(
        &mut self,
        history: &mut Vec<Message>,
        untrimmed: Option<&[Message]>,
        caller: &Caller<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
    ) -> Result<bool, Stop> {
        let (Some(instruction), Some(limits)) = (self.summary_prompt, self.limits) else {
            return Ok(false);
        };
        let Some(keep_from) = kept_turns_start(history, self.goal_start, self.cfg.keep_recent)
        else {
            return Ok(false);
        };
        let before = self.estimate(history);
        let req = ChatRequest {
            messages: summary_request(untrimmed.unwrap_or(history), instruction),
            tools: self.specs.to_vec(),
            max_tokens: Some(self.cfg.summary_max_tokens),
            thinking_budget: Some(limits.summary_budget),
        };
        let resp = match caller.call(&req, stats, Some("summary")).await? {
            Ok(r) => r,
            Err(e) if e.is_context_overflow() => {
                return Err(Stop::Blocked(
                    "context window full: the server rejected the summary request".into(),
                ));
            }
            Err(e) => return Err(Stop::ModelError(e.to_string())),
        };
        // Only the text counts; any tool calls in the reply are ignored.
        let summary = resp.text.trim();
        let summary_chars = summary.chars().count();
        let replaced_chars = request_chars(&history[self.goal_start + 1..keep_from], &[]);
        // An empty summary, or one no shorter than what it replaces, frees nothing: this pass
        // skips stage 2. The trim already ran, and `check_fits` still guards the window.
        let applied = summary_chars > 0 && summary_chars < replaced_chars;
        let mut kept_json = (json!([]), json!([]));
        if applied {
            let removed: Vec<String> = history[self.goal_start + 1..keep_from]
                .iter()
                .filter_map(|m| match m {
                    Message::ToolResult { call_id, .. } => Some(call_id.clone()),
                    _ => None,
                })
                .collect();
            let unread = replace_with_summary(
                history,
                self.goal_start,
                keep_from,
                summary,
                &self.read_paths,
            );
            for p in &unread {
                guards.forget_read(p);
            }
            for id in &removed {
                guards.forget_call(id);
            }
            let block = self.kept_block(history);
            let mut note = self.facts.summary_note();
            if !block.text.is_empty() {
                note.push_str("\n\n");
                note.push_str(&block.text);
            }
            place_note(history, &note);
            for (p, _) in &block.kept {
                guards.note_read(p);
            }
            stats.summaries += 1;
            kept_json = (files_json(&block.kept), files_json(&block.listed));
        }
        let after = self.estimate(history);
        // Any summary pass sets the baseline, or one would run on every turn above the trigger.
        self.last_pass_end = Some(after);
        caller.log.event(
            EventKind::Compaction,
            json!({
                "stage": "summary",
                "applied": applied,
                "estimate_before": before,
                "estimate_after": after,
                "limit": limits.prompt_room(),
                "replaced_messages": keep_from - self.goal_start - 1,
                "replaced_chars": replaced_chars,
                "untrimmed": untrimmed.is_some(),
                "summary_chars": summary_chars,
                "kept_files": kept_json.0,
                "listed_files": kept_json.1,
            }),
        );
        Ok(applied)
    }

    /// Ends the run when the prompt is still estimated above the room.
    fn check_fits(&self, history: &[Message], room: Room) -> Result<(), Stop> {
        let now = self.estimate(history);
        if now > room.limit {
            return Err(Stop::Blocked(format!(
                "context window full: about {now} tokens of {} after compaction",
                room.limit
            )));
        }
        Ok(())
    }
}

impl Log<'_> {
    fn warn_once(&self, e: &lm_store::StoreError) {
        if !self.warned.swap(true, Ordering::Relaxed) {
            eprintln!("warning: event log write failed ({e}); continuing without a full log");
        }
    }
}

fn log_guard(log: &Log<'_>, guard: &str, action: &str, message: &str) {
    log.event(
        EventKind::Guard,
        json!({ "guard": guard, "action": action, "message": message }),
    );
}

/// Answers every call in `calls` that never ran, keeping the history valid for the next request.
fn pad_unrun(history: &mut Vec<Message>, calls: &[ToolCall], why: &str) {
    for tc in calls {
        history.push(Message::ToolResult {
            call_id: tc.id.clone(),
            content: format!("{NOT_RUN} {why}"),
            is_error: false,
        });
    }
}

/// "Stopped: <reason>. Last actions: <last 3 real tool calls of this goal, ok/error>." Never claims success.
/// `history` must start at this goal's user message.
fn blocked_answer(reason: &str, history: &[Message]) -> String {
    let mut names = std::collections::HashMap::new();
    let mut actions: Vec<(String, bool)> = Vec::new();
    for m in history {
        match m {
            Message::Assistant { tool_calls, .. } => {
                for tc in tool_calls {
                    names.insert(tc.id.clone(), tc.name.clone());
                }
            }
            Message::ToolResult {
                call_id,
                is_error,
                content,
            } => {
                let name = names.get(call_id).cloned().unwrap_or_else(|| "?".into());
                // Placeholders and `finish` are not work that was done.
                if !content.starts_with(NOT_RUN) && name != finish::NAME {
                    actions.push((name, *is_error));
                }
            }
            _ => {}
        }
    }
    let last: Vec<String> = actions
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(|(n, err)| format!("{n} {}", if *err { "error" } else { "ok" }))
        .collect();
    let last = if last.is_empty() {
        "none".to_string()
    } else {
        last.join(", ")
    };
    format!("Stopped: {reason}. Last actions: {last}.")
}
