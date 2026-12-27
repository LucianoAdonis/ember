//! Talks to a real Ollama. Skipped unless asked for:
//!
//!   EMBER_LIVE_OLLAMA=http://127.0.0.1:11434/v1 cargo test -p ember-core --test live_ollama -- --ignored --nocapture
//!
//! Needs one thinking model pulled, for example `ollama pull qwen3.5:0.8b`.

use ember_core::character::{Character, ModelSettings};
use ember_core::chat::{Role, Scenario, UserProfile};
use ember_core::context;
use ember_core::engine::{self, EngineConfig, EngineKind};
use ember_core::prompt::{ChatMessage, PromptInput};
use ember_core::store::Store;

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

/// Several turns of a saved chat, put together the way the app does it.
#[tokio::test]
#[ignore = "needs a running Ollama"]
async fn a_saved_chat_goes_on_for_several_turns() {
    let dir = std::env::temp_dir().join(format!("ember-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ember.db");
    let s = Store::open(&path).unwrap();
    let mia = s
        .save_character(Character {
            name: "Mia".into(),
            age: 29,
            tagline: "a pastry chef in Valparaíso".into(),
            ..Default::default()
        })
        .unwrap();
    s.add_memory(&mia.id, "Leo has a cat called Pixel", "about you", true)
        .unwrap();
    let chat = s
        .create_chat(&mia.id, "test", &Scenario::default())
        .unwrap();
    let user = UserProfile {
        name: "Leo".into(),
        ..Default::default()
    };
    let lines = [
        "Hi, how was your day?",
        "What did you bake today?",
        "Do you remember what my cat is called?",
    ];
    for line in lines {
        s.add_message(&chat.id, Role::User, line).unwrap();
        let mut character = mia.clone();
        if let Some(size) = engine::loaded_context(&ollama(), &character.model).await {
            character.model.context_tokens = character.model.context_tokens.min(size);
        }
        let built = context::build(&PromptInput {
            character: &character,
            user: &user,
            scenario: &chat.scenario,
            memories: &s.list_memories(&mia.id).unwrap(),
            history: &s.list_messages(&chat.id).unwrap(),
            now: chrono::Local::now(),
            last_seen: None,
            summary: None,
        });
        assert_eq!(built.report.memory_ids.len(), 1);
        assert!(built.messages.iter().any(|m| m.content.contains("Pixel")));
        let reply = engine::chat_stream_full(
            &ollama(),
            &built.messages,
            &character.model,
            |_| {},
            || false,
        )
        .await
        .unwrap();
        let text = engine::trim_reply(&reply.text, "Mia", &[]);
        println!("Leo: {line}\nMia: {text}");
        assert!(!text.is_empty());
        s.add_message(&chat.id, Role::Character, &text).unwrap();
    }
    // Once loaded, Ollama says how much room it gave the model nobody chose by name.
    let size = engine::loaded_context(&ollama(), &mia.model).await;
    println!("context size: {size:?}");
    assert!(size.is_some_and(|n| n >= 1024));

    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.list_messages(&chat.id).unwrap().len(), 6);
}
