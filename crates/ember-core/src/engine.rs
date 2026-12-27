//! Clients for local engines that speak the OpenAI chat API.

use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::character::ModelSettings;
use crate::error::{Error, Result};
use crate::prompt::ChatMessage;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EngineKind {
    LmStudio,
    Ollama,
    LlamaCpp,
    KoboldCpp,
    Mlx,
    Custom,
    /// Anthropic's Claude API (cloud).
    Anthropic,
    /// Claude in Amazon Bedrock, with a Bedrock API key (cloud).
    Bedrock,
    /// Any hosted OpenAI-compatible API: OpenAI, OpenRouter, Together, Groq… (cloud).
    OpenAiCloud,
}

impl EngineKind {
    /// Cloud engines send the conversation off this computer.
    pub fn is_cloud(self) -> bool {
        matches!(self, Self::Anthropic | Self::Bedrock | Self::OpenAiCloud)
    }

    fn speaks_messages_api(self) -> bool {
        matches!(self, Self::Anthropic | Self::Bedrock)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EngineConfig {
    pub id: String,
    pub name: String,
    pub kind: EngineKind,
    /// Base URL including `/v1`, e.g. `http://127.0.0.1:1234/v1`.
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub default_model: String,
    /// AWS region, for Bedrock.
    #[serde(default)]
    pub region: String,
}

pub const ANTHROPIC_VERSION: &str = "2026-10-21";
pub const ANTHROPIC_DEFAULT_MODEL: &str = "claude-opus-5-5";
pub const ANTHROPIC_MODELS: &[&str] = &[
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
    "claude-fable-5-2",
];

impl EngineConfig {
    fn messages_url(&self) -> String {
        match self.kind {
            EngineKind::Bedrock => {
                let region = if self.region.trim().is_empty() {
                    "us-east-1"
                } else {
                    self.region.trim()
                };
                if self.base_url.trim().is_empty() {
                    format!("https://bedrock-mantle.{region}.api.aws/anthropic/v1/messages")
                } else {
                    url(self, "messages")
                }
            }
            _ => url(self, "messages"),
        }
    }

    fn model_or_default(&self, s: &ModelSettings) -> String {
        let m = if !s.model.is_empty() {
            s.model.clone()
        } else {
            self.default_model.clone()
        };
        match (self.kind, m.is_empty()) {
            (EngineKind::Anthropic, true) => ANTHROPIC_DEFAULT_MODEL.into(),
            (EngineKind::Bedrock, true) => format!("anthropic.{ANTHROPIC_DEFAULT_MODEL}"),
            _ => m,
        }
    }
}

/// The engines Ember knows out of the box, at their usual ports.
pub fn presets() -> Vec<EngineConfig> {
    let p = |id: &str, name: &str, kind, url: &str| EngineConfig {
        id: id.into(),
        name: name.into(),
        kind,
        base_url: url.into(),
        api_key: String::new(),
        default_model: String::new(),
        region: String::new(),
    };
    vec![
        p(
            "lmstudio",
            "LM Studio",
            EngineKind::LmStudio,
            "http://127.0.0.1:1234/v1",
        ),
        p(
            "ollama",
            "Ollama",
            EngineKind::Ollama,
            "http://127.0.0.1:11434/v1",
        ),
        p(
            "llamacpp",
            "llama.cpp server",
            EngineKind::LlamaCpp,
            "http://127.0.0.1:8080/v1",
        ),
        p(
            "koboldcpp",
            "KoboldCpp",
            EngineKind::KoboldCpp,
            "http://127.0.0.1:5001/v1",
        ),
        p(
            "mlx",
            "MLX (mlx_lm.server)",
            EngineKind::Mlx,
            "http://127.0.0.1:8081/v1",
        ),
    ]
}

/// Cloud engines the user can add; they start without a key.
pub fn cloud_presets() -> Vec<EngineConfig> {
    let p = |id: &str, name: &str, kind, url: &str, model: &str, region: &str| EngineConfig {
        id: id.into(),
        name: name.into(),
        kind,
        base_url: url.into(),
        api_key: String::new(),
        default_model: model.into(),
        region: region.into(),
    };
    vec![
        p(
            "anthropic",
            "Claude API (Anthropic)",
            EngineKind::Anthropic,
            "https://api.anthropic.com/v1",
            ANTHROPIC_DEFAULT_MODEL,
            "",
        ),
        p(
            "bedrock",
            "Amazon Bedrock (Claude)",
            EngineKind::Bedrock,
            "",
            "anthropic.claude-opus-5-5",
            "us-east-1",
        ),
        p(
            "openrouter",
            "OpenRouter",
            EngineKind::OpenAiCloud,
            "https://openrouter.ai/api/v1",
            "",
            "",
        ),
        p(
            "openai",
            "OpenAI",
            EngineKind::OpenAiCloud,
            "https://api.openai.com/v1",
            "",
            "",
        ),
    ]
}

fn client(timeout: Option<Duration>) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder().connect_timeout(Duration::from_secs(5));
    if let Some(t) = timeout {
        b = b.timeout(t);
    }
    Ok(b.build()?)
}

fn client_for(cfg: &EngineConfig, timeout: Option<Duration>) -> Result<reqwest::Client> {
    if cfg.kind.is_cloud() {
        return client(timeout);
    }
    // Local engines: never route them through a system proxy.
    let mut b = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .no_proxy();
    if let Some(t) = timeout {
        b = b.timeout(t);
    }
    Ok(b.build()?)
}

fn url(cfg: &EngineConfig, path: &str) -> String {
    format!(
        "{}/{}",
        cfg.base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn auth(req: reqwest::RequestBuilder, cfg: &EngineConfig) -> reqwest::RequestBuilder {
    if cfg.api_key.is_empty() {
        req
    } else {
        req.bearer_auth(&cfg.api_key)
    }
}

fn messages_api_request(
    cfg: &EngineConfig,
    req: reqwest::RequestBuilder,
) -> reqwest::RequestBuilder {
    let req = req.header("anthropic-version", ANTHROPIC_VERSION);
    match cfg.kind {
        // Bedrock API keys are sent as a bearer token.
        EngineKind::Bedrock => req.bearer_auth(&cfg.api_key),
        _ => req
            .header("x-api-key", &cfg.api_key)
            .header("anthropic-beta", "server-side-fallback-2026-07-01"),
    }
}

/// Lists model ids the engine reports. Doubles as a connection test.
pub async fn list_models(cfg: &EngineConfig) -> Result<Vec<String>> {
    if cfg.kind.is_cloud() && cfg.api_key.trim().is_empty() {
        return Err(Error::Engine(format!("{} needs an API key.", cfg.name)));
    }
    match cfg.kind {
        EngineKind::Bedrock => {
            // Bedrock has no model listing on this endpoint; a one-token call checks the key.
            let s = ModelSettings {
                max_tokens: 16,
                ..Default::default()
            };
            chat_once(cfg, &[ChatMessage::new("user", "Hi")], &s).await?;
            return Ok(ANTHROPIC_MODELS
                .iter()
                .map(|m| format!("anthropic.{m}"))
                .collect());
        }
        EngineKind::Anthropic => {
            let resp = messages_api_request(
                cfg,
                client_for(cfg, Some(Duration::from_secs(10)))?.get(url(cfg, "models")),
            )
            .send()
            .await?;
            if !resp.status().is_success() {
                return Err(Error::Engine(format!(
                    "{} answered {}",
                    cfg.name,
                    resp.status()
                )));
            }
            let v: Value = resp.json().await?;
            let ids: Vec<String> = v
                .get("data")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            return Ok(ids);
        }
        _ => {}
    }
    let resp = auth(
        client_for(cfg, Some(Duration::from_secs(8)))?.get(url(cfg, "models")),
        cfg,
    )
    .send()
    .await?;
    if !resp.status().is_success() {
        return Err(Error::Engine(format!(
            "{} answered {}",
            cfg.name,
            resp.status()
        )));
    }
    let v: Value = resp.json().await?;
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    Ok(ids)
}

/// The context size a local engine really gave the loaded model, when it says. LM Studio and
/// Ollama often load a model with 4,096 tokens whatever it supports, and quietly cut longer
/// prompts, so a larger setting in Ember would lose the start of the conversation unseen.
/// `None` when the engine doesn't tell or has nothing loaded yet.
pub async fn loaded_context(cfg: &EngineConfig, settings: &ModelSettings) -> Option<u32> {
    let path = match cfg.kind {
        EngineKind::LmStudio => "api/v1/models",
        EngineKind::Ollama => "api/ps",
        EngineKind::LlamaCpp => "props",
        EngineKind::KoboldCpp => "api/extra/true_max_context_length",
        _ => return None,
    };
    // With no model chosen, the size that counts is that of the model `with_model` will pick.
    let wait = Duration::from_millis(1500);
    let cfg = &tokio::time::timeout(wait, with_model(cfg, settings))
        .await
        .ok()?
        .ok()?;
    let base = cfg.base_url.trim_end_matches('/');
    let root = base.strip_suffix("/v1").unwrap_or(base);
    let http = client_for(cfg, Some(wait)).ok()?;
    let resp = auth(http.get(format!("{root}/{path}")), cfg).send().await;
    let v: Value = resp.ok()?.error_for_status().ok()?.json().await.ok()?;
    read_context(cfg.kind, &v, &cfg.model_or_default(settings))
}

fn read_context(kind: EngineKind, v: &Value, model: &str) -> Option<u32> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    // (names, context) of every loaded model.
    let loaded: Vec<(Vec<String>, Option<u64>)> = match kind {
        EngineKind::LlamaCpp => {
            let n = v
                .pointer("/default_generation_settings/n_ctx")
                .or_else(|| v.get("n_ctx"));
            vec![(vec![model.into()], n.and_then(Value::as_u64))]
        }
        EngineKind::KoboldCpp => vec![(vec![model.into()], v.get("value").and_then(Value::as_u64))],
        EngineKind::Ollama => v
            .get("models")?
            .as_array()?
            .iter()
            .map(|m| {
                let name = text(m, "name");
                let short = name.strip_suffix(":latest").unwrap_or(&name).to_string();
                (
                    vec![name, short, text(m, "model")],
                    m.get("context_length").and_then(Value::as_u64),
                )
            })
            .collect(),
        EngineKind::LmStudio => v
            .get("models")?
            .as_array()?
            .iter()
            .filter(|m| text(m, "type") != "embedding")
            .flat_map(|m| {
                let key = text(m, "key");
                m.get("loaded_instances")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(move |i| {
                        (
                            vec![key.clone(), text(i, "id")],
                            i.pointer("/config/context_length").and_then(Value::as_u64),
                        )
                    })
            })
            .collect(),
        _ => return None,
    };
    let size = |n: &Option<u64>| n.filter(|n| *n >= 256).and_then(|n| u32::try_from(n).ok());
    if model.is_empty() {
        // No model named: the engine answers with whichever is loaded, so only a single one is sure.
        return match loaded.as_slice() {
            [(_, n)] => size(n),
            _ => None,
        };
    }
    // The same model loaded twice may answer from either copy; the smaller one is safe.
    loaded
        .iter()
        .filter(|(names, _)| names.iter().any(|n| n == model))
        .filter_map(|(_, n)| size(n))
        .min()
}

fn body(cfg: &EngineConfig, msgs: &[ChatMessage], s: &ModelSettings, stream: bool) -> Value {
    if cfg.kind.speaks_messages_api() {
        return messages_body(cfg, msgs, s, stream);
    }
    let model = cfg.model_or_default(s);
    let msgs = to_openai_messages(msgs);
    if cfg.kind == EngineKind::OpenAiCloud {
        // Hosted APIs reject the local-engine sampler extensions.
        return json!({
            "model": model,
            "messages": msgs,
            "stream": stream,
            "temperature": s.temperature,
            "top_p": s.top_p,
            "max_tokens": s.max_tokens,
            // Hosted OpenAI-style APIs accept at most 4 stop strings.
            "stop": s.stop.iter().take(4).collect::<Vec<_>>(),
        });
    }
    let mut body = json!({
        "model": model,
        "messages": msgs,
        "stream": stream,
        "temperature": s.temperature,
        "top_p": s.top_p,
        "min_p": s.min_p,
        // llama.cpp, LM Studio and KoboldCpp read `repeat_penalty`; MLX reads `repetition_penalty`.
        "repeat_penalty": s.repeat_penalty,
        "repetition_penalty": s.repeat_penalty,
        "max_tokens": s.max_tokens,
        "stop": s.stop,
    });
    if matches!(cfg.kind, EngineKind::Ollama | EngineKind::LlamaCpp) {
        // Thinking counts against max_tokens, so a reasoning model (Qwen 3.5) can use up a
        // chat-sized limit before it says a word. Both engines accept "none" for every model.
        body["reasoning_effort"] = json!("none");
    }
    body
}

/// Normalizes a prompt into the shape every chat template accepts: at most one system
/// message, first; then strictly alternating user/assistant turns that start and end with
/// the user. Strict local templates (Mistral, Gemma, Qwen 3.5+) raise an error on a system
/// message mid-chat, on an assistant turn first, or on two user turns in a row.
pub fn normalize_turns(msgs: &[ChatMessage]) -> (String, Vec<(String, String)>) {
    let mut system = String::new();
    let mut turns: Vec<(String, String)> = Vec::new();
    for (i, m) in msgs.iter().enumerate() {
        if m.content.trim().is_empty() {
            continue;
        }
        if m.role == "system" && i == 0 {
            system = m.content.clone();
            continue;
        }
        // Later system notes (reminders, directions) ride along in the next user turn.
        let role = if m.role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        match turns.last_mut() {
            Some((r, t)) if r == role => {
                t.push_str("\n\n");
                t.push_str(&m.content);
            }
            _ => turns.push((role.to_string(), m.content.clone())),
        }
    }
    if turns.first().map(|(r, _)| r.as_str()) != Some("user") {
        turns.insert(0, ("user".into(), "(The conversation begins.)".into()));
    }
    if turns.last().map(|(r, _)| r.as_str()) == Some("assistant") {
        turns.push(("user".into(), "[Continue.]".into()));
    }
    (system, turns)
}

/// The OpenAI chat shape after [`normalize_turns`].
pub fn to_openai_messages(msgs: &[ChatMessage]) -> Vec<Value> {
    let (system, turns) = normalize_turns(msgs);
    let mut out = Vec::with_capacity(turns.len() + 1);
    if !system.trim().is_empty() {
        out.push(json!({ "role": "system", "content": system }));
    }
    out.extend(
        turns
            .into_iter()
            .map(|(r, t)| json!({ "role": r, "content": t })),
    );
    out
}

/// Converts OpenAI-style messages to the Messages API shape: one top-level system
/// prompt, strictly alternating user/assistant turns, starting and ending with the user.
pub fn to_messages_api(msgs: &[ChatMessage]) -> (String, Vec<Value>) {
    let (system, turns) = normalize_turns(msgs);
    (
        system,
        turns
            .into_iter()
            .map(|(r, t)| json!({ "role": r, "content": t }))
            .collect(),
    )
}

fn messages_body(
    cfg: &EngineConfig,
    msgs: &[ChatMessage],
    s: &ModelSettings,
    stream: bool,
) -> Value {
    let (system, messages) = to_messages_api(msgs);
    // Current Claude models always think first; leave room for it on top of the reply.
    let mut body = json!({
        "model": cfg.model_or_default(s),
        "max_tokens": s.max_tokens.max(64) + 4000,
        "system": system,
        "messages": messages,
        "stream": stream,
        "output_config": { "effort": "low" },
    });
    let stops: Vec<&String> = s.stop.iter().filter(|x| !x.trim().is_empty()).collect();
    if !stops.is_empty() {
        body["stop_sequences"] = json!(stops);
    }
    if cfg.kind == EngineKind::Anthropic {
        body["fallbacks"] = json!("default");
    }
    body
}

/// Fills in a model when none is chosen. Ollama refuses a request that names no model, unlike
/// the engines that answer with whichever one is loaded.
async fn with_model(cfg: &EngineConfig, s: &ModelSettings) -> Result<EngineConfig> {
    let mut cfg = cfg.clone();
    if cfg.kind != EngineKind::Ollama || !cfg.model_or_default(s).trim().is_empty() {
        return Ok(cfg);
    }
    // Boxed: list_models checks a Bedrock key through chat_once, which comes back here.
    let models = Box::pin(list_models(&cfg)).await?;
    cfg.default_model = pick_ollama_model(&models).ok_or_else(|| {
        Error::Engine(format!(
            "{} has no chat model on this computer yet. Download one in Ollama, then try again.",
            cfg.name
        ))
    })?;
    Ok(cfg)
}

/// The first model that can chat and runs here: never one of Ollama's cloud models, which would
/// send the conversation away without the user having picked that.
fn pick_ollama_model(models: &[String]) -> Option<String> {
    models
        .iter()
        .find(|m| {
            let m = m.to_lowercase();
            let embeds = ["embed", "minilm", "bge-"].iter().any(|n| m.contains(n));
            !m.ends_with(":cloud") && !m.ends_with("-cloud") && !embeds
        })
        .cloned()
}

/// Shown when a reply is all reasoning: the length limit ran out before any visible text.
fn only_thought(cfg: &EngineConfig) -> Error {
    Error::Engine(format!(
        "The model used its whole reply thinking and never answered. Turn thinking off for it in {}, raise \"Max reply tokens\" under Studio, Model, or pick another model.",
        cfg.name
    ))
}

fn has_reasoning(message: Option<&Value>) -> bool {
    // Ollama calls the field `reasoning`; llama.cpp and LM Studio call it `reasoning_content`.
    ["reasoning", "reasoning_content"].iter().any(|k| {
        message
            .and_then(|m| m.get(k))
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty())
    })
}

/// A finished streamed reply.
#[derive(Debug, Clone, Default)]
pub struct Streamed {
    pub text: String,
    /// The model stopped because it hit the token limit; the reply can be continued.
    pub truncated: bool,
}

/// Streams a reply, calling `on_token` with each new piece of text. Returns the full text.
/// `cancel` is polled between chunks; when it returns true the stream stops early.
pub async fn chat_stream<F, C>(
    cfg: &EngineConfig,
    msgs: &[ChatMessage],
    settings: &ModelSettings,
    on_token: F,
    cancel: C,
) -> Result<String>
where
    F: FnMut(&str),
    C: Fn() -> bool,
{
    chat_stream_full(cfg, msgs, settings, on_token, cancel)
        .await
        .map(|s| s.text)
}

/// Like [`chat_stream`], and also says whether the reply was cut off by the token limit.
pub async fn chat_stream_full<F, C>(
    cfg: &EngineConfig,
    msgs: &[ChatMessage],
    settings: &ModelSettings,
    mut on_token: F,
    cancel: C,
) -> Result<Streamed>
where
    F: FnMut(&str),
    C: Fn() -> bool,
{
    if cfg.kind.is_cloud() && cfg.api_key.trim().is_empty() {
        return Err(Error::Engine(format!(
            "{} needs an API key. Add it under Engines.",
            cfg.name
        )));
    }
    let cfg = &with_model(cfg, settings).await?;
    let messages_api = cfg.kind.speaks_messages_api();
    let req = if messages_api {
        messages_api_request(cfg, client_for(cfg, None)?.post(cfg.messages_url()))
    } else {
        auth(
            client_for(cfg, None)?.post(url(cfg, "chat/completions")),
            cfg,
        )
    };
    let resp = req.json(&body(cfg, msgs, settings, true)).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(Error::Engine(friendly_status(
            cfg,
            status.as_u16(),
            text.trim(),
        )));
    }
    let mut stream = resp.bytes_stream();
    // Bytes, not text: a multi-byte character (emoji) can be split across network chunks.
    let mut buf: Vec<u8> = Vec::new();
    let mut st = StreamState::default();
    let mut ended = false;
    while let Some(chunk) = stream.next().await {
        if cancel() {
            break;
        }
        buf.extend_from_slice(&chunk?);
        while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=nl).collect();
            if st.line(
                cfg,
                messages_api,
                &String::from_utf8_lossy(&line),
                &mut on_token,
            )? {
                ended = true;
                break;
            }
        }
        if ended {
            break;
        }
    }
    // A last line without a trailing newline.
    if !ended && !buf.is_empty() && !cancel() {
        st.line(
            cfg,
            messages_api,
            &String::from_utf8_lossy(&buf),
            &mut on_token,
        )?;
    }
    let text = clean_reply(&st.full);
    if text.is_empty() && st.truncated && (st.reasoned || !st.full.trim().is_empty()) {
        return Err(only_thought(cfg));
    }
    Ok(Streamed {
        text,
        truncated: st.truncated,
    })
}

