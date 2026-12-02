use serde_json::{Value, json};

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
        let position = self
            .pending
            .iter()
            .position(|call| result["tool_use_id"] == call.id.as_str())?;
        let call = self.pending.remove(position);
        let input: Value = serde_json::from_str(&call.input).ok()?;

        Some(
            json!({"type": DETAIL_TYPE, "call": {"id": call.id, "input": input}, "result": result}),
        )
    }
}

pub(super) fn blocks(detail: &Value) -> Option<[Value; 2]> {
    let id = identifier(&detail["call"]["id"])?;
    let query = bounded(&detail["call"]["input"]["query"], MAX_QUERY_LENGTH)?;
    let result = &detail["result"];
    let matches = detail["type"] == DETAIL_TYPE
        && result["type"] == "web_search_tool_result"
        && result["tool_use_id"] == id;

    if !matches {
        return None;
    }

    let content = content(&result["content"])?;

    Some([
        json!({"type": "server_tool_use", "id": id, "name": "web_search", "input": {"query": query}}),
        json!({"type": "web_search_tool_result", "tool_use_id": id, "content": content}),
    ])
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
