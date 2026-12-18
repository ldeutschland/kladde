use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

mod anthropic;
mod chunk;
mod openai;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Request rejected by privacy or budget policy")]
    Policy,
    #[error("Request exceeds the limit of {MAX_FUNCTION_TOOLS} function tools")]
    TooManyTools,
    #[error("AI provider unavailable")]
    Network,
    #[error("Invalid or incomplete provider response")]
    Response,
    #[error("Cancelled")]
    Cancelled,
    #[error("Provider error: {0}")]
    Provider(String),
    #[error("Enter API key")]
    MissingKey,
    #[error("Invalid server address")]
    Address,
}

const MAX_OUTPUT_TOKENS: f64 = 16_384.;
const MAX_FUNCTION_TOOLS: usize = 22;
const MAX_REASONING_BYTES: usize = 200_000;
const PROVIDER_MESSAGE_LENGTH: usize = 300;
const RETRY_DELAY_MS: u64 = 400;
const MAX_RETRIES: u64 = 2;
const OVERLOADED: u16 = 529;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const READ_TIMEOUT: Duration = Duration::from_secs(120);

fn provider_message(value: &Value) -> Option<String> {
    let error = value.get("error")?;
    let raw = error["message"].as_str().or_else(|| error.as_str())?;
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(PROVIDER_MESSAGE_LENGTH)
        .collect();
    let clean = clean.trim();

    (!clean.is_empty()).then(|| clean.to_string())
}

fn provider_error(value: &Value) -> Error {
    provider_message(value).map_or(Error::Response, Error::Provider)
}

fn message_text(message: &Value) -> Option<&str> {
    message["content"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
}

fn retryable(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::BAD_GATEWAY
        || status == StatusCode::SERVICE_UNAVAILABLE
        || status == StatusCode::GATEWAY_TIMEOUT
        || status.as_u16() == OVERLOADED
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub prompt: f64,
    pub completion: f64,
    pub request: f64,
}

impl Model {
    pub fn unpriced(id: &str) -> Self {
        Self {
            id: id.into(),
            prompt: 0.,
            completion: 0.,
            request: 0.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Openrouter,
    Local,
    Anthropic,
    Openai,
    Compatible,
}

impl Provider {
    pub fn searches_web(self) -> bool {
        matches!(
            self,
            Provider::Openrouter | Provider::Anthropic | Provider::Openai
        )
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub enabled: bool,
    pub zdr: bool,
    #[serde(default)]
    pub web_search: bool,
    #[serde(default)]
    pub provider: Provider,
    pub model: String,
    pub budget: f64,
    pub steps: u32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            zdr: true,
            web_search: false,
            provider: Provider::Openrouter,
            model: String::new(),
            budget: 0.5,
            steps: 25,
        }
    }
}

impl Policy {
    pub fn validate(&self) -> Result<(), Error> {
        if self.model.len() > MAX_MODEL_ID_LENGTH
            || self.model.ends_with(":online")
            || !self.budget.is_finite()
            || self.budget <= 0.0
            || self.budget > 50.0
            || self.steps == 0
            || self.steps > 100
            || (self.web_search && !self.provider.searches_web())
        {
            return Err(Error::Policy);
        }

        Ok(())
    }

    pub fn uses_api(&self) -> bool {
        self.enabled && self.provider != Provider::Local
    }
}

const OPENROUTER_API: &str = "https://openrouter.ai/api/v1";
const ANTHROPIC_API: &str = "https://api.anthropic.com/v1";
const OPENAI_API: &str = "https://api.openai.com/v1";
const MAX_ADDRESS_LENGTH: usize = 512;
const LOOPBACK_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

pub struct Connection {
    provider: Provider,
    base: String,
    key: Option<Zeroizing<String>>,
}

pub fn hosted(provider: Provider, key: Option<Zeroizing<String>>) -> Result<Connection, Error> {
    let base = match provider {
        Provider::Openrouter => OPENROUTER_API,
        Provider::Anthropic => ANTHROPIC_API,
        Provider::Openai => OPENAI_API,
        Provider::Local | Provider::Compatible => return Err(Error::Policy),
    };

    Ok(Connection {
        provider,
        base: base.into(),
        key,
    })
}

pub fn compatible(address: &str, key: Option<Zeroizing<String>>) -> Result<Connection, Error> {
    Ok(Connection {
        provider: Provider::Compatible,
        base: server_address(address)?,
        key,
    })
}

pub fn server_address(raw: &str) -> Result<String, Error> {
    let raw = raw.trim();

    if raw.len() > MAX_ADDRESS_LENGTH {
        return Err(Error::Address);
    }

    let url = Url::parse(raw).map_err(|_| Error::Address)?;
    let host = url.host_str().unwrap_or_default();
    let encrypted = url.scheme() == "https" && !host.is_empty();
    let loopback = url.scheme() == "http" && LOOPBACK_HOSTS.contains(&host);

    if !(encrypted || loopback)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Address);
    }

    Ok(url.as_str().trim_end_matches('/').into())
}

