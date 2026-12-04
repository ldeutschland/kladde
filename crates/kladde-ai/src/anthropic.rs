use crate::{
    Connection, Error, Model, Turn, chunk, each_event, message_text, post_with_retries,
    provider_error,
};

use reqwest::RequestBuilder;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(crate) mod search;

const VERSION: &str = "2023-06-01";
const WEB_SEARCH_TOOL: &str = "web_search_20250305";
const WEB_SEARCHES_PER_REQUEST: u32 = 1;
const INPUT_TOKEN_FIELDS: [&str; 3] = [
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
];

pub(crate) fn authorized(request: RequestBuilder, key: &str) -> RequestBuilder {
    request
        .header("x-api-key", key)
        .header("anthropic-version", VERSION)
}

pub(crate) fn body(model: &Model, turn: Turn, max_tokens: u32) -> Value {
    let (system, messages) = conversation(&turn.messages, turn.web_search);
    let max_uses = WEB_SEARCHES_PER_REQUEST.saturating_add(searches_this_turn(&messages));
    let mut body =
        json!({"model": model.id, "max_tokens": max_tokens, "messages": messages, "stream": true});

    if !system.is_empty() {
        body["system"] = json!(system);
    }

    let mut tools: Vec<Value> = turn.tools.iter().map(tool).collect();

    if turn.web_search {
        tools.push(json!({"type": WEB_SEARCH_TOOL, "name": "web_search", "max_uses": max_uses}));
    }

    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }

    body
}

fn searches_this_turn(messages: &[Value]) -> u32 {
    let start = messages.iter().rposition(starts_turn).unwrap_or(0);
    let searches = messages[start..]
        .iter()
        .flat_map(|message| message["content"].as_array().into_iter().flatten())
        .filter(|block| block["type"] == "server_tool_use")
        .count();

    u32::try_from(searches).unwrap_or(u32::MAX)
}

fn starts_turn(message: &Value) -> bool {
    message["role"] == "user"
        && message["content"]
            .as_array()
            .is_some_and(|blocks| blocks.iter().any(|block| block["type"] != "tool_result"))
}

fn tool(tool: &Value) -> Value {
    let function = &tool["function"];
    let mut out = json!({"name": function["name"], "input_schema": function["parameters"]});

    if function["description"].is_string() {
        out["description"] = function["description"].clone();
    }

    out
}

fn conversation(messages: &[Value], web_search: bool) -> (String, Vec<Value>) {
    let mut system = vec![];
    let mut turns = vec![];
    let replay = search::Replay::of(messages);
    let last_answer = messages
        .iter()
        .rposition(|message| message["role"] == "assistant");

    for (index, message) in messages.iter().enumerate() {
        match message["role"].as_str() {
            Some("system") => system.extend(message["content"].as_str()),
            Some("assistant") => {
                let open_calls_allowed = web_search && Some(index) == last_answer;
                let blocks = assistant_blocks(message, &replay, open_calls_allowed);

                append(&mut turns, "assistant", blocks);
            }
            Some("tool") => append(&mut turns, "user", vec![tool_result(message)]),
            _ => append(&mut turns, "user", text_blocks(message)),
        }
    }

    let first_question = turns
        .iter()
        .position(|turn| turn["role"] == "user")
        .unwrap_or(turns.len());

    (system.join("\n\n"), turns.split_off(first_question))
}

fn append(turns: &mut Vec<Value>, role: &str, blocks: Vec<Value>) {
    if blocks.is_empty() {
        return;
    }

    if !turns.last().is_some_and(|last| last["role"] == role) {
        turns.push(json!({"role": role, "content": []}));
    }

    if let Some(content) = turns
        .last_mut()
        .and_then(|last| last["content"].as_array_mut())
    {
        content.extend(blocks);
    }
}

fn text_blocks(message: &Value) -> Vec<Value> {
    message_text(message)
        .map(|text| vec![json!({"type": "text", "text": text})])
        .unwrap_or_default()
}

fn assistant_blocks(
    message: &Value,
    replay: &search::Replay,
    open_calls_allowed: bool,
) -> Vec<Value> {
    let details = message["reasoning_details"]
        .as_array()
        .into_iter()
        .flatten();
    let searches = details
        .filter_map(search::blocks)
        .flatten()
        .filter(|block| replay.keeps(block, open_calls_allowed));
    let calls = message["tool_calls"].as_array().into_iter().flatten();

    searches
        .chain(text_blocks(message))
        .chain(calls.map(tool_use))
        .collect()
}

