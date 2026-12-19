//! The words for a config or setup problem. A config file can hold a key pasted into the wrong
//! setting, so nothing a config line says is shown as written: the message names the file and the
//! setting to fix, and never a value or a model's name.
//!
//! The rules match the whole message, not its first line, so a value on a later line is seen and
//! dropped. A message no rule knows shows only the file's name and "has a value that isn't valid",
//! and its text goes nowhere, not even the log, since it may hold the key. The tests in
//! `tests/config_messages.rs` build each row by running the real loaders, so these rules are
//! checked against what the loaders write.
//!
//! One exception is kept on purpose. A bad `system_prompt` or `prompt_rules` entry is reported by
//! its setting, not by its path, because a path is what the user typed and a key pasted there
//! would show. The bootstrap check words it itself (see `models.rs`).

use crate::error::is_store_text;

const FILES: [&str; 2] = ["harness.toml", "models.toml"];
const FALLBACK: &str = "A config file has a value that isn't valid.";
const API_KEY_ENV: &str =
    "models.toml: api_key_env must be the name of an environment variable, not the key itself.";

/// Reduces a setup message to plain sentences that never quote a value from a config file.
pub(crate) fn setup_message(message: &str) -> String {
    if is_store_text(message) {
        return "Labmate couldn't use its store.".to_string();
    }
    // A runtime model error carries this prefix; the rules below read what follows it.
    let text = message.trim();
    let body = text.strip_prefix("model config error: ").unwrap_or(text);
    env_variable(body)
        .or_else(|| toml_sentence(body))
        .or_else(|| model_entry(body))
        .or_else(|| file_entry(body))
        .or_else(|| app_setup(body))
        .unwrap_or_else(|| FALLBACK.to_string())
}

/// `environment variable X is not set`: X when it is a variable's name. Anything else in that
/// place is the key itself, so it gets the sentence that says `api_key_env` takes a name.
fn env_variable(body: &str) -> Option<String> {
    const WORD: &str = "environment variable ";
    const END: &str = " is not set";
    let start = body.find(WORD)? + WORD.len();
    let end = body[start..].find(END)?;
    let name = &body[start..start + end];
    Some(if is_env_name(name) {
        format!("environment variable {name} is not set.")
    } else {
        API_KEY_ENV.to_string()
    })
}

/// A TOML syntax error gives the file and the position. A missing setting is named.
fn toml_sentence(body: &str) -> Option<String> {
    const AT: &str = " TOML parse error at line ";
    let at = body.find(AT)?;
    let file = file_as_written(&body[..at]);
    if let Some(name) = quoted_after(body, "missing field `") {
        return Some(if is_dotted(name) {
            format!("{file} is missing {name}.")
        } else {
            format!("{file} is missing a setting.")
        });
    }
    let rest = &body[at + AT.len()..];
    let line = digits(rest);
    let column = rest
        .find("column ")
        .map(|i| digits(&rest[i + "column ".len()..]));
    Some(match column.filter(|c| !c.is_empty()) {
        Some(column) => format!("{file} has a mistake at line {line}, column {column}."),
        None => format!("{file} has a mistake at line {line}."),
    })
}

/// A model's problem: `models.toml: [name] message`. The model's name is not shown, and the
/// message is matched to a known sentence about its setting.
fn model_entry(body: &str) -> Option<String> {
    let rest = body.strip_prefix("models.toml: [")?;
    let (_name, msg) = rest.split_once("] ")?;
    Some(model_message(msg))
}

fn model_message(msg: &str) -> String {
    const CLI_ONLY: [&str; 3] = ["effort", "cli_command", "cli_model"];
    if msg == "auth must set exactly one of api_key, api_key_env" {
        return "models.toml: a model's auth must set exactly one of api_key or api_key_env."
            .into();
    }
    if msg == "base_url is required for provider openai" {
        return "models.toml: base_url is required for provider openai.".into();
    }
    if msg == "effort is required for provider claude_cli" {
        return "models.toml: effort is required for provider claude_cli.".into();
    }
    if msg.starts_with("effort '") && msg.contains(" is not one of ") {
        return "models.toml: effort must be one of low, medium, high, xhigh, max.".into();
    }
    if let Some(key) = msg
        .strip_suffix(" is only allowed for provider claude_cli")
        .filter(|key| CLI_ONLY.contains(key))
    {
        return format!("models.toml: {key} is only allowed for provider claude_cli.");
    }
    if let Some(key) = msg
        .strip_suffix(" is not allowed for provider claude_cli")
        .filter(|key| is_dotted(key))
    {
        return format!("models.toml: {key} is not allowed for provider claude_cli.");
    }
    if let Some(key) = msg
        .strip_suffix(" must not be empty")
        .filter(|key| is_dotted(key))
    {
        return format!("models.toml: {key} must not be empty.");
    }
    if let Some(key) = msg
        .strip_suffix(" must be greater than 0")
        .filter(|key| is_dotted(key))
    {
        return format!("models.toml: {key} must be greater than 0.");
    }
    if msg.starts_with("chat_template_kwargs:") {
        return "models.toml: chat_template_kwargs isn't valid.".into();
    }
    "models.toml has a value that isn't valid.".into()
}