impl Connection {
    pub fn address(&self) -> &str {
        &self.base
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }

    fn client(&self) -> Result<Client, Error> {
        Client::builder()
            .https_only(self.base.starts_with("https://"))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(|_| Error::Network)
    }

    fn require_key(&self) -> Result<(), Error> {
        if self.key.is_none() && self.provider != Provider::Compatible {
            return Err(Error::MissingKey);
        }

        Ok(())
    }

    fn authorized(&self, request: RequestBuilder) -> RequestBuilder {
        match (&self.key, self.provider) {
            (None, _) => request,
            (Some(key), Provider::Anthropic) => anthropic::authorized(request, key),
            (Some(key), _) => request.bearer_auth(key.as_str()),
        }
    }
}

async fn limited(response: Response) -> Result<Vec<u8>, Error> {
    let mut out = vec![];
    let mut stream = response.bytes_stream();

    while let Some(part) = stream.next().await {
        let bytes = part.map_err(|_| Error::Network)?;

        if bytes.len() + out.len() > 8_000_000 {
            return Err(Error::Response);
        }

        out.extend(bytes)
    }

    Ok(out)
}

async fn fetch_json(request: RequestBuilder) -> Result<Value, Error> {
    let response = request.send().await.map_err(|_| Error::Network)?;

    if !response.status().is_success() {
        return Err(refusal(response).await);
    }

    serde_json::from_slice(&limited(response).await?).map_err(|_| Error::Response)
}

const MAX_MODEL_ID_LENGTH: usize = 200;
const NON_CHAT_MODELS: [&str; 14] = [
    "embed",
    "whisper",
    "tts",
    "dall-e",
    "moderation",
    "transcribe",
    "realtime",
    "audio",
    "image",
    "search",
    "sora",
    "davinci",
    "babbage",
    "computer-use",
];

fn valid_model_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_MODEL_ID_LENGTH && !id.chars().any(char::is_control)
}

fn chat_model(id: &str) -> bool {
    !NON_CHAT_MODELS.iter().any(|part| id.contains(part))
}

pub async fn models(connection: &Connection) -> Result<Vec<Model>, Error> {
    let client = connection.client()?;

    match connection.provider {
        Provider::Openrouter => openrouter_models(connection, &client).await,
        Provider::Anthropic => listed_models(connection, &client, "models?limit=1000").await,
        _ => listed_models(connection, &client, "models").await,
    }
}

async fn listed_models(
    connection: &Connection,
    client: &Client,
    path: &str,
) -> Result<Vec<Model>, Error> {
    connection.require_key()?;
    let json = fetch_json(connection.authorized(client.get(connection.url(path)))).await?;
    let mut ids: Vec<&str> = json["data"]
        .as_array()
        .ok_or(Error::Response)?
        .iter()
        .filter_map(|model| model["id"].as_str())
        .filter(|id| valid_model_id(id))
        .filter(|id| connection.provider != Provider::Openai || chat_model(id))
        .collect();

    ids.sort_unstable();
    ids.dedup();

    Ok(ids.into_iter().map(Model::unpriced).collect())
}

async fn openrouter_models(connection: &Connection, client: &Client) -> Result<Vec<Model>, Error> {
    let json = fetch_json(client.get(connection.url("models?supported_parameters=tools"))).await?;
    let mut out = vec![];

    for m in json["data"].as_array().ok_or(Error::Response)? {
        if !m["supported_parameters"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "tools"))
        {
            continue;
        }

        let price = |k: &str| {
            m["pricing"][k]
                .as_str()?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.)
        };

        let (Some(id), Some(prompt), Some(completion)) =
            (m["id"].as_str(), price("prompt"), price("completion"))
        else {
            continue;
        };

        if !valid_model_id(id) {
            continue;
        }

        out.push(Model {
            id: id.into(),
            prompt,
            completion,
            request: price("request").unwrap_or(0.),
        });
    }

    Ok(out)
}