#[derive(Default)]
struct StreamState {
    full: String,
    shown: usize,
    truncated: bool,
    /// The engine sent reasoning in its own field.
    reasoned: bool,
}

impl StreamState {
    /// Handles one SSE line. Returns true when the stream is finished.
    fn line<F: FnMut(&str)>(
        &mut self,
        cfg: &EngineConfig,
        messages_api: bool,
        line: &str,
        on_token: &mut F,
    ) -> Result<bool> {
        let line = line.trim();
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(false);
        };
        let data = data.trim();
        if data == "[DONE]" {
            return Ok(true);
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return Ok(false);
        };
        // An error sent in the middle of a stream (OpenAI-style or Messages API).
        if let Some(e) = v.get("error") {
            let msg = e
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| e.to_string());
            return Err(Error::Engine(format!(
                "{} stopped with an error: {msg}",
                cfg.name
            )));
        }
        if messages_api {
            match v.get("type").and_then(Value::as_str) {
                Some("message_stop") => return Ok(true),
                Some("message_delta") => match v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    Some("refusal") => {
                        return Err(Error::Engine(format!(
                            "{} declined to continue this conversation. Its usage rules are stricter than a local model's; try a local engine for this character.",
                            cfg.name
                        )))
                    }
                    Some("max_tokens") => self.truncated = true,
                    _ => {}
                },
                _ => {}
            }
        } else if v
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("length")
        {
            self.truncated = true;
        }
        let delta = if messages_api {
            // Only visible text; thinking arrives as separate thinking deltas and is skipped.
            if v.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
                v.pointer("/delta/text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            } else {
                ""
            }
        } else {
            self.reasoned |= has_reasoning(v.pointer("/choices/0/delta"));
            v.pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        if delta.is_empty() {
            return Ok(false);
        }
        self.full.push_str(delta);
        // Show only text outside reasoning blocks, and hold back a possible partial tag.
        let visible = visible_prefix(&self.full);
        if visible.len() > self.shown {
            on_token(&visible[self.shown..]);
            self.shown = visible.len();
        }
        Ok(false)
    }
}

