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
        });
    }
    json!({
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
    })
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
    if cfg.kind == EngineKind::Anthropic {
        body["fallbacks"] = json!("default");
    }
    body
}

/// Streams a reply, calling `on_token` with each new piece of text. Returns the full text.
/// `cancel` is polled between chunks; when it returns true the stream stops early.
pub async fn chat_stream<F, C>(
    cfg: &EngineConfig,
    msgs: &[ChatMessage],
    settings: &ModelSettings,
    mut on_token: F,
    cancel: C,
) -> Result<String>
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
        return Err(Error::Engine(format!(
            "{} answered {status}: {}",
            cfg.name,
            text.trim()
        )));
    }
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut full = String::new();
    let mut in_think = false;
    while let Some(chunk) = stream.next().await {
        if cancel() {
            break;
        }
        buf.push_str(&String::from_utf8_lossy(&chunk?));
        while let Some(nl) = buf.find('\n') {
            let line = buf[..nl].trim().to_string();
            buf.drain(..=nl);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                return Ok(clean_reply(&full));
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if messages_api {
                match v.get("type").and_then(Value::as_str) {
                    Some("message_stop") => return Ok(clean_reply(&full)),
                    Some("error") => {
                        let msg = v
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error");
                        return Err(Error::Engine(format!("{}: {msg}", cfg.name)));
                    }
                    Some("message_delta")
                        if v.pointer("/delta/stop_reason").and_then(Value::as_str)
                            == Some("refusal") =>
                    {
                        return Err(Error::Engine(format!(
                            "{} declined to continue this conversation. Its usage rules are stricter than a local model's; try a local engine for this character.",
                            cfg.name
                        )));
                    }
                    _ => {}
                }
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
                v.pointer("/choices/0/delta/content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            };
            if delta.is_empty() {
                continue;
            }
            full.push_str(delta);
            // Hide reasoning blocks from the live view.
            if delta.contains("<think>") {
                in_think = true;
            }
            if !in_think {
                on_token(delta);
            }
            if delta.contains("</think>") {
                in_think = false;
            }
        }
    }
    Ok(clean_reply(&full))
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
        return Err(Error::Engine(format!(
            "{} answered {status}: {}",
            cfg.name,
            text.trim()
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
    let text = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or("");
    Ok(clean_reply(text))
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