#[derive(Serialize, Deserialize)]
pub struct Turn {
    pub messages: Vec<Value>,
    pub tools: Vec<Value>,
    #[serde(default)]
    pub web_search: bool,
}

const MAX_MESSAGES: usize = 320;
const MAX_REQUEST_BYTES: usize = 512_000;
const TOKENS_PER_ITEM: f64 = 64.;
const PROMPT_OVERHEAD_TOKENS: f64 = 512.;
const ALLOWED_MESSAGE_FIELDS: [&str; 5] = [
    "role",
    "content",
    "tool_calls",
    "tool_call_id",
    "reasoning_details",
];

fn check_turn(policy: &Policy, model: &Model, turn: &Turn, remaining: f64) -> Result<(), Error> {
    policy.validate()?;

    if turn.tools.len() > MAX_FUNCTION_TOOLS {
        return Err(Error::TooManyTools);
    }

    if !policy.uses_api()
        || model.id != policy.model
        || !remaining.is_finite()
        || remaining <= 0.
        || remaining > policy.budget
        || turn.messages.is_empty()
        || turn.messages.len() > MAX_MESSAGES
        || turn.tools.iter().any(|tool| tool["type"] != "function")
        || (turn.web_search && !policy.web_search)
    {
        return Err(Error::Policy);
    }

    turn.messages.iter().try_for_each(check_message)
}

fn check_message(message: &Value) -> Result<(), Error> {
    let fields = message.as_object().ok_or(Error::Policy)?;

    if fields
        .keys()
        .any(|key| !ALLOWED_MESSAGE_FIELDS.contains(&key.as_str()))
    {
        return Err(Error::Policy);
    }

    if let Some(details) = fields.get("reasoning_details") {
        let valid = message["role"] == "assistant"
            && details
                .as_array()
                .is_some_and(|entries| entries.iter().all(Value::is_object))
            && details.to_string().len() <= MAX_REASONING_BYTES;
        if !valid {
            return Err(Error::Policy);
        }
    }

    match message["role"].as_str() {
        Some("assistant") if message["content"].is_null() && message["tool_calls"].is_array() => {
            Ok(())
        }
        Some("system" | "user" | "assistant" | "tool") if message["content"].is_string() => Ok(()),
        _ => Err(Error::Policy),
    }
}

fn web_search_tool() -> Value {
    json!({
        "type": "openrouter:web_search",
        "parameters": {
            "engine": "exa", "mode": "fast", "max_uses": 1,
            "max_results": 3, "max_total_results": 3, "max_characters": 900
        }
    })
}

fn search_costs(web_search: bool) -> (f64, f64, f64) {
    if web_search {
        (2., 0.007, 16_384.)
    } else {
        (1., 0., 0.)
    }
}

fn max_output_tokens(model: &Model, turn: &Turn, limits: (f64, u64)) -> Result<u32, Error> {
    let (remaining, tokens_left) = limits;
    let bytes = serde_json::to_vec(&(&turn.messages, &turn.tools))
        .map_err(|_| Error::Policy)?
        .len();
    if bytes > MAX_REQUEST_BYTES {
        return Err(Error::Policy);
    }

    let items = (turn.messages.len() + turn.tools.len()) as f64;
    let prompt_bound = bytes as f64 + TOKENS_PER_ITEM * items + PROMPT_OVERHEAD_TOKENS;
    let (passes, search_fee, search_context) = search_costs(turn.web_search);
    let input_bound = passes * prompt_bound + search_context;
    let available = remaining - passes * model.request - search_fee - input_bound * model.prompt;

    if available <= 0. || input_bound >= tokens_left as f64 {
        return Err(Error::Policy);
    }

    let output_price = passes * model.completion + (passes - 1.) * model.prompt;
    let affordable = if output_price == 0. {
        MAX_OUTPUT_TOKENS as u32
    } else {
        (available / output_price).floor().min(MAX_OUTPUT_TOKENS) as u32
    };

    let max_tokens =
        affordable.min(((tokens_left as f64 - input_bound) / (2. * passes - 1.)) as u32);
    if max_tokens < 1 {
        return Err(Error::Policy);
    }

    Ok(max_tokens)
}

