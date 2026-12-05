//! The `finish` tool: how the model hands back its final answer.

use lm_model::ToolSpec;
use serde_json::{Value, json};

pub const NAME: &str = "finish";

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
