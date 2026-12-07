use lm_model::{Message, ToolCall};

fn round_trip(m: Message) {
    let text = serde_json::to_string(&m).unwrap();
    let back: Message = serde_json::from_str(&text).unwrap();
    assert_eq!(back, m, "{text}");
}

#[test]
fn messages_round_trip_through_json() {
    let call = ToolCall {
        id: "c1".into(),
        name: "read_file".into(),
        arguments: "{\"path\":\"a.txt\"}".into(),
    };
    round_trip(Message::System { text: "sys".into() });
    round_trip(Message::User {
        text: "goal".into(),
    });
    round_trip(Message::Assistant {
        text: String::new(),
        reasoning: None,
        tool_calls: vec![],
    });
    round_trip(Message::Assistant {
        text: "reading".into(),
        reasoning: Some("because".into()),
        tool_calls: vec![call.clone(), call],
    });
    round_trip(Message::ToolResult {
        call_id: "c1".into(),
        content: "ok".into(),
        is_error: false,
    });
    round_trip(Message::ToolResult {
        call_id: "c1".into(),
        content: "no such file".into(),
        is_error: true,
    });
}
