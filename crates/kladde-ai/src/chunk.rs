use serde_json::{Value, json};

fn choice(delta: Value) -> Value {
    json!({"choices": [{"delta": delta}]})
}

pub(crate) fn content(text: &Value) -> Value {
    choice(json!({"content": text}))
}

pub(crate) fn tool_call(index: usize, mut call: Value) -> Value {
    call["index"] = json!(index);

    choice(json!({"tool_calls": [call]}))
}

pub(crate) fn source(url: &Value, title: &Value) -> Value {
    choice(
        json!({"annotations": [{"type": "url_citation", "url_citation": {"url": url, "title": title}}]}),
    )
}

pub(crate) fn reasoning(detail: Value) -> Value {
    choice(json!({"reasoning_details": [detail]}))
}

pub(crate) fn finish(reason: &str) -> Value {
    json!({"choices": [{"delta": {}, "finish_reason": reason}]})
}

pub(crate) fn usage(tokens: u64, searches: u64) -> Value {
    json!({"choices": [], "usage": {"total_tokens": tokens, "server_tool_use": {"web_search_requests": searches}}})
}
