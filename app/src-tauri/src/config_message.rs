//! The words for a config or setup problem. A config file can hold a key pasted into the wrong
//! setting, so nothing a config line says is shown as written: the message names the file and the
//! setting, and omits any value it is not sure of.

use crate::error::is_store_text;

const FILES: [&str; 2] = ["harness.toml", "models.toml"];

/// Reduces a setup message to one plain sentence that never quotes a value from a config file.
///
/// The rules, in order:
/// - a TOML syntax error: the file and the position only;
/// - `environment variable X is not set`: X when it looks like a variable name, otherwise a
///   sentence saying `api_key_env` takes a name, not the key;
/// - a wrong type or an unknown value: the file and the setting (the setting is read from the
///   line the error points at, and only its name is kept);
/// - an unknown model: its name, which is harmless;
/// - any other message with a quote in it: the file and the setting, never the quoted value;
/// - anything else: its first line.
pub(crate) fn setup_message(message: &str) -> String {
    if is_store_text(message) {
        return "Labmate couldn't use its store.".to_string();
    }
    let first = message.lines().next().unwrap_or("").trim().to_string();
    if let Some(sentence) = toml_position(message) {
        return sentence;
    }
    let unset = first
        .find("environment variable ")
        .and_then(|i| first[i + "environment variable ".len()..].strip_suffix(" is not set"));
    if let Some(name) = unset {
        return if is_env_name(name) {
            format!("environment variable {name} is not set.")
        } else {
            "models.toml: api_key_env must be the name of an environment variable, not the key itself."
                .to_string()
        };
    }
    let file = file_of(&first);
    let file_or = file.unwrap_or("A config file");
    if first.contains("invalid type") || first.contains("unknown variant") {
        let what = if first.contains("invalid type") {
            "a value of the wrong type"
        } else {
            "an unknown value"
        };
        return match snippet_key(message) {
            Some(setting) => format!("{file_or} has {what} for {setting}."),
            None => format!("{file_or} has {what}."),
        };
    }
    let unknown = first
        .strip_prefix("unknown model \"")
        .and_then(|rest| rest.split_once('"'))
        .map(|(name, _)| name)
        .filter(|name| is_name(name));
    if let Some(name) = unknown {
        return format!("No model named {name} is defined in models.toml.");
    }
    if first.contains('"') || first.contains('`') {
        let rest = match file {
            Some(f) => first[f.len() + 2..].to_string(),
            None => first.clone(),
        };
        let model = rest
            .strip_prefix('[')
            .and_then(|body| body.split_once("] "))
            .filter(|(model, _)| is_name(model));
        if let Some((model, after)) = model {
            let setting = leading_name(after).unwrap_or("a setting");
            return format!("{file_or}: {setting} for model {model} isn't valid.");
        }
        let dotted = rest
            .split_once(": ")
            .filter(|(setting, _)| is_dotted(setting));
        if let Some((setting, _)) = dotted {
            return format!("{file_or}: {setting} isn't valid.");
        }
        return format!("{file_or} has a value that isn't valid.");
    }
    first
}

/// `harness.toml` or `models.toml` when the message starts with one of them.
fn file_of(first: &str) -> Option<&'static str> {
    let (name, _) = first.split_once(": ")?;
    FILES.iter().copied().find(|f| *f == name)
}

/// The key of the line a TOML error points at: the snippet's `N | key = value` line, only the
/// key part. The value is never kept.
fn snippet_key(message: &str) -> Option<String> {
    message.lines().find_map(|line| {
        let (num, rest) = line.split_once(" | ")?;
        if num.trim().is_empty() || !num.trim().chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let (key, _) = rest.split_once('=')?;
        let key = key.trim();
        is_dotted(key).then(|| key.to_string())
    })
}

/// The file and position of a TOML syntax error, as one sentence.
fn toml_position(message: &str) -> Option<String> {
    const AT: &str = " TOML parse error at line ";
    let at = message.find(AT)?;
    let file = message[..at]
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(':')
        .trim();
    let file = if file.is_empty() {
        "A config file"
    } else {
        file
    };
    let rest = &message[at + AT.len()..];
    let line: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let column = rest
        .find("column ")
        .map(|i| {
            rest[i + "column ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .unwrap_or_default();
    Some(if column.is_empty() {
        format!("{file} has a mistake at line {line}.")
    } else {
        format!("{file} has a mistake at line {line}, column {column}.")
    })
}

fn is_env_name(s: &str) -> bool {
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

/// A setting's name: letters, digits, underscores and dots.
fn is_dotted(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
}

fn leading_name(s: &str) -> Option<&str> {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(s.len());
    let word = &s[..end];
    (!word.is_empty()).then_some(word)
}