fn provider_settings(policy: &Policy, model: &Model) -> Value {
    let mut provider = json!({"require_parameters":true,"max_price":{"prompt":model.prompt*1e6,"completion":model.completion*1e6,"request":model.request}});

    if policy.zdr {
        provider["zdr"] = json!(true);

        provider["data_collection"] = json!("deny")
    }

    provider
}

fn chat_body(model: &Model, turn: Turn, max_tokens: u32) -> Value {
    let mut body = json!({"model":model.id,"messages":turn.messages,"stream":true,"stream_options":{"include_usage":true},"max_tokens":max_tokens});

    if !turn.tools.is_empty() {
        body["tools"] = json!(turn.tools);
    }

    body
}

fn openrouter_body(policy: &Policy, model: &Model, mut turn: Turn, max_tokens: u32) -> Value {
    if turn.web_search {
        turn.tools.push(web_search_tool());
    }

    let mut body = chat_body(model, turn, max_tokens);

    body["provider"] = provider_settings(policy, model);
    body["plugins"] = json!([{"id":"web","enabled":false}]);

    body
}

fn compatible_body(model: &Model, mut turn: Turn, max_tokens: u32) -> Value {
    for message in &mut turn.messages {
        if let Some(fields) = message.as_object_mut() {
            fields.remove("reasoning_details");
        }
    }

    chat_body(model, turn, max_tokens)
}

fn request_body(
    policy: &Policy,
    model: &Model,
    mut turn: Turn,
    limits: (f64, u64),
) -> Result<Value, Error> {
    check_turn(policy, model, &turn, limits.0)?;

    if policy.provider == Provider::Anthropic {
        anthropic::search::keep_recent(&mut turn.messages);
    }

    let max_tokens = max_output_tokens(model, &turn, limits)?;

    Ok(match policy.provider {
        Provider::Openrouter => openrouter_body(policy, model, turn, max_tokens),
        Provider::Anthropic => anthropic::body(model, turn, max_tokens),
        Provider::Openai => openai::body(model, turn, max_tokens),
        _ => compatible_body(model, turn, max_tokens),
    })
}

const MAX_RESPONSE_BYTES: usize = 4_000_000;
const STREAM_DONE: &str = "[DONE]";

async fn post_with_retries(
    connection: &Connection,
    path: &str,
    body: &Value,
    cancel: &CancellationToken,
) -> Result<Response, Error> {
    let client = connection.client()?;
    let url = connection.url(path);
    let mut tries = 0;

    loop {
        let request = connection.authorized(client.post(&url)).json(body);
        let result = tokio::select! {_=cancel.cancelled()=>return Err(Error::Cancelled),r=request.send()=>r.map_err(|_|Error::Network)?};
        let status = result.status();

        if retryable(status) && tries < MAX_RETRIES {
            tries += 1;
            tokio::select! {_=cancel.cancelled()=>return Err(Error::Cancelled),_=tokio::time::sleep(Duration::from_millis(RETRY_DELAY_MS*tries))=>{}}
            continue;
        }

        if status.is_success() {
            return Ok(result);
        }

        return Err(refusal(result).await);
    }
}

async fn refusal(response: Response) -> Error {
    let status = response.status();
    let body = limited(response).await.unwrap_or_default();
    let message = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| provider_message(&value));

    match message {
        Some(message) => Error::Provider(format!("{} ({})", message, status.as_u16())),
        None => Error::Network,
    }
}

fn usage_of(provider: Provider, value: &Value) -> Result<Option<(f64, u64)>, Error> {
    if value.get("error").is_some() {
        return Err(provider_error(value));
    }

    if provider != Provider::Openrouter {
        return Ok(value["usage"]["total_tokens"]
            .as_u64()
            .map(|tokens| (0., tokens)));
    }

    let Some(cost) = value["usage"]["cost"].as_f64() else {
        return Ok(None);
    };

    if !cost.is_finite() || cost < 0. {
        return Err(Error::Response);
    }

    let tokens = value["usage"]["total_tokens"]
        .as_u64()
        .ok_or(Error::Response)?;

    Ok(Some((cost, tokens)))
}

fn usage_bound(body: &Value) -> (f64, u64) {
    (0., body.to_string().len() as u64 + MAX_OUTPUT_TOKENS as u64)
}

