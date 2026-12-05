/// Truncates `text` to about `max_chars` chars, keeping the head and tail halves.
/// Counts chars, never bytes, so a UTF-8 char is never split.
pub fn cap(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let head_n = max_chars / 2;
    let tail_n = max_chars - head_n;
    let omitted = total - head_n - tail_n;
    let head_end = text
        .char_indices()
        .nth(head_n)
        .map_or(text.len(), |(i, _)| i);
    let tail_start = text
        .char_indices()
        .nth(total - tail_n)
        .map_or(text.len(), |(i, _)| i);
    format!(
        "{}\n…[{omitted} chars omitted]…\n{}",
        &text[..head_end],
        &text[tail_start..]
    )
}
