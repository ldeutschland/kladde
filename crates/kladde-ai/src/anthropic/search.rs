use serde_json::{Value, json};
use std::collections::HashSet;

const DETAIL_TYPE: &str = "anthropic.web_search";
const KEPT_BYTES: usize = 150_000;
const MAX_INPUT_LENGTH: usize = 4_096;
const MAX_QUERY_LENGTH: usize = 1_000;
const MAX_ID_LENGTH: usize = 200;
const MAX_URL_LENGTH: usize = 2_048;
const MAX_TITLE_LENGTH: usize = 1_000;
const MAX_AGE_LENGTH: usize = 100;

struct Call {
    index: u64,
    id: String,
    input: String,
}

#[derive(Default)]
pub(super) struct Searches {
    pending: Vec<Call>,
    pub(super) count: u64,
}

impl Searches {
    pub(super) fn start(&mut self, index: u64, block: &Value) {
        let Some(id) = block["id"].as_str() else {
            return;
        };

        if block["name"] == "web_search" {
            self.pending.push(Call {
                index,
                id: id.into(),
                input: String::new(),
            });
        }
    }

    pub(super) fn input(&mut self, index: u64, partial: &str) {
        let Some(call) = self.pending.iter_mut().find(|call| call.index == index) else {
            return;
        };

        if call.input.len() + partial.len() <= MAX_INPUT_LENGTH {
            call.input.push_str(partial);
        }
    }

    pub(super) fn finish(&mut self, result: &Value) -> Option<Value> {
        self.count += 1;
        let Some(position) = self
            .pending
            .iter()
            .position(|call| result["tool_use_id"] == call.id.as_str())
        else {
            return Some(json!({"type": DETAIL_TYPE, "result": result}));
        };

        let call = recorded(self.pending.remove(position))?;

        Some(json!({"type": DETAIL_TYPE, "call": call, "result": result}))
    }

    pub(super) fn open_calls(&mut self) -> Vec<Value> {
        self.pending
            .drain(..)
            .filter_map(recorded)
            .map(|call| json!({"type": DETAIL_TYPE, "call": call}))
            .collect()
    }
}

fn recorded(call: Call) -> Option<Value> {
    let input: Value = serde_json::from_str(&call.input).ok()?;

    Some(json!({"id": call.id, "input": input}))
}

pub(super) struct Replay {
    called: HashSet<String>,
    answered: HashSet<String>,
}

impl Replay {
    pub(super) fn of(messages: &[Value]) -> Self {
        let mut replay = Self {
            called: HashSet::new(),
            answered: HashSet::new(),
        };

        let replayed = messages
            .iter()
            .flat_map(|message| {
                message["reasoning_details"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(blocks)
            .flatten();

        for block in replayed {
            replay.called.extend(block["id"].as_str().map(String::from));
            replay
                .answered
                .extend(block["tool_use_id"].as_str().map(String::from));
        }

        replay
    }

    pub(super) fn keeps(&self, block: &Value, open_calls_allowed: bool) -> bool {
        let known = |field: &str, ids: &HashSet<String>| {
            block[field].as_str().is_some_and(|id| ids.contains(id))
        };

        match block["type"].as_str() {
            Some("server_tool_use") => open_calls_allowed || known("id", &self.answered),
            Some("web_search_tool_result") => known("tool_use_id", &self.called),
            _ => true,
        }
    }
}

pub(super) fn blocks(detail: &Value) -> Option<Vec<Value>> {
    if detail["type"] != DETAIL_TYPE {
        return None;
    }

    let call = &detail["call"];
    let result = &detail["result"];

    match (call.is_null(), result.is_null()) {
        (false, false) => {
            let call = call_block(call)?;
            let result = result_block(result)?;

            (call["id"] == result["tool_use_id"]).then(|| vec![call, result])
        }
        (false, true) => Some(vec![call_block(call)?]),
        (true, false) => Some(vec![result_block(result)?]),
        (true, true) => None,
    }
}

fn call_block(call: &Value) -> Option<Value> {
    let id = identifier(&call["id"])?;
    let query = bounded(&call["input"]["query"], MAX_QUERY_LENGTH)?;

    Some(
        json!({"type": "server_tool_use", "id": id, "name": "web_search", "input": {"query": query}}),
    )
}

fn result_block(result: &Value) -> Option<Value> {
    let id = identifier(&result["tool_use_id"])?;
    let content = content(&result["content"])?;

    (result["type"] == "web_search_tool_result")
        .then(|| json!({"type": "web_search_tool_result", "tool_use_id": id, "content": content}))
}

fn bounded(value: &Value, max_length: usize) -> Option<&str> {
    value.as_str().filter(|text| text.len() <= max_length)
}

fn identifier(value: &Value) -> Option<&str> {
    bounded(value, MAX_ID_LENGTH).filter(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

fn content(content: &Value) -> Option<Value> {
    match content.as_array() {
        Some(results) => results
            .iter()
            .map(found_page)
            .collect::<Option<Vec<_>>>()
            .map(Value::from),
        None => search_error(content),
    }
}

fn found_page(result: &Value) -> Option<Value> {
    let url = bounded(&result["url"], MAX_URL_LENGTH)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))?;
    let title = bounded(&result["title"], MAX_TITLE_LENGTH)?;
    let encrypted = result["encrypted_content"].as_str()?;
    let age = &result["page_age"];
    let valid = result["type"] == "web_search_result"
        && (age.is_null() || bounded(age, MAX_AGE_LENGTH).is_some());

    valid.then(|| json!({"type": "web_search_result", "url": url, "title": title, "encrypted_content": encrypted, "page_age": age}))
}

fn search_error(content: &Value) -> Option<Value> {
    let code = identifier(&content["error_code"])?;

    (content["type"] == "web_search_tool_result_error")
        .then(|| json!({"type": "web_search_tool_result_error", "error_code": code}))
}

pub(crate) fn keep_recent(messages: &mut [Value]) {
    let mut kept = 0;

    for message in messages.iter_mut().rev() {
        let Some(fields) = message.as_object_mut() else {
            continue;
        };

        let size = fields
            .get("reasoning_details")
            .map_or(0, |details| details.to_string().len());

        if kept + size <= KEPT_BYTES {
            kept += size;

            continue;
        }

        fields.remove("reasoning_details");
    }
}
