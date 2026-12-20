//! `AnswerStream`: the top-level `answer` string of a `finish` call, as its JSON text arrives.

use lm_core::finish::AnswerStream;
use serde_json::Value;

/// Pushes `text` one character at a time and joins what came out.
fn push_by_char(text: &str) -> String {
    let mut s = AnswerStream::default();
    let mut out = String::new();
    for c in text.chars() {
        out.push_str(&s.push(c.encode_utf8(&mut [0; 4])));
    }
    out
}

#[test]
fn one_char_at_a_time_decodes_like_serde() {
    let text = r#"{"answer":"a\nb \"q\" é 😀 back\\slash \u00e9"}"#;
    let want = serde_json::from_str::<Value>(text).unwrap()["answer"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(push_by_char(text), want);
}

#[test]
fn an_escape_is_held_until_it_is_complete() {
    let mut s = AnswerStream::default();
    assert_eq!(s.push(r#"{"answer":"x\"#), "x");
    assert_eq!(s.push("n"), "\n");
    assert_eq!(s.push(r#"\u00"#), "");
    assert_eq!(s.push("e9y"), "éy");
}

#[test]
fn a_surrogate_pair_is_held_until_its_low_half_arrives() {
    let mut s = AnswerStream::default();
    assert_eq!(s.push(r#"{"answer":"\ud83d"#), "");
    assert_eq!(s.push(r#"\ude00!"#), "😀!");
}

#[test]
fn a_key_before_answer_is_skipped_even_when_it_looks_like_answer() {
    let text =
        r#"{"note":"answer \"x\"","n":{"answer":"no","list":[1,"answer",{}]},"answer":"yes"}"#;
    assert_eq!(push_by_char(text), "yes");
}

#[test]
fn whitespace_around_the_colon_is_allowed() {
    assert_eq!(push_by_char(r#"{ "answer" :   "ok" }"#), "ok");
}

#[test]
fn a_non_string_answer_gives_nothing() {
    assert_eq!(push_by_char(r#"{"answer":5,"x":1}"#), "");
    assert_eq!(push_by_char(r#"{"answer":null}"#), "");
    assert_eq!(push_by_char(r#"{"answer":{"answer":"inner"}}"#), "");
}

#[test]
fn nothing_comes_after_the_string_closes() {
    let mut s = AnswerStream::default();
    assert_eq!(s.push(r#"{"answer":"a"} trailing"#), "a");
    assert_eq!(s.push(r#", "answer":"b""#), "");
}

#[test]
fn malformed_text_in_a_skipped_value_ends_it_for_good() {
    // `\q` is not an escape: nothing more comes out, even though an answer follows.
    assert_eq!(push_by_char(r#"{"note":"a\qb","answer":"hi"}"#), "");
    // The same for a bad `\u` escape in the key before the answer.
    assert_eq!(push_by_char(r#"{"a\u00zz":1,"answer":"hi"}"#), "");
}

#[test]
fn malformed_text_in_the_answer_stops_it_where_it_is() {
    assert_eq!(push_by_char(r#"{"answer":"ab\qcd"}"#), "ab");
}