/// The part of a streaming reply that is safe to show: reasoning removed, and any trailing
/// text that could be the start of a `<think>`/`<thinking>` tag held back.
fn visible_prefix(full: &str) -> String {
    let mut out = String::new();
    let mut rest = full;
    loop {
        let open = ["<think>", "<thinking>"]
            .iter()
            .filter_map(|t| rest.find(t).map(|i| (i, *t)))
            .min_by_key(|(i, _)| *i);
        match open {
            Some((i, tag)) => {
                out.push_str(&rest[..i]);
                let close = if tag == "<think>" {
                    "</think>"
                } else {
                    "</thinking>"
                };
                match rest[i..].find(close) {
                    Some(j) => rest = &rest[i + j + close.len()..],
                    None => return out,
                }
            }
            None => {
                // A reply that opens with reasoning but only shows the closing tag.
                if let Some(j) = rest.find("</think>").or_else(|| rest.find("</thinking>")) {
                    if out.is_empty() {
                        let close_len = if rest[j..].starts_with("</think>") {
                            8
                        } else {
                            11
                        };
                        rest = &rest[j + close_len..];
                        out.clear();
                        continue;
                    }
                }
                // Hold back a trailing "<", "<th", ... that may become a tag.
                let hold = rest
                    .rfind('<')
                    .filter(|k| "<thinking>".starts_with(&rest[*k..]) && rest.len() - k < 11);
                out.push_str(&rest[..hold.unwrap_or(rest.len())]);
                return out;
            }
        }
    }
}