pub async fn stream(
    connection: &Connection,
    policy: &Policy,
    model: &Model,
    turn: Turn,
    limits: (f64, u64),
    cancel: CancellationToken,
    send: impl FnMut(Value) -> Result<(), Error>,
) -> Result<(f64, u64), Error> {
    if connection.provider != policy.provider {
        return Err(Error::Policy);
    }

    let body = request_body(policy, model, turn, limits)?;

    connection.require_key()?;

    match connection.provider {
        Provider::Anthropic => anthropic::stream(connection, &body, &cancel, send).await,
        Provider::Openai => openai::stream(connection, &body, &cancel, send).await,
        _ => chat_stream(connection, &body, &cancel, send).await,
    }
}

async fn chat_stream(
    connection: &Connection,
    body: &Value,
    cancel: &CancellationToken,
    mut send: impl FnMut(Value) -> Result<(), Error>,
) -> Result<(f64, u64), Error> {
    let bound = (connection.provider != Provider::Openrouter).then(|| usage_bound(body));
    let response = post_with_retries(connection, "chat/completions", body, cancel).await?;
    let mut usage = None;

    each_event(response, cancel, |data| {
        if data == STREAM_DONE {
            return usage.or(bound).map(Some).ok_or(Error::Response);
        }

        let value: Value = serde_json::from_str(data).map_err(|_| Error::Response)?;

        if let Some(reported) = usage_of(connection.provider, &value)? {
            usage = Some(reported)
        }

        send(value)?;

        Ok(None)
    })
    .await
}

async fn each_event(
    response: Response,
    cancel: &CancellationToken,
    mut handle: impl FnMut(&str) -> Result<Option<(f64, u64)>, Error>,
) -> Result<(f64, u64), Error> {
    let mut events = response
        .bytes_stream()
        .scan(0usize, |received, chunk| {
            let item = chunk.map_err(|_| Error::Network).and_then(|part| {
                *received += part.len();

                if *received > MAX_RESPONSE_BYTES {
                    Err(Error::Response)
                } else {
                    Ok(part)
                }
            });

            std::future::ready(Some(item))
        })
        .eventsource();

    loop {
        let event =
            tokio::select! {_=cancel.cancelled()=>return Err(Error::Cancelled),v=events.next()=>v};
        let event = event.ok_or(Error::Response)?.map_err(|_| Error::Response)?;

        if let Some(usage) = handle(&event.data)? {
            return Ok(usage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy {
            enabled: true,
            model: "m".into(),
            ..Policy::default()
        }
    }

    fn model() -> Model {
        Model {
            id: "m".into(),
            prompt: 0.,
            completion: 0.,
            request: 0.,
        }
    }

    fn turn(messages: Vec<Value>) -> Turn {
        Turn {
            messages,
            tools: vec![],
            web_search: false,
        }
    }

    #[test]
    fn provider_messages_are_cleaned_and_limited() {
        let value = json!({"error": {"message": "No endpoints\nfound ".repeat(100)}});
        let message = provider_message(&value).unwrap();

        assert!(message.len() <= PROVIDER_MESSAGE_LENGTH);
        assert!(!message.contains('\n'));
        assert_eq!(provider_message(&json!({"error": {"code": 1}})), None);
    }

    #[test]
    fn free_models_get_room_for_reasoning() {
        let body = request_body(
            &policy(),
            &model(),
            turn(vec![json!({"role": "user", "content": "hi"})]),
            (0.5, 2_000_000),
        )
        .unwrap();

        assert_eq!(body["max_tokens"], MAX_OUTPUT_TOKENS as u32);
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn reasoning_details_only_on_assistant_messages() {
        let call =
            json!([{"id": "a", "type": "function", "function": {"name": "x", "arguments": "{}"}}]);
        let assistant = json!({"role": "assistant", "content": null, "tool_calls": call, "reasoning_details": [{"type": "reasoning.text", "text": "t"}]});

        assert!(request_body(&policy(), &model(), turn(vec![assistant]), (0.5, 2_000_000)).is_ok());
        let user = json!({"role": "user", "content": "x", "reasoning_details": []});

        assert!(request_body(&policy(), &model(), turn(vec![user]), (0.5, 2_000_000)).is_err());
        let malformed = json!({"role": "assistant", "content": "x", "reasoning_details": ["text"]});

        assert!(
            request_body(&policy(), &model(), turn(vec![malformed]), (0.5, 2_000_000)).is_err()
        );
    }
}
