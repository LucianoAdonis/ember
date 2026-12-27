//! Talks to a real Ollama. Skipped unless asked for:
//!
//!   EMBER_LIVE_OLLAMA=http://127.0.0.1:11434/v1 cargo test -p ember-core --test live_ollama -- --ignored --nocapture
//!
//! Needs one thinking model pulled, for example `ollama pull qwen3.5:0.8b`.

use ember_core::character::ModelSettings;
use ember_core::engine::{self, EngineConfig, EngineKind};
use ember_core::prompt::ChatMessage;

/// Ollama as Ember sets it up, with no model chosen.
fn ollama() -> EngineConfig {
    let mut cfg = engine::presets()
        .into_iter()
        .find(|e| e.kind == EngineKind::Ollama)
        .unwrap();
    if let Ok(url) = std::env::var("EMBER_LIVE_OLLAMA") {
        cfg.base_url = url;
    }
    cfg
}

fn messages() -> Vec<ChatMessage> {
    vec![
        ChatMessage::new(
            "system",
            "You are Mia, a 29-year-old pastry chef in Valparaíso. Answer in character, in one or two sentences.",
        ),
        ChatMessage::new("user", "Hi, how was your day?"),
    ]
}

#[tokio::test]
#[ignore = "needs a running Ollama"]
async fn a_thinking_model_answers_within_the_default_limit() {
    let settings = ModelSettings::default();
    println!("max_tokens: {}", settings.max_tokens);

    let once = engine::chat_once(&ollama(), &messages(), &settings)
        .await
        .unwrap();
    println!("one-shot: {once}");
    assert!(!once.is_empty());

    let streamed = engine::chat_stream_full(&ollama(), &messages(), &settings, |_| {}, || false)
        .await
        .unwrap();
    println!("streamed: {}", streamed.text);
    assert!(!streamed.text.is_empty());
}
