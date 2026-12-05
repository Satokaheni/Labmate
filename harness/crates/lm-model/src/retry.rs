//! Retry policy for model requests.

use std::time::Duration;

const TEMPLATE_MARKERS: [&str; 7] = [
    "chat template",
    "chat_template",
    "jinja",
    "system message must be at the beginning",
    "conversation roles must alternate",
    "after system message",
    "unable to apply chat template",
];

/// True when a 500 body shows the server cannot render the conversation; retrying cannot help.
pub fn is_template_error(body: &str) -> bool {
    let b = body.to_lowercase();
    TEMPLATE_MARKERS.iter().any(|m| b.contains(m))
}

/// Backoff after failed attempt number `attempt` (1-based): 0.5 s x 2^(n-1), capped at 4 s.
pub fn backoff(attempt: u32) -> Duration {
    let ms = 500u64.saturating_mul(1u64 << (attempt.saturating_sub(1)).min(10));
    Duration::from_millis(ms.min(4000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let v: Vec<u64> = (1..=5).map(|n| backoff(n).as_millis() as u64).collect();
        assert_eq!(v, vec![500, 1000, 2000, 4000, 4000]);
    }

    #[test]
    fn template_markers_match_case_insensitively() {
        assert!(is_template_error("Jinja Exception"));
        assert!(is_template_error("Conversation roles must alternate"));
        assert!(!is_template_error("out of memory"));
    }
}
