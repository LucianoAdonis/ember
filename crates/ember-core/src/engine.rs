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
    };
    vec![
        p("lmstudio", "LM Studio", EngineKind::LmStudio, "http://127.0.0.1:1234/v1"),
        p("ollama", "Ollama", EngineKind::Ollama, "http://127.0.0.1:11434/v1"),
        p("llamacpp", "llama.cpp server", EngineKind::LlamaCpp, "http://127.0.0.1:8080/v1"),
        p("koboldcpp", "KoboldCpp", EngineKind::KoboldCpp, "http://127.0.0.1:5001/v1"),
        p("mlx", "MLX (mlx_lm.server)", EngineKind::Mlx, "http://127.0.0.1:8081/v1"),
    ]
}

fn client(timeout: Option<Duration>) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder().connect_timeout(Duration::from_secs(5));
    if let Some(t) = timeout {
        b = b.timeout(t);
    }
    // Local engines only; never route them through a system proxy.
    Ok(b.no_proxy().build()?)
}

fn url(cfg: &EngineConfig, path: &str) -> String {
    format!("{}/{}", cfg.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
}

fn auth(req: reqwest::RequestBuilder, cfg: &EngineConfig) -> reqwest::RequestBuilder {
    if cfg.api_key.is_empty() {
        req
    } else {
        req.bearer_auth(&cfg.api_key)
    }
}

/// Lists model ids the engine reports. Doubles as a connection test.
pub async fn list_models(cfg: &EngineConfig) -> Result<Vec<String>> {
    let resp = auth(client(Some(Duration::from_secs(8)))?.get(url(cfg, "models")), cfg)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(Error::Engine(format!("{} answered {}", cfg.name, resp.status())));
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
    let model = if !s.model.is_empty() { s.model.clone() } else { cfg.default_model.clone() };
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
    let resp = auth(client(None)?.post(url(cfg, "chat/completions")), cfg)
        .json(&body(cfg, msgs, settings, true))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(Error::Engine(format!("{} answered {status}: {}", cfg.name, text.trim())));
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
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                return Ok(clean_reply(&full));
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            let delta = v.pointer("/choices/0/delta/content").and_then(Value::as_str).unwrap_or("");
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
pub async fn chat_once(cfg: &EngineConfig, msgs: &[ChatMessage], settings: &ModelSettings) -> Result<String> {
    let resp = auth(client(Some(Duration::from_secs(120)))?.post(url(cfg, "chat/completions")), cfg)
        .json(&body(cfg, msgs, settings, false))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(Error::Engine(format!("{} answered {}", cfg.name, resp.status())));
    }
    let v: Value = resp.json().await?;
    let text = v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("");
    Ok(clean_reply(text))
}

/// Removes `<think>…</think>` reasoning and stray role prefixes from a reply.
pub fn clean_reply(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find("<think>") {
        match out[start..].find("</think>") {
            Some(end) => out.replace_range(start..start + end + "</think>".len(), ""),
            None => out.truncate(start),
        }
    }
    if let Some(end) = out.find("</think>") {
        out.replace_range(..end + "</think>".len(), "");
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_thinking() {
        assert_eq!(clean_reply("<think>hmm</think>\nHello"), "Hello");
        assert_eq!(clean_reply("Hi <think>unfinished"), "Hi");
        assert_eq!(clean_reply("reasoning</think>Hey"), "Hey");
    }
}
