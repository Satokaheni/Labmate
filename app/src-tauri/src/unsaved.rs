//! Which turns of a chat the model won't remember. The harness writes a turn's status and its
//! history in one transaction, so a turn that ended with a status other than `running` or
//! `interrupted` was saved, unless it lost a race: then another turn has its number too, and the
//! one that ended first is the one that was saved.

use lm_store::TurnRow;

use crate::run::Run;

/// The session ids of the turns whose history was not saved, in turn order.
///
/// - `running` or `interrupted` on a turn that isn't the live run: cut off before it was saved.
/// - Of the ended turns that share a number, every one that ended later than the earliest. Turns
///   that ended at the very same time are all counted as saved: nothing says which one won.
pub(crate) fn unsaved(turns: &[TurnRow], live: Option<&Run>) -> Vec<String> {
    let live_session = live.map(|run| live_session(turns, run));
    let cut_off = |t: &TurnRow| matches!(t.status.as_str(), "running" | "interrupted");
    turns
        .iter()
        .filter(|t| {
            if cut_off(t) {
                return live_session.as_ref() != Some(&Some(t.session.0.clone()));
            }
            let first_end = turns
                .iter()
                .filter(|o| o.turn == t.turn && !cut_off(o))
                .filter_map(|o| o.ended_at)
                .fold(f64::INFINITY, f64::min);
            t.ended_at.is_some_and(|e| e > first_end)
        })
        .map(|t| t.session.0.clone())
        .collect()
}

/// The session of the live run: the first one at its turn that an earlier attempt didn't leave
/// behind and that is still running, or that another process marked interrupted. A run still being
/// built has none yet.
fn live_session(turns: &[TurnRow], run: &Run) -> Option<String> {
    let (turn, skip, _agent) = run.live()?;
    turns
        .iter()
        .filter(|t| matches!(t.status.as_str(), "running" | "interrupted"))
        .find(|t| t.turn == turn && !skip.contains(&t.session))
        .map(|t| t.session.0.clone())
}
