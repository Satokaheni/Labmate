//! `labmate conversations`: the saved conversations, newest first.

use std::path::PathBuf;

use lm_store::Store;

use crate::paths;

pub fn conversations(store: Option<PathBuf>) -> i32 {
    match try_conversations(store) {
        Ok(()) => 0,
        Err(msg) => {
            eprintln!("labmate: {msg}");
            2
        }
    }
}

fn try_conversations(store: Option<PathBuf>) -> Result<(), String> {
    let path = paths::store_path(store);
    if !path.is_file() {
        eprintln!("no conversations");
        return Ok(());
    }
    let store =
        Store::open(&path).map_err(|e| format!("cannot open store {}: {e}", path.display()))?;
    let rows = store.conversations().map_err(|e| e.to_string())?;
    if rows.is_empty() {
        eprintln!("no conversations");
    }
    for row in rows {
        let plural = if row.turns == 1 { "" } else { "s" };
        println!("{}  {} turn{plural}  {}", row.id.0, row.turns, row.title);
    }
    Ok(())
}