fn tool_use(call: &Value) -> Value {
    let function = &call["function"];

    json!({"type": "tool_use", "id": call["id"], "name": function["name"], "input": arguments(&function["arguments"])})
}

fn arguments(raw: &Value) -> Value {
    raw.as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn tool_result(message: &Value) -> Value {
    json!({"type": "tool_result", "tool_use_id": message["tool_call_id"], "content": message["content"]})
}

pub(crate) async fn stream(
    connection: &Connection,
    body: &Value,
    cancel: &CancellationToken,
    mut send: impl FnMut(Value) -> Result<(), Error>,
) -> Result<(f64, u64), Error> {
    let response = post_with_retries(connection, "messages", body, cancel).await?;
    let mut reply = Reply::default();

    each_event(response, cancel, |data| {
        let event: Value = serde_json::from_str(data).map_err(|_| Error::Response)?;

        if event["type"] == "message_stop" {
            for call in reply.searches.open_calls() {
                send(chunk::reasoning(call))?;
            }

            let tokens = reply.tokens();

            send(chunk::usage(tokens, reply.searches.count))?;

            return Ok(Some((0., tokens)));
        }

        if let Some(chunk) = reply.chunk(&event)? {
            send(chunk)?;
        }

        Ok(None)
    })
    .await
}

#[derive(Default)]
struct Reply {
    tool_blocks: Vec<u64>,
    searches: search::Searches,
    input_tokens: u64,
    output_tokens: u64,
}

impl Reply {
    fn chunk(&mut self, event: &Value) -> Result<Option<Value>, Error> {
        match event["type"].as_str() {
            Some("error") => Err(provider_error(event)),
            Some("message_start") => {
                self.count(&event["message"]["usage"]);

                Ok(None)
            }
            Some("message_delta") => {
                self.count(&event["usage"]);

                Ok(finish(&event["delta"]))
            }
            Some("content_block_start") => Ok(self.block_start(event)),
            Some("content_block_delta") => Ok(self.block_delta(event)),
            _ => Ok(None),
        }
    }

    fn count(&mut self, usage: &Value) {
        let input = INPUT_TOKEN_FIELDS
            .iter()
            .filter_map(|field| usage[field].as_u64())
            .fold(0, u64::saturating_add);
        let output = usage["output_tokens"].as_u64().unwrap_or(0);

        self.input_tokens = self.input_tokens.max(input);
        self.output_tokens = self.output_tokens.max(output);
    }

    fn tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }

    fn block_start(&mut self, event: &Value) -> Option<Value> {
        let block = &event["content_block"];
        let index = event["index"].as_u64()?;

        match block["type"].as_str()? {
            "tool_use" => self.tool_start(index, block),
            "server_tool_use" => {
                self.searches.start(index, block);

                None
            }
            "web_search_tool_result" => self.searches.finish(block).map(chunk::reasoning),
            _ => None,
        }
    }

    fn tool_start(&mut self, index: u64, block: &Value) -> Option<Value> {
        self.tool_blocks.push(index);
        let call = json!({"id": block["id"], "function": {"name": block["name"], "arguments": ""}});

        Some(chunk::tool_call(self.tool_blocks.len() - 1, call))
    }

    fn block_delta(&mut self, event: &Value) -> Option<Value> {
        let delta = &event["delta"];

        match delta["type"].as_str()? {
            "text_delta" => Some(chunk::content(&delta["text"])),
            "citations_delta" => citation(&delta["citation"]),
            "input_json_delta" => {
                self.input(event["index"].as_u64()?, delta["partial_json"].as_str()?)
            }
            _ => None,
        }
    }

    fn input(&mut self, index: u64, partial: &str) -> Option<Value> {
        let Some(call) = self.tool_blocks.iter().position(|known| *known == index) else {
            self.searches.input(index, partial);

            return None;
        };

        Some(chunk::tool_call(
            call,
            json!({"function": {"arguments": partial}}),
        ))
    }
}

fn citation(citation: &Value) -> Option<Value> {
    (citation["type"] == "web_search_result_location")
        .then(|| chunk::source(&citation["url"], &citation["title"]))
}

fn finish(delta: &Value) -> Option<Value> {
    let reason = match delta["stop_reason"].as_str()? {
        "tool_use" => "tool_calls",
        "max_tokens" | "model_context_window_exceeded" | "pause_turn" => "length",
        "refusal" => "content_filter",
        _ => "stop",
    };

    Some(chunk::finish(reason))
}
