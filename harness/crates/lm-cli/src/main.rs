//! `labmate`: run a goal, chat, or print a session trace.

mod approve;
mod chat;
mod conversations;
mod paths;
mod run;
mod trace;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(name = "labmate", version, about = "Labmate agent harness")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run one goal to completion.
    Run {
        goal: String,
        #[command(flatten)]
        common: run::Common,
        /// Print one JSON result object on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Read goals from stdin, keeping one conversation.
    Chat {
        #[command(flatten)]
        common: run::Common,
        /// Continue a saved conversation: a full id, a unique prefix, or `latest`.
        #[arg(long, value_name = "ID")]
        resume: Option<String>,
    },
    /// List saved conversations, newest first.
    Conversations {
        #[arg(long)]
        store: Option<PathBuf>,
    },
    /// Print a session's event timeline.
    Trace {
        /// Session id (default: the latest session).
        session: Option<String>,
        #[arg(long)]
        store: Option<PathBuf>,
    },
}

/// The first SIGINT/SIGTERM cancels the run; a second one exits at once.
fn install_signals(cancel: CancellationToken) {
    tokio::spawn(async move {
        #[cfg(unix)]
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("install SIGTERM handler");
        for n in 0..2 {
            #[cfg(unix)]
            {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
            }
            if n == 0 {
                eprintln!("labmate: cancelling (signal again to exit now)");
                cancel.cancel();
            }
        }
        std::process::exit(130);
    });
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let cancel = CancellationToken::new();
    let code = match cli.cmd {
        Cmd::Run { goal, common, json } => {
            install_signals(cancel.clone());
            run::run(&goal, &common, json, cancel).await
        }
        Cmd::Chat { common, resume } => {
            install_signals(cancel.clone());
            chat::chat(&common, resume.as_deref(), cancel).await
        }
        Cmd::Conversations { store } => conversations::conversations(store),
        Cmd::Trace { session, store } => trace::trace(session, store),
    };
    std::process::exit(code);
}