/// Turns an HTTP error from an engine into something a person can act on.
fn friendly_status(cfg: &EngineConfig, status: u16, body: &str) -> String {
    let lower = body.to_lowercase();
    if lower.contains("no model")
        || lower.contains("model not found")
        || lower.contains("not loaded")
        || lower.contains("no models loaded")
    {
        return format!("{} has no model loaded. Load one in {} (or pick a model under Studio, Model), then try again.", cfg.name, cfg.name);
    }
    if status == 401 || status == 403 {
        return format!(
            "{} refused the API key ({status}). Check the key under Engines.",
            cfg.name
        );
    }
    if lower.contains("context") && (lower.contains("length") || lower.contains("exceed")) {
        return format!("The conversation is longer than {}'s context window. Lower \"Context size\" under Studio, Model to match the model.", cfg.name);
    }
    let short: String = body.chars().take(300).collect();
    format!("{} answered {status}: {short}", cfg.name)
}

/// Cuts a reply where the model starts writing the user's lines (for engines that ignore
/// stop strings), and drops a leading "Name:" the model sometimes adds.
pub fn trim_reply(text: &str, char_name: &str, stops: &[String]) -> String {
    let mut out = text.to_string();
    for s in stops {
        let s = s.trim_start_matches('\n');
        if s.is_empty() {
            continue;
        }
        if let Some(i) = out.find(&format!("\n{s}")) {
            out.truncate(i);
        }
    }
    let prefix = format!("{char_name}:");
    if !char_name.is_empty() && out.trim_start().starts_with(&prefix) {
        out = out.trim_start()[prefix.len()..].to_string();
    }
    out.trim().to_string()
}

