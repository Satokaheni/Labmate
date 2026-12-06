//! The agent loop: one goal as a series of model calls and tool calls, every step logged.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lm_model::{ChatRequest, Finish, Message, ModelClient, ModelError, ToolCall, ToolSpec, Usage};
use lm_store::{EventKind, SessionId, Store};
use lm_tools::{Registry, ToolCtx, ToolOutput, cap};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::config::HarnessConfig;
use crate::context::{Estimator, Facts, Limits, count_masked, place_note, request_chars, trim};
use crate::finish;
use crate::guards::{Guards, LoopSignal, Verdict};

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
    pub stats: RunStats,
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
}

/// What the context budget keeps across the turns of one run.
struct CtxRun {
    est: Estimator,
    facts: Facts,
    /// Call id -> workspace path, for each successful `read_file` and `read_symbol`.
    read_paths: HashMap<String, String>,
    /// The estimate when the last pass ended.
    last_pass_end: Option<u64>,
}

/// Event logging that never fails the run: the first store error warns on stderr, later ones are silent.
struct Log<'a> {
    store: &'a Store,
    session: &'a SessionId,
    warned: AtomicBool,
}

impl Log<'_> {
    fn event(&self, kind: EventKind, payload: Value) {
        if let Err(e) = self.store.append(self.session, kind, payload) {
            self.warn_once(&e);
        }
    }
}

