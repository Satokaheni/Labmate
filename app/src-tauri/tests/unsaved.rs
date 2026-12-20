//! Which turns of a chat the model won't remember: the view says so, after the store is reopened.

mod common;

use common::{Collect, Fixture, args, text, tool};
use labmate_app::ui_event::UiEvent;
use lm_core::permissions::{ApprovalAnswer, PermissionMode};
use lm_store::{ConversationId, SessionId, Store};
use serde_json::json;

/// A chat with one saved turn, made through the app. Returns its id.
async fn one_saved_turn(fx: &Fixture) -> String {
    let sink = Collect::new();
    let started = fx
        .sessions()
        .start(
            &fx.config(),
            args(None, &fx.ws(), "first", PermissionMode::FullAccess),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until_closed().await;
    started.conversation
}

/// What the view says is unsaved, from a freshly opened store.
fn unsaved(fx: &Fixture, conversation: &str) -> Vec<String> {
    fx.sessions().view(conversation).unwrap().unsaved
}

fn set(fx: &Fixture, sql: &str, session: &SessionId) {
    let db = rusqlite::Connection::open(fx.store()).unwrap();
    db.execute(sql, [&session.0]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_normal_chat_has_nothing_unsaved() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One."), text("Two.")]).await;
    let id = one_saved_turn(&fx).await;
    let sink = Collect::new();
    fx.sessions()
        .start(
            &fx.config(),
            args(
                Some(id.clone()),
                &fx.ws(),
                "second",
                PermissionMode::FullAccess,
            ),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until_closed().await;
    assert_eq!(unsaved(&fx, &id), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_killed_run_is_unsaved_after_reopening() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One.")]).await;
    let id = one_saved_turn(&fx).await;
    // The app was killed mid-run: a session at turn 2 that stays `running`.
    let store = Store::open(&fx.store()).unwrap();
    let left = store
        .new_session(&ConversationId(id.clone()), 2, "lost", "mock", "x")
        .unwrap();
    drop(store);
    assert_eq!(unsaved(&fx, &id), vec![left.0.clone()]);
    // The same once it was marked interrupted, as a resume does.
    set(
        &fx,
        "UPDATE sessions SET status = 'interrupted' WHERE id = ?1",
        &left,
    );
    assert_eq!(unsaved(&fx, &id), vec![left.0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_turn_was_saved() {
    let fx = Fixture::new().await;
    fx.script(vec![text("One.")]).await;
    let id = one_saved_turn(&fx).await;
    let conv = ConversationId(id.clone());
    let store = Store::open(&fx.store()).unwrap();
    let s = store.new_session(&conv, 2, "stopped", "mock", "x").unwrap();
    assert!(
        store
            .finish_turn(&s, "cancelled", &conv, 1, "mock", "[]")
            .unwrap()
    );
    drop(store);
    assert_eq!(unsaved(&fx, &id), Vec::<String>::new());
}

/// Two writers continue turn 2; whichever ends first is saved. Returns the chat and the two
/// sessions, the winner first.
async fn lost_race(fx: &Fixture) -> (String, SessionId, SessionId) {
    fx.script(vec![text("One.")]).await;
    let id = one_saved_turn(fx).await;
    let conv = ConversationId(id.clone());
    let store = Store::open(&fx.store()).unwrap();
    let a = store.new_session(&conv, 2, "a", "mock", "x").unwrap();
    let b = store.new_session(&conv, 2, "b", "mock", "x").unwrap();
    assert!(
        store
            .finish_turn(&a, "done", &conv, 1, "mock", "[]")
            .unwrap()
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(
        !store
            .finish_turn(&b, "done", &conv, 1, "mock", "[]")
            .unwrap()
    );
    (id, a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_later_ended_turn_of_a_lost_race_is_unsaved() {
    let fx = Fixture::new().await;
    let (id, _won, lost) = lost_race(&fx).await;
    assert_eq!(unsaved(&fx, &id), vec![lost.0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_race_is_read_by_end_time_not_by_start_order() {
    // The other way round: the session that started second ended first and won.
    let fx = Fixture::new().await;
    fx.script(vec![text("One.")]).await;
    let id = one_saved_turn(&fx).await;
    let conv = ConversationId(id.clone());
    let store = Store::open(&fx.store()).unwrap();
    let a = store.new_session(&conv, 2, "a", "mock", "x").unwrap();
    let b = store.new_session(&conv, 2, "b", "mock", "x").unwrap();
    assert!(
        store
            .finish_turn(&b, "done", &conv, 1, "mock", "[]")
            .unwrap()
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(
        !store
            .finish_turn(&a, "done", &conv, 1, "mock", "[]")
            .unwrap()
    );
    drop(store);
    assert_eq!(unsaved(&fx, &id), vec![a.0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_turns_that_ended_at_the_same_time_both_count_as_saved() {
    let fx = Fixture::new().await;
    let (id, won, lost) = lost_race(&fx).await;
    for s in [&won, &lost] {
        set(
            &fx,
            "UPDATE sessions SET ended_at = 5000.0 WHERE id = ?1",
            s,
        );
    }
    assert_eq!(unsaved(&fx, &id), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_run_is_not_unsaved_but_one_left_behind_it_is() {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        text("One."),
        tool("new", "shell", json!({"command": "echo new"})),
        text("Done."),
    ])
    .await;
    let id = one_saved_turn(&fx).await;
    let store = Store::open(&fx.store()).unwrap();
    let left = store
        .new_session(&ConversationId(id.clone()), 2, "lost", "mock", "x")
        .unwrap();
    drop(store);
    let sessions = fx.sessions();
    let sink = Collect::new();
    sessions
        .start(
            &fx.config(),
            args(
                Some(id.clone()),
                &fx.ws(),
                "now",
                PermissionMode::WorkspaceWrite,
            ),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    // Waiting for an answer: the live session is running, and not unsaved.
    assert_eq!(sessions.view(&id).unwrap().unsaved, vec![left.0.clone()]);
    sessions
        .answer(&id, "new", "echo new", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    sink.until_closed().await;
    assert_eq!(unsaved(&fx, &id), vec![left.0]);
}

/// A live run waits for an answer while the command line, another process, has a session with the
/// same turn number. Returns what the view says is unsaved in each state.
async fn live_beside_another_process(interrupted: bool) -> (Vec<String>, String) {
    let fx = Fixture::new().await;
    fx.write_harness(&["write_file", "list_dir", "shell"]);
    fx.script(vec![
        text("One."),
        tool("new", "shell", json!({"command": "echo new"})),
        text("Done."),
    ])
    .await;
    let id = one_saved_turn(&fx).await;
    let sessions = fx.sessions();
    let sink = Collect::new();
    let started = sessions
        .start(
            &fx.config(),
            args(
                Some(id.clone()),
                &fx.ws(),
                "now",
                PermissionMode::WorkspaceWrite,
            ),
            sink.clone(),
        )
        .await
        .unwrap();
    sink.until(|e| matches!(&e.event, UiEvent::ApprovalAsked { .. }))
        .await;
    // `labmate chat --resume` starts the same turn number in its own session.
    let store = Store::open(&fx.store()).unwrap();
    let theirs = store
        .new_session(&ConversationId(id.clone()), 2, "elsewhere", "mock", "x")
        .unwrap();
    drop(store);
    if interrupted {
        // And resuming marks this app's session interrupted.
        let ours = SessionId(started.session.clone());
        set(
            &fx,
            "UPDATE sessions SET status = 'interrupted' WHERE id = ?1",
            &ours,
        );
    }
    let shown = sessions.view(&id).unwrap().unsaved;
    sessions
        .answer(&id, "new", "echo new", ApprovalAnswer::AllowOnce)
        .await
        .unwrap();
    sink.until_closed().await;
    (shown, theirs.0)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_live_turn_is_never_unsaved_beside_another_process() {
    let (shown, theirs) = live_beside_another_process(false).await;
    assert_eq!(shown, vec![theirs], "only the other process's turn");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_live_turn_is_never_unsaved_after_another_process_marked_it_interrupted() {
    let (shown, theirs) = live_beside_another_process(true).await;
    assert_eq!(shown, vec![theirs], "only the other process's turn");
}