/// One-shot completion for background jobs (suggestions, reflection).
pub async fn chat_once(
    cfg: &EngineConfig,
    msgs: &[ChatMessage],
    settings: &ModelSettings,
) -> Result<String> {
    if cfg.kind.is_cloud() && cfg.api_key.trim().is_empty() {
        return Err(Error::Engine(format!(
            "{} needs an API key. Add it under Engines.",
            cfg.name
        )));
    }
    let cfg = &with_model(cfg, settings).await?;
    let http = client_for(cfg, Some(Duration::from_secs(300)))?;
    let req = if cfg.kind.speaks_messages_api() {
        messages_api_request(cfg, http.post(cfg.messages_url()))
    } else {
        auth(http.post(url(cfg, "chat/completions")), cfg)
    };
    let resp = req.json(&body(cfg, msgs, settings, false)).send().await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(Error::Engine(friendly_status(
            cfg,
            status.as_u16(),
            text.trim(),
        )));
    }
    let v: Value = resp.json().await?;
    if cfg.kind.speaks_messages_api() {
        if v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
            return Err(Error::Engine(format!(
                "{} declined this request.",
                cfg.name
            )));
        }
        let text: String = v
            .get("content")
            .and_then(Value::as_array)
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        return Ok(clean_reply(&text));
    }
    let raw = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or("");
    let text = clean_reply(raw);
    let cut = v
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("length");
    if text.is_empty()
        && cut
        && (has_reasoning(v.pointer("/choices/0/message")) || !raw.trim().is_empty())
    {
        return Err(only_thought(cfg));
    }
    Ok(text)
}

