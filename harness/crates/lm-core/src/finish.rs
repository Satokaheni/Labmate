//! The `finish` tool: how the model hands back its final answer.

use lm_model::ToolSpec;
use serde_json::{Value, json};

/// The tool's name, as the model calls it.
pub const NAME: &str = "finish";

/// The `finish` tool's spec, as the model sees it.
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "Call this when the goal is complete (or cannot be completed) to end the \
                      run and hand back your final answer."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "answer": {"type": "string", "description": "The final answer for the user."}
            },
            "required": ["answer"]
        }),
    }
}

/// Extracts the answer, or explains what is wrong with the arguments.
pub fn answer(args: &Value) -> Result<String, String> {
    match args.get("answer") {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err("invalid argument `answer`: expected a string".into()),
        None => Err("missing required argument `answer`".into()),
    }
}

const REPLACEMENT: char = '\u{FFFD}';

/// Pulls the top-level `answer` string out of a `finish` call's JSON text as the text arrives,
/// so the answer can be shown while the model is still writing it. Keys, nested values and
/// other top-level members are skipped, including any that contain `"answer"` in a string.
///
/// `push` takes JSON text in any pieces, split anywhere between characters. It returns the
/// characters of the answer decoded since the last call. Once the answer string closes, or the
/// `answer` value is not a string, or the text is malformed, nothing more comes out.
#[derive(Default)]
pub struct AnswerStream {
    state: State,
    /// The member key being read, decoded.
    key: String,
    /// The string being read: a key, the answer, or a value skipped over.
    string: Str,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Before the top-level `{`.
    #[default]
    Open,
    /// Inside the top-level object, before a key.
    Members,
    /// Reading a member key.
    Key,
    /// After a key, before its `:`.
    Colon,
    /// After the `:`, before the value.
    Value,
    /// Skipping a value that is not the answer. `depth` counts open containers around the
    /// current place; `string` is set while inside a string.
    Skip { depth: u32, string: bool },
    /// Inside the answer string.
    Answer,
    /// Nothing more to read.
    Done,
}

impl AnswerStream {
    /// Feeds the next piece of the `finish` call's JSON text and returns the newly decoded
    /// characters of the answer.
    pub fn push(&mut self, fragment: &str) -> String {
        let mut out = String::new();
        for c in fragment.chars() {
            self.step(c, &mut out);
        }
        out
    }

    fn step(&mut self, c: char, out: &mut String) {
        match self.state {
            State::Open => match c {
                '{' => self.state = State::Members,
                c if c.is_whitespace() => {}
                _ => self.state = State::Done,
            },
            State::Members => match c {
                '"' => {
                    self.key.clear();
                    self.string = Str::default();
                    self.state = State::Key;
                }
                '}' => self.state = State::Done,
                c if c.is_whitespace() => {}
                _ => self.state = State::Done,
            },
            State::Key => match self.string.feed(c, &mut self.key) {
                Flow::End => self.state = State::Colon,
                Flow::Bad => self.state = State::Done,
                Flow::Go => {}
            },
            State::Colon => match c {
                ':' => self.state = State::Value,
                c if c.is_whitespace() => {}
                _ => self.state = State::Done,
            },
            State::Value => {
                if c.is_whitespace() {
                    return;
                }
                if self.key == "answer" {
                    if c == '"' {
                        self.string = Str::default();
                        self.state = State::Answer;
                    } else {
                        self.state = State::Done;
                    }
                } else {
                    self.state = State::Skip {
                        depth: 0,
                        string: false,
                    };
                    self.skip(c);
                }
            }
            State::Skip { .. } => self.skip(c),
            State::Answer => {
                // A closing quote, or text that isn't JSON: either way the answer is over.
                if self.string.feed(c, out) != Flow::Go {
                    self.state = State::Done;
                }
            }
            State::Done => {}
        }
    }