/// A message that starts with a config file's name: its type errors, unknown names, missing
/// settings, bounds, regexes and unreadable files, each reduced to the setting it is about.
fn file_entry(body: &str) -> Option<String> {
    let (file, rest) = FILES
        .iter()
        .find_map(|f| body.strip_prefix(f)?.strip_prefix(": ").map(|r| (*f, r)))?;
    if rest.starts_with("cannot read: ") {
        return Some(format!("{file} can't be read."));
    }
    if rest.starts_with("invalid type") {
        return Some(match in_setting(rest) {
            Some(s) => format!("{file} has a value of the wrong type for {s}."),
            None => format!("{file} has a value of the wrong type."),
        });
    }
    if rest.starts_with("unknown variant") {
        return Some(match in_setting(rest) {
            Some(s) => format!("{file} has an unknown value for {s}."),
            None => format!("{file} has an unknown value."),
        });
    }
    if let Some(name) = quoted_after(rest, "missing field `") {
        return Some(if is_dotted(name) {
            format!("{file} is missing {name}.")
        } else {
            format!("{file} is missing a setting.")
        });
    }
    if let Some(name) = quoted_after(rest, "unknown field `") {
        return Some(if is_dotted(name) {
            format!("{file} has an unknown setting: {name}.")
        } else {
            format!("{file} has an unknown setting.")
        });
    }
    if let Some((setting, tail)) = rest
        .split_once(" must be at least ")
        .filter(|(setting, _)| is_dotted(setting))
    {
        return Some(format!(
            "{file}: {setting} must be at least {}.",
            digits(tail)
        ));
    }
    if rest.starts_with("context: need 0 < compact_to") {
        return Some(
            "harness.toml: context settings must satisfy 0 < compact_to < compact_at < 1.".into(),
        );
    }
    if let Some((setting, _)) = rest
        .split_once(": ")
        .filter(|(setting, _)| is_dotted(setting))
    {
        return Some(format!("{file}: {setting} isn't valid."));
    }
    Some(format!("{file} has a value that isn't valid."))
}

/// Messages from the app's own setup that name no config value.
fn app_setup(body: &str) -> Option<String> {
    if let Some(rest) = body.strip_prefix("unknown model \"") {
        let (name, _) = rest.split_once('"')?;
        return is_name(name).then(|| format!("No model named {name} is defined in models.toml."));
    }
    if body.starts_with("unknown tools") && body.contains("harness.toml") {
        return Some("harness.toml names tools that Labmate doesn't have.".into());
    }
    if body.starts_with("unknown tool") && body.contains("harness.toml") {
        return Some("harness.toml names a tool that Labmate doesn't have.".into());
    }
    if body.contains("thinking budget can't be set for claude_cli") {
        return Some("models.toml: a thinking budget can't be set for a claude_cli model.".into());
    }
    if body.starts_with("cannot read ") {
        return Some("A prompt file can't be read.".into());
    }
    if body.starts_with("workspace ") && body.contains(" does not exist") {
        return Some("This chat's folder can't be found.".into());
    }
    if body.starts_with("conversation ") && body.contains(" works in ") {
        return Some("This chat is saved in a different folder.".into());
    }
    if body.starts_with("conversation ") && body.contains("no longer defines") {
        return Some("This chat's model isn't defined in models.toml any more.".into());
    }
    if body.starts_with("cannot create ") {
        return Some("Labmate couldn't create a folder it needs.".into());
    }
    None
}

/// The file name as the message wrote it, without its trailing colon.
fn file_as_written(before: &str) -> &str {
    let name = before.trim().trim_end_matches(':').trim();
    if FILES.contains(&name) {
        name
    } else {
        "A config file"
    }
}

/// The setting named on the `in `a.b`` line that serde adds after a type error.
fn in_setting(rest: &str) -> Option<&str> {
    rest.lines().find_map(|line| {
        let name = line.strip_prefix("in `")?.strip_suffix('`')?;
        is_dotted(name).then_some(name)
    })
}

/// The text between `marker` and the next backtick, when it is a setting's name.
fn quoted_after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let start = text.find(marker)? + marker.len();
    let end = text[start..].find('`')?;
    Some(&text[start..start + end])
}

/// The leading run of digits.
fn digits(s: &str) -> String {
    s.chars().take_while(|c| c.is_ascii_digit()).collect()
}

/// A variable name: upper-case letters, digits and underscores, not starting with a digit.
pub(crate) fn is_env_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// A model's name, or any other single word that is safe to show.
fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// A setting's name: letters, digits, underscores and dots, starting with a letter or underscore.
fn is_dotted(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
}