/// Removes `<think>…</think>` / `<thinking>…</thinking>` reasoning from a reply.
pub fn clean_reply(text: &str) -> String {
    let mut out = text.to_string();
    for (open, close) in [("<think>", "</think>"), ("<thinking>", "</thinking>")] {
        while let Some(start) = out.find(open) {
            match out[start..].find(close) {
                Some(end) => out.replace_range(start..start + end + close.len(), ""),
                None => out.truncate(start),
            }
        }
        // Templates that open the block themselves leave only the closing tag.
        if let Some(end) = out.find(close) {
            out.replace_range(..end + close.len(), "");
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_api_shape() {
        let msgs = vec![
            ChatMessage::new("system", "You are Mia."),
            ChatMessage::new("assistant", "Hi!"),
            ChatMessage::new("user", "hey"),
            ChatMessage::new("system", "[Stay in character]"),
            ChatMessage::new("user", "how are you"),
            ChatMessage::new("assistant", "good"),
        ];
        let (system, turns) = to_messages_api(&msgs);
        assert_eq!(system, "You are Mia.");
        let roles: Vec<&str> = turns.iter().map(|t| t["role"].as_str().unwrap()).collect();
        assert_eq!(
            roles,
            vec!["user", "assistant", "user", "assistant", "user"]
        );
        assert!(turns[2]["content"]
            .as_str()
            .unwrap()
            .contains("Stay in character"));
    }

    #[test]
    fn local_turns_alternate() {
        let m = |r: &str, c: &str| ChatMessage {
            role: r.into(),
            content: c.into(),
        };
        // Greeting first, a direction note, then the reminder before the last user message.
        let msgs = vec![
            m("system", "sys"),
            m("assistant", "Hi!"),
            m("user", "hey"),
            m("system", "[Direction]"),
            m("system", "reminder"),
            m("user", "how are you"),
        ];
        let out = to_openai_messages(&msgs);
        let roles: Vec<&str> = out.iter().map(|v| v["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user"]);
        assert!(out[3]["content"].as_str().unwrap().ends_with("how are you"));
    }

    #[test]
    fn reads_the_context_each_engine_loaded() {
        let lm = json!({"models": [
            {"type": "llm", "key": "a/gemma", "max_context_length": 262144,
             "loaded_instances": [{"id": "gemma", "config": {"context_length": 4096}}]},
            {"type": "llm", "key": "b/qwen", "max_context_length": 131072, "loaded_instances": []},
            {"type": "embedding", "key": "nomic", "loaded_instances": [{"id": "nomic", "config": {"context_length": 2048}}]}
        ]});
        assert_eq!(
            read_context(EngineKind::LmStudio, &lm, "a/gemma"),
            Some(4096)
        );
        assert_eq!(read_context(EngineKind::LmStudio, &lm, "gemma"), Some(4096));
        assert_eq!(read_context(EngineKind::LmStudio, &lm, ""), Some(4096));
        assert_eq!(read_context(EngineKind::LmStudio, &lm, "b/qwen"), None);
        let ollama = json!({"models": [
            {"name": "llama3.2:latest", "model": "llama3.2:latest", "context_length": 4096},
            {"name": "qwen3:8b", "model": "qwen3:8b", "context_length": 32768}
        ]});
        assert_eq!(
            read_context(EngineKind::Ollama, &ollama, "llama3.2"),
            Some(4096)
        );
        assert_eq!(
            read_context(EngineKind::Ollama, &ollama, "qwen3:8b"),
            Some(32768)
        );
        assert_eq!(read_context(EngineKind::Ollama, &ollama, ""), None);
        let props = json!({"default_generation_settings": {"n_ctx": 8192}});
        assert_eq!(
            read_context(EngineKind::LlamaCpp, &props, "any"),
            Some(8192)
        );
        assert_eq!(
            read_context(EngineKind::KoboldCpp, &json!({"value": 6144}), "x"),
            Some(6144)
        );
        assert_eq!(read_context(EngineKind::KoboldCpp, &json!({}), "x"), None);
    }

    #[test]
    fn strips_thinking_variants() {
        assert_eq!(clean_reply("<thinking>plan</thinking>Hello"), "Hello");
        assert_eq!(clean_reply("plan</think>Hello"), "Hello");
    }

    #[test]
    fn strips_thinking() {
        assert_eq!(clean_reply("<think>hmm</think>\nHello"), "Hello");
        assert_eq!(clean_reply("Hi <think>unfinished"), "Hi");
        assert_eq!(clean_reply("reasoning</think>Hey"), "Hey");
    }
}