/// Stable 64-bit FNV-1a hash (hex), stored with each session, of everything that shapes a run:
/// the harness config, the model name and its full settings (no secrets), and the prompt text.
fn config_hash(
    cfg: &HarnessConfig,
    model_name: &str,
    model_fingerprint: &str,
    system_prompt: &str,
) -> String {
    let text = format!("{cfg:?}|{model_name}|{model_fingerprint}|{system_prompt}");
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
        }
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
        )
    }

    /// Enabled tool names plus `finish`, as the system prompt's `{tools}` shows them.
    fn tool_list(&self) -> String {
        let mut names = self.registry.names();
        names.push(finish::NAME.to_string());
        names.join(", ")
    }

    pub async fn run(&self, goal: &str, ws: &Path, cancel: CancellationToken) -> RunResult {
        let mut history = Vec::new();
        self.run_in(&mut history, goal, ws, cancel).await
    }

    /// Chat mode: runs `goal` on top of `history`, which keeps growing across calls.
    pub async fn run_in(
        &self,
        history: &mut Vec<Message>,
        goal: &str,
        ws: &Path,
        cancel: CancellationToken,
    ) -> RunResult {
        let started = Instant::now();
        if history.is_empty() {
            history.push(Message::System {
                text: self
                    .system_prompt
                    .replace("{tools}", &self.tool_list())
                    .replace("{workspace}", &ws.display().to_string()),
            });
        }
        let goal_start = history.len();
        history.push(Message::User { text: goal.into() });

        let session = match self
            .store
            .new_session(goal, &self.model_name, &self.config_hash())
        {
            Ok(s) => s,
            Err(e) => {
                eprintln!("warning: could not create session in the event log ({e})");
                SessionId(String::new())
            }
        };
        let log = Log {
            store: &self.store,
            session: &session,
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
        let mut guards = Guards::new(&self.cfg.guards, goal, ws);
        let mut cx = CtxRun {
            est: Estimator::new(),
            facts: Facts::new(),
            read_paths: HashMap::new(),
            last_pass_end: None,
        };
        let outcome = self
            .drive(
                history,
                goal_start,
                ws,
                &cancel,
                started,
                &log,
                &mut stats,
                &mut guards,
                &mut cx,
            )
            .await;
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
                },
            }),
        );
        if let Err(e) = self.store.finish(&session, status.as_str()) {
            log.warn_once(&e);
        }
        RunResult {
            status,
            answer,
            session,
            stats,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn drive(
        &self,
        history: &mut Vec<Message>,
        goal_start: usize,
        ws: &Path,
        cancel: &CancellationToken,
        started: Instant,
        log: &Log<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
        cx: &mut CtxRun,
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
            let Some(remaining) = deadline
                .checked_sub(started.elapsed())
                .filter(|d| !d.is_zero())
            else {
                return Err(Stop::Blocked("deadline".into()));
            };

            self.manage_context(history, goal_start, &specs, log, stats, guards, cx)?;

            let req = ChatRequest {
                messages: history.clone(),
                tools: specs.clone(),
            };
            log.event(
                EventKind::ModelRequest,
                json!({ "messages": req.messages, "tools": req.tools }),
            );
            stats.model_calls += 1;
            let mut on_delta = |_| {};
            let call =
                tokio::time::timeout(remaining, self.model.chat(&req, &child, &mut on_delta));
            let resp = match call.await {
                Err(_) => {
                    child.cancel();
                    return Err(Stop::Blocked("deadline".into()));
                }
                Ok(Err(ModelError::Cancelled)) => return Err(Stop::Cancelled),
                Ok(Err(e)) => return Err(Stop::ModelError(e.to_string())),
                Ok(Ok(r)) => r,
            };
            if self.context_limits().is_some() {
                let req_chars = request_chars(&req.messages, &req.tools);
                cx.est.calibrate(req_chars, resp.usage.prompt);
            }
            stats.usage.prompt += resp.usage.prompt;
            stats.usage.completion += resp.usage.completion;
            stats.usage.cached += resp.usage.cached;
            stats.usage.reasoning += resp.usage.reasoning;
            log.event(
                EventKind::ModelResponse,
                json!({
                    "text": resp.text,
                    "reasoning": resp.reasoning,
                    "tool_calls": resp.tool_calls,
                    "finish": resp.finish,
                    "usage": resp.usage,
                    "attempts": resp.attempts,
                    "elapsed_ms": resp.elapsed_ms,
                }),
            );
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
                        started,
                        deadline,
                        log,
                        stats,
                        history,
                        guards,
                        cx,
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

    /// Stage 1 of the context budget: when the prompt is estimated above `compact_at` of the room,
    /// replaces old tool results with stubs (no model call) and adds a note of what was done.
    #[allow(clippy::too_many_arguments)]
    fn manage_context(
        &self,
        history: &mut Vec<Message>,
        goal_start: usize,
        specs: &[ToolSpec],
        log: &Log<'_>,
        stats: &mut RunStats,
        guards: &mut Guards,
        cx: &mut CtxRun,
    ) -> Result<(), Stop> {
        let Some(limits) = self.context_limits() else {
            return Ok(());
        };
        let c = &self.cfg.context;
        let limit = limits.prompt_room();
        let trigger = (c.compact_at * limit as f64) as u64;
        let target = (c.compact_to * limit as f64) as u64;
        let before = cx.est.estimate(request_chars(history, specs));
        // A new pass waits until the prompt has grown by what the last one freed, unless the
        // prompt no longer fits.
        let grown = cx
            .last_pass_end
            .is_none_or(|end| before >= end + (trigger - target));
        if before > trigger && (grown || before > limit) {
            let estimate = |m: &[Message]| cx.est.estimate(request_chars(m, specs));
            let report = trim(
                history,
                goal_start,
                c.keep_recent,
                target,
                &estimate,
                &cx.read_paths,
            );
            if report.masked_results + report.masked_args > 0 {
                for p in &report.unread_paths {
                    guards.forget_read(p);
                }
                let note = cx.facts.note(count_masked(history));
                place_note(history, &note);
                stats.compactions += 1;
                let after = cx.est.estimate(request_chars(history, specs));
                log.event(
                    EventKind::Compaction,
                    json!({
                        "stage": "trim",
                        "estimate_before": before,
                        "estimate_after": after,
                        "limit": limit,
                        "masked_results": report.masked_results,
                        "masked_args": report.masked_args,
                    }),
                );
                cx.last_pass_end = Some(after);
            }
        }
        let now = cx.est.estimate(request_chars(history, specs));
        if now > limit {
            return Err(Stop::Blocked(format!(
                "context window full: about {now} tokens of {limit} after compaction"
            )));
        }
        Ok(())
    }

    /// Runs one tool call and records its result. Returns `Some(answer)` when it was a valid `finish`.
    #[allow(clippy::too_many_arguments)]
    async fn run_call(
        &self,
        tc: &ToolCall,
        ctx: &ToolCtx,
        child: &CancellationToken,
        started: Instant,
        deadline: Duration,
        log: &Log<'_>,
        stats: &mut RunStats,
        history: &mut Vec<Message>,
        guards: &mut Guards,
        cx: &mut CtxRun,
        nudges: &mut Vec<String>,
    ) -> Result<Option<String>, Stop> {
        log.event(
            EventKind::ToolCall,
            json!({ "id": tc.id, "name": tc.name, "arguments": tc.arguments }),
        );
        stats.tool_calls += 1;
        let t0 = Instant::now();

        let raw = if tc.arguments.trim().is_empty() {
            "{}"
        } else {
            &tc.arguments
        };
        let mut finished = None;
        let mut deadline_hit = false;
        let mut refused = false;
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
                    let remaining = deadline.saturating_sub(started.elapsed());
                    observed = Some(args.clone());
                    if let Some((guard, message)) = guards.before_call(&tc.name, &args) {
                        // Denied before it runs: a failed call, not a refused finish.
                        log_guard(log, guard, "deny", &message);
                        ToolOutput::err(message)
                    } else {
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
            let signal = guards.observe(&tc.name, args, &out);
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
                    cx.read_paths.insert(tc.id.clone(), p.to_string());
                }
            }
        }

        let content = cap(&out.content, self.cfg.tool_result_chars);
        if out.is_error && !refused && !matches!(stop, Some(Stop::GuardBlocked { .. })) {
            stats.failed_tool_calls += 1;
        }
        let mut payload = json!({
            "id": tc.id,
            "name": tc.name,
            "is_error": out.is_error,
            "content": content,
            "meta": out.meta,
            "duration_ms": t0.elapsed().as_millis() as u64,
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
        if let Some(stop) = stop {
            return Err(stop);
        }
        Ok(answer)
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

/// Marks the start of every placeholder result, so they can be told apart from real ones.
const NOT_RUN: &str = "not run:";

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
