//! Writes the TypeScript bindings for the view's types into `ui/src/bindings`.
//!
//! ts-rs can write them itself, but its output ends lines with spaces, which the repo's
//! pre-commit trailing-whitespace hook strips. The bindings would then never match what
//! `cargo test` writes, so this trims the spaces the same way before writing.

use std::fs;
use std::path::{Path, PathBuf};

use labmate_app::app_state::Bootstrap;
use labmate_app::catalog::{ConversationInfo, ConversationView};
use labmate_app::commands::AnswerChoice;
use labmate_app::meter::Measurement;
use labmate_app::model_check::ModelCheck;
use labmate_app::models::{ConfigState, ModelInfo};
use labmate_app::sessions::{StartArgs, Started};
use labmate_app::settings::Settings;
use labmate_app::ui_event::{CallView, Facts, UiEnvelope, UiEvent};
use ts_rs::{Config, TS};

fn bindings_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui/src/bindings")
}

fn write_one<T: TS + 'static>(cfg: &Config, dir: &Path) {
    let text = T::export_to_string(cfg).expect("ts-rs renders the type");
    let trimmed: String = text
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(
        dir.join(format!("{}.ts", T::ident(cfg))),
        format!("{trimmed}\n"),
    )
    .expect("the bindings folder is writable");
}

#[test]
fn bindings_are_written() {
    let dir = bindings_dir();
    fs::create_dir_all(&dir).expect("the bindings folder can be created");
    let cfg = Config::new();
    write_one::<UiEnvelope>(&cfg, &dir);
    write_one::<UiEvent>(&cfg, &dir);
    write_one::<CallView>(&cfg, &dir);
    write_one::<Facts>(&cfg, &dir);
    write_one::<Measurement>(&cfg, &dir);
    write_one::<Started>(&cfg, &dir);
    write_one::<StartArgs>(&cfg, &dir);
    write_one::<ConversationInfo>(&cfg, &dir);
    write_one::<ConversationView>(&cfg, &dir);
    write_one::<Bootstrap>(&cfg, &dir);
    write_one::<Settings>(&cfg, &dir);
    write_one::<ConfigState>(&cfg, &dir);
    write_one::<ModelInfo>(&cfg, &dir);
    write_one::<ModelCheck>(&cfg, &dir);
    write_one::<AnswerChoice>(&cfg, &dir);
}
