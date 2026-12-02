use crate::{
    Connection, Error, Model, Turn, chunk, each_event, message_text, post_with_retries,
    provider_error,
};

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const SEARCH_CONTEXT: &str = "low";

pub(crate) fn body(model: &Model, turn: Turn, max_tokens: u32) -> Value {
    let (instructions, input) = conversation(&turn.messages);
    let mut tools: Vec<Value> = turn.tools.iter().map(tool).collect();
    let mut body = json!({"model": model.id, "input": input, "max_output_tokens": max_tokens, "stream": true, "store": false});

    if turn.web_search {
        tools.push(json!({"type": "web_search", "search_context_size": SEARCH_CONTEXT}));
    }

    if !instructions.is_empty() {
        body["instructions"] = json!(instructions);
    }

    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }

    body
}

fn tool(tool: &Value) -> Value {
    let function = &tool["function"];
    let mut out = json!({"type": "function", "name": function["name"], "parameters": function["parameters"], "strict": false});

    if function["description"].is_string() {
        out["description"] = function["description"].clone();
    }

    out
}

fn conversation(messages: &[Value]) -> (String, Vec<Value>) {
    let mut instructions = vec![];
    let mut input = vec![];

    for message in messages {
        match message["role"].as_str() {
            Some("system") => instructions.extend(message["content"].as_str()),
            Some("assistant") => input.extend(assistant_items(message)),
            Some("tool") => input.push(function_output(message)),
            _ => input.extend(text_item("user", message)),
        }
    }

    (instructions.join("\n\n"), input)
}

fn text_item(role: &str, message: &Value) -> Option<Value> {
    message_text(message).map(|text| json!({"role": role, "content": text}))
}

fn assistant_items(message: &Value) -> Vec<Value> {
    let calls = message["tool_calls"].as_array().into_iter().flatten();

    text_item("assistant", message)
        .into_iter()
        .chain(calls.map(function_call))
        .collect()
}

fn function_call(call: &Value) -> Value {
    let function = &call["function"];
    let arguments = function["arguments"].as_str().unwrap_or("{}");

    json!({"type": "function_call", "call_id": call["id"], "name": function["name"], "arguments": arguments})
}

fn function_output(message: &Value) -> Value {
    json!({"type": "function_call_output", "call_id": message["tool_call_id"], "output": message["content"]})
}

pub(crate) async fn stream(
    connection: &Connection,
    body: &Value,
    cancel: &CancellationToken,
    mut send: impl FnMut(Value) -> Result<(), Error>,
) -> Result<(f64, u64), Error> {
    let response = post_with_retries(connection, "responses", body, cancel).await?;
    let mut reply = Reply::default();

    each_event(response, cancel, |data| {
        let event: Value = serde_json::from_str(data).map_err(|_| Error::Response)?;

        if let Some(response) = finished(&event) {
            let tokens = response["usage"]["total_tokens"]
                .as_u64()
                .ok_or(Error::Response)?;

            send(chunk::finish(reply.finish_reason(response)))?;
            send(chunk::usage(tokens, reply.searches))?;

            return Ok(Some((0., tokens)));
        }

        if let Some(part) = reply.chunk(&event)? {
            send(part)?;
        }

        Ok(None)
    })
    .await
}

fn finished(event: &Value) -> Option<&Value> {
    matches!(
        event["type"].as_str(),
        Some("response.completed" | "response.incomplete")
    )
    .then(|| &event["response"])
}

#[derive(Default)]
struct Reply {
    calls: Vec<u64>,
    searches: u64,
}

impl Reply {
    fn chunk(&mut self, event: &Value) -> Result<Option<Value>, Error> {
        match event["type"].as_str() {
            Some("error") => Err(provider_error(&json!({ "error": event }))),
            Some("response.failed") => Err(provider_error(&event["response"])),
            Some("response.output_text.delta" | "response.refusal.delta") => {
                Ok(Some(chunk::content(&event["delta"])))
            }
            Some("response.output_text.annotation.added") => Ok(citation(&event["annotation"])),
            Some("response.output_item.added") => Ok(self.item_added(event)),
            Some("response.output_item.done") => {
                self.item_done(&event["item"]);

                Ok(None)
            }
            Some("response.function_call_arguments.delta") => Ok(self.arguments(event)),
            _ => Ok(None),
        }
    }

    fn item_added(&mut self, event: &Value) -> Option<Value> {
        let item = &event["item"];

        if item["type"] != "function_call" {
            return None;
        }

        self.calls.push(event["output_index"].as_u64()?);
        let call =
            json!({"id": item["call_id"], "function": {"name": item["name"], "arguments": ""}});

        Some(chunk::tool_call(self.calls.len() - 1, call))
    }

    fn item_done(&mut self, item: &Value) {
        if item["type"] == "web_search_call" {
            self.searches += 1;
        }
    }

    fn arguments(&self, event: &Value) -> Option<Value> {
        let output = event["output_index"].as_u64()?;
        let call = self.calls.iter().position(|known| *known == output)?;

        Some(chunk::tool_call(
            call,
            json!({"function": {"arguments": event["delta"]}}),
        ))
    }

    fn finish_reason(&self, response: &Value) -> &'static str {
        if !self.calls.is_empty() {
            return "tool_calls";
        }

        match response["incomplete_details"]["reason"].as_str() {
            Some("max_output_tokens") => "length",
            Some("content_filter") => "content_filter",
            _ => "stop",
        }
    }
}

fn citation(annotation: &Value) -> Option<Value> {
    (annotation["type"] == "url_citation")
        .then(|| chunk::source(&annotation["url"], &annotation["title"]))
}