    /// One character of a value that is not the answer.
    fn skip(&mut self, c: char) {
        let State::Skip { depth, string } = self.state else {
            return;
        };
        if string {
            // The skipped text is decoded to be checked, and dropped.
            match self.string.feed(c, &mut String::new()) {
                Flow::Go => {}
                Flow::End => {
                    self.state = State::Skip {
                        depth,
                        string: false,
                    }
                }
                Flow::Bad => self.state = State::Done,
            }
            return;
        }
        match c {
            '"' => {
                self.string = Str::default();
                self.state = State::Skip {
                    depth,
                    string: true,
                };
            }
            '{' | '[' => {
                self.state = State::Skip {
                    depth: depth + 1,
                    string: false,
                }
            }
            '}' | ']' if depth > 0 => {
                self.state = State::Skip {
                    depth: depth - 1,
                    string: false,
                }
            }
            // The value is over: the next member, or the end of the object.
            ',' if depth == 0 => self.state = State::Members,
            '}' if depth == 0 => self.state = State::Done,
            _ => {}
        }
    }
}

/// Whether the string being read has ended, or the text turned out not to be JSON.
#[derive(Debug, PartialEq, Eq)]
enum Flow {
    Go,
    End,
    /// The text is not valid JSON: nothing more can be read from it.
    Bad,
}

/// Decodes the inside of one JSON string, a character at a time. A surrogate pair may be split
/// across pushes: the high half waits for its low half.
#[derive(Default)]
struct Str {
    escape: Escape,
    /// A high surrogate waiting for its low half.
    high: Option<u16>,
}

#[derive(Default, Clone, Copy)]
enum Escape {
    #[default]
    None,
    Backslash,
    /// Inside `\uXXXX`: `left` digits to go, `value` so far.
    Hex {
        left: u8,
        value: u32,
    },
}

impl Str {
    /// Decodes `c` into `out`. `End` at the closing quote, `Bad` at text that is not valid JSON.
    fn feed(&mut self, c: char, out: &mut String) -> Flow {
        match self.escape {
            Escape::Hex { left, value } => {
                let Some(d) = c.to_digit(16) else {
                    return Flow::Bad;
                };
                let value = value * 16 + d;
                if left > 1 {
                    self.escape = Escape::Hex {
                        left: left - 1,
                        value,
                    };
                } else {
                    self.escape = Escape::None;
                    self.unit(value as u16, out);
                }
                Flow::Go
            }
            Escape::Backslash => {
                self.escape = Escape::None;
                let decoded = match c {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        self.escape = Escape::Hex { left: 4, value: 0 };
                        return Flow::Go;
                    }
                    _ => return Flow::Bad,
                };
                self.flush_high(out);
                out.push(decoded);
                Flow::Go
            }
            Escape::None => match c {
                '"' => {
                    self.flush_high(out);
                    Flow::End
                }
                '\\' => {
                    self.escape = Escape::Backslash;
                    Flow::Go
                }
                _ => {
                    self.flush_high(out);
                    out.push(c);
                    Flow::Go
                }
            },
        }
    }

    /// A complete `\u` escape. A high surrogate waits for the low half that may follow it.
    fn unit(&mut self, u: u16, out: &mut String) {
        match (self.high.take(), u) {
            (Some(high), 0xDC00..=0xDFFF) => {
                let cp = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(u) - 0xDC00);
                out.push(char::from_u32(cp).unwrap_or(REPLACEMENT));
            }
            (pending, 0xD800..=0xDBFF) => {
                if pending.is_some() {
                    out.push(REPLACEMENT);
                }
                self.high = Some(u);
            }
            (pending, _) => {
                if pending.is_some() {
                    out.push(REPLACEMENT);
                }
                out.push(char::from_u32(u32::from(u)).unwrap_or(REPLACEMENT));
            }
        }
    }

    /// A high surrogate that no low half followed.
    fn flush_high(&mut self, out: &mut String) {
        if self.high.take().is_some() {
            out.push(REPLACEMENT);
        }
    }
}
