use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use ember_core::card::{self, Imported};
use ember_core::character::Character;
use ember_core::chat::{Chat, Feedback, Memory, Message, Role, Scenario, UserProfile};
use ember_core::context::{self, ContextReport};
use ember_core::engine::{self, EngineConfig};
use ember_core::prompt::{self, ChatMessage, PromptInput, Reflection};
use ember_core::recall::{self, Query};
use ember_core::sheet;
use ember_core::store::VaultStatus;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// The user confirmed they are 18 or older on first run.
    pub adult_confirmed: bool,
    pub default_engine_id: String,
    /// "stream" shows text as it is written; "delayed" shows a typing indicator
    /// and then the whole message, like a real chat.
    pub delivery: String,
    /// Typing speed for delayed delivery, in characters per second.
    pub typing_cps: u32,
    /// Update affection, trust, mood and memories after each reply.
    pub auto_reflect: bool,
    /// Offer three suggested replies after each message.
    pub auto_suggest: bool,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            adult_confirmed: false,
            default_engine_id: "lmstudio".into(),
            delivery: "delayed".into(),
            typing_cps: 28,
            auto_reflect: true,
            auto_suggest: true,
            theme: "dark".into(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    Token {
        text: String,
    },
    Done {
        message: Message,
        /// The model hit its length limit; the reply can be continued.
        #[serde(default)]
        truncated: bool,
    },
    Error {
        message: String,
    },
}

// ---- vault ----

#[tauri::command]
pub fn vault_status(state: State<AppState>) -> VaultStatus {
    state.store.lock().unwrap().vault_status()
}

#[tauri::command]
pub async fn vault_unlock(state: State<'_, AppState>, passphrase: String) -> CmdResult<()> {
    // Async so the key derivation (about half a second) runs off the UI thread.
    state.store.lock().unwrap().unlock(&passphrase).map_err(err)
}

#[tauri::command]
pub fn vault_lock(state: State<AppState>) {
    state.store.lock().unwrap().lock();
}

#[tauri::command]
pub async fn vault_set_passphrase(
    state: State<'_, AppState>,
    current: Option<String>,
    passphrase: String,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_passphrase(current.as_deref(), &passphrase)
        .map_err(err)
}

#[tauri::command]
pub async fn vault_disable(state: State<'_, AppState>, passphrase: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .disable_vault(&passphrase)
        .map_err(err)
}

// ---- settings ----

fn settings(state: &AppState) -> AppSettings {
    state
        .store
        .lock()
        .unwrap()
        .get_setting("app")
        .ok()
        .flatten()
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> AppSettings {
    settings(&state)
}

#[tauri::command]
pub fn save_settings(state: State<AppState>, value: AppSettings) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_setting("app", &value)
        .map_err(err)
}

#[tauri::command]
pub fn get_profile(state: State<AppState>) -> UserProfile {
    state
        .store
        .lock()
        .unwrap()
        .get_setting("profile")
        .ok()
        .flatten()
        .unwrap_or_default()
}

#[tauri::command]
pub fn save_profile(state: State<AppState>, value: UserProfile) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_setting("profile", &value)
        .map_err(err)
}

// ---- engines ----

fn engines(state: &AppState) -> Vec<EngineConfig> {
    state
        .store
        .lock()
        .unwrap()
        .get_setting("engines")
        .ok()
        .flatten()
        .unwrap_or_else(engine::presets)
}

#[tauri::command]
pub fn list_engines(state: State<AppState>) -> Vec<EngineConfig> {
    engines(&state)
}

#[tauri::command]
pub fn engine_presets() -> Vec<EngineConfig> {
    engine::presets()
}

#[tauri::command]
pub fn cloud_presets() -> Vec<EngineConfig> {
    engine::cloud_presets()
}

#[tauri::command]
pub fn save_engines(state: State<AppState>, value: Vec<EngineConfig>) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_setting("engines", &value)
        .map_err(err)
}

#[tauri::command]
pub async fn engine_models(value: EngineConfig) -> CmdResult<Vec<String>> {
    engine::list_models(&value).await.map_err(err)
}

fn engine_for(state: &AppState, c: &Character) -> CmdResult<EngineConfig> {
    let all = engines(state);
    let wanted = if c.model.engine_id.is_empty() {
        settings(state).default_engine_id
    } else {
        c.model.engine_id.clone()
    };
    all.iter()
        .find(|e| e.id == wanted)
        .or_else(|| all.first())
        .cloned()
        .ok_or_else(|| "No engine is set up. Add one under Engines.".to_string())
}

// ---- characters ----

#[tauri::command]
pub fn list_characters(state: State<AppState>) -> CmdResult<Vec<Character>> {
    state.store.lock().unwrap().list_characters().map_err(err)
}

#[tauri::command]
pub fn get_character(state: State<AppState>, id: String) -> CmdResult<Character> {
    state.store.lock().unwrap().get_character(&id).map_err(err)
}

/// A blank character built from the user's saved defaults, if any.
#[tauri::command]
pub fn new_character(state: State<AppState>) -> Character {
    // "Use as defaults" carries sliders, voice, content, consistency and model settings,
    // never who the character is (name, job, looks, story, likes).
    let defaults: Option<Character> = state
        .store
        .lock()
        .unwrap()
        .get_setting("character_defaults")
        .ok()
        .flatten();
    let mut c = Character::default();
    if let Some(d) = defaults {
        let mut p = d.personality;
        p.traits = Vec::new();
        p.likes = Vec::new();
        p.dislikes = Vec::new();
        c.personality = p;
        c.speech = d.speech;
        c.content = d.content;
        c.consistency = d.consistency;
        c.model = d.model;
    }
    c
}

/// Saves this character's settings as the starting point for new companions.
#[tauri::command]
pub fn save_character_defaults(state: State<AppState>, value: Option<Character>) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    match value {
        Some(c) => store.set_setting("character_defaults", &c).map_err(err),
        None => store
            .set_setting("character_defaults", &Character::default())
            .map_err(err),
    }
}

/// Invents a full character from a description. Not saved; opens in the studio.
#[tauri::command]
pub async fn generate_character(
    state: State<'_, AppState>,
    description: String,
    engine_id: Option<String>,
) -> CmdResult<Character> {
    let base = new_character(state.clone());
    let profile: UserProfile = state
        .store
        .lock()
        .unwrap()
        .get_setting("profile")
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut probe = base.clone();
    if let Some(e) = engine_id {
        probe.model.engine_id = e;
    }
    let engine = engine_for(&state, &probe)?;
    let mut s = probe.model.clone();
    s.temperature = 0.9;
    s.max_tokens = 3500;
    let text = engine::chat_once(
        &engine,
        &prompt::generate_request(&description, &profile.name),
        &s,
    )
    .await
    .map_err(err)?;
    // The engine picked to write the sheet is not the character's chat engine: base.model stays.
    sheet::sheet_from_reply(&text, &base, true).map_err(err)
}

/// Applies a plain-language change to a character ("make her more jealous"). Not saved.
#[tauri::command]
pub async fn refine_character(
    state: State<'_, AppState>,
    character: Character,
    instruction: String,
) -> CmdResult<Character> {
    let engine = engine_for(&state, &character)?;
    let mut s = character.model.clone();
    s.temperature = 0.7;
    s.max_tokens = 3500;
    let text = engine::chat_once(
        &engine,
        &prompt::refine_request(&character, &instruction),
        &s,
    )
    .await
    .map_err(err)?;
    let mut c = sheet::sheet_from_reply(&text, &character, false).map_err(err)?;
    // Live relationship numbers are the story's, not the sheet editor's.
    c.relationship.affection = character.relationship.affection;
    c.relationship.trust = character.relationship.trust;
    c.relationship.mood = character.relationship.mood.clone();
    Ok(c)
}

#[tauri::command]
pub fn save_character(state: State<AppState>, value: Character) -> CmdResult<Character> {
    state
        .store
        .lock()
        .unwrap()
        .save_character(value)
        .map_err(err)
}

#[tauri::command]
pub fn delete_character(state: State<AppState>, id: String) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .delete_character(&id)
        .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    character: Character,
    needs_age: bool,
}

/// Imports a card file. When the card states no age, the character is returned
/// unsaved so the user can set one in the studio.
#[tauri::command]
pub fn import_card(
    state: State<AppState>,
    bytes: Vec<u8>,
    avatar: Option<String>,
) -> CmdResult<ImportResult> {
    let Imported {
        mut character,
        needs_age,
    } = card::import_bytes(&bytes).map_err(err)?;
    if character.avatar.is_none() {
        character.avatar = avatar;
    }
    if needs_age {
        return Ok(ImportResult {
            character,
            needs_age,
        });
    }
    let saved = state
        .store
        .lock()
        .unwrap()
        .save_character(character)
        .map_err(err)?;
    Ok(ImportResult {
        character: saved,
        needs_age: false,
    })
}

#[tauri::command]
pub fn export_card(state: State<AppState>, id: String) -> CmdResult<String> {
    let c = state
        .store
        .lock()
        .unwrap()
        .get_character(&id)
        .map_err(err)?;
    serde_json::to_string_pretty(&card::export_v2(&c)).map_err(err)
}

// ---- chats ----

#[tauri::command]
pub fn list_chats(state: State<AppState>, character_id: String) -> CmdResult<Vec<Chat>> {
    state
        .store
        .lock()
        .unwrap()
        .list_chats(&character_id)
        .map_err(err)
}

/// Starts a chat; the character opens with one of their greetings.
#[tauri::command]
pub fn create_chat(
    state: State<AppState>,
    character_id: String,
    title: String,
    scenario: Scenario,
    greeting: Option<usize>,
) -> CmdResult<Chat> {
    let store = state.store.lock().unwrap();
    let c = store.get_character(&character_id).map_err(err)?;
    let profile: UserProfile = store
        .get_setting("profile")
        .ok()
        .flatten()
        .unwrap_or_default();
    let chat = store
        .create_chat(&character_id, &title, &scenario)
        .map_err(err)?;
    if let Some(text) = c.greetings.get(greeting.unwrap_or(0)) {
        let user = if profile.name.is_empty() {
            "you"
        } else {
            profile.name.as_str()
        };
        let text = text.replace("{{char}}", &c.name).replace("{{user}}", user);
        store
            .add_message(&chat.id, Role::Character, &text)
            .map_err(err)?;
    }
    Ok(chat)
}

#[tauri::command]
pub fn update_chat(
    state: State<AppState>,
    id: String,
    title: String,
    scenario: Scenario,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .update_chat(&id, &title, &scenario)
        .map_err(err)
}

#[tauri::command]
pub fn delete_chat(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_chat(&id).map_err(err)
}

#[tauri::command]
pub fn list_messages(state: State<AppState>, chat_id: String) -> CmdResult<Vec<Message>> {
    state
        .store
        .lock()
        .unwrap()
        .list_messages(&chat_id)
        .map_err(err)
}

#[tauri::command]
pub fn edit_message(state: State<AppState>, id: String, text: String) -> CmdResult<Message> {
    state
        .store
        .lock()
        .unwrap()
        .edit_message(&id, &text)
        .map_err(err)
}

#[tauri::command]
pub fn delete_message(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_message(&id).map_err(err)
}

#[tauri::command]
pub fn rewind_to(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().rewind_to(&id).map_err(err)
}

#[tauri::command]
pub fn branch_chat(state: State<AppState>, message_id: String) -> CmdResult<Chat> {
    state
        .store
        .lock()
        .unwrap()
        .branch_chat(&message_id)
        .map_err(err)
}

#[tauri::command]
pub fn set_active_variant(state: State<AppState>, id: String, active: usize) -> CmdResult<Message> {
    state
        .store
        .lock()
        .unwrap()
        .set_active_variant(&id, active)
        .map_err(err)
}

// ---- generation ----

struct Prepared {
    character: Character,
    engine: EngineConfig,
    messages: Vec<ChatMessage>,
    /// History messages that didn't fit the context this time.
    dropped: usize,
    /// How many messages the stored summary already covers.
    summarized: usize,
    /// The user message being answered.
    user_message_id: Option<String>,
    user_name: String,
    report: ContextReport,
}

/// The context size the engine loaded this character's model with, if it says. Asked again
/// after a while, since the user can reload the model with another size at any time.
async fn loaded_context(state: &AppState, engine: &EngineConfig, c: &Character) -> Option<u32> {
    let key = [
        &engine.id,
        &engine.base_url,
        &engine.default_model,
        &c.model.model,
    ]
    .map(String::as_str)
    .join("\n");
    if let Some((at, size)) = state.loaded.lock().unwrap().get(&key) {
        let fresh = Duration::from_secs(if size.is_some() { 60 } else { 10 });
        if at.elapsed() < fresh {
            return *size;
        }
    }
    let size = engine::loaded_context(engine, &c.model).await;
    state
        .loaded
        .lock()
        .unwrap()
        .insert(key, (Instant::now(), size));
    size
}

/// Never plans for more context than the engine really has: it would cut the prompt unseen.
async fn fit_to_engine(state: &AppState, engine: &EngineConfig, c: &mut Character) -> Option<u32> {
    let loaded = loaded_context(state, engine, c).await;
    if let Some(n) = loaded {
        c.model.context_tokens = c.model.context_tokens.min(n);
    }
    loaded
}

/// Gathers everything for a reply. The store is locked only while reading from it.
async fn prepare(
    state: &AppState,
    chat_id: &str,
    history_end: Option<usize>,
) -> CmdResult<Prepared> {
    let mut character = {
        let store = state.store.lock().unwrap();
        let chat = store.get_chat(chat_id).map_err(err)?;
        store.get_character(&chat.character_id).map_err(err)?
    };
    let engine = engine_for(state, &character)?;
    fit_to_engine(state, &engine, &mut character).await;

    let store = state.store.lock().unwrap();
    let chat = store.get_chat(chat_id).map_err(err)?;
    let profile: UserProfile = store
        .get_setting("profile")
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut history = store.list_messages(chat_id).map_err(err)?;
    if let Some(end) = history_end {
        history.truncate(end);
    }
    let memories = store.list_memories(&character.id).map_err(err)?;
    let summary = if character.consistency.summaries {
        store.get_summary(chat_id).map_err(err)?
    } else {
        None
    };
    // The gap is measured to the user's previous message, not the one being answered now.
    let current_turn = history.iter().rev().find(|m| m.role == Role::User);
    let user_message_id = current_turn.map(|m| m.id.clone());
    let last_seen = store
        .last_user_message_before(&character.id, current_turn.map(|m| m.created_at.as_str()))
        .ok()
        .flatten()
        .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
        .map(|t| t.with_timezone(&Local));
    drop(store);

    let scenario = if chat.scenario.is_empty() && !character.default_scenario.is_empty() {
        Scenario {
            setup: character.default_scenario.clone(),
            ..Default::default()
        }
    } else {
        chat.scenario.clone()
    };
    let built = context::build(&PromptInput {
        character: &character,
        user: &profile,
        scenario: &scenario,
        memories: &memories,
        history: &history,
        now: Local::now(),
        last_seen,
        summary: summary.as_ref().map(|(n, t)| (*n, t.as_str())),
    });
    let summarized = summary.map(|(n, _)| n).unwrap_or(0);
    Ok(Prepared {
        character,
        engine,
        messages: built.messages,
        dropped: built.dropped,
        report: built.report,
        summarized,
        user_message_id,
        user_name: if profile.name.is_empty() {
            "User".into()
        } else {
            profile.name
        },
    })
}

/// Stop strings so the model doesn't write the user's side of the chat.
fn stop_strings(user_name: &str) -> Vec<String> {
    let mut v = vec![format!("\n{user_name}:"), "\n{{user}}:".to_string()];
    if user_name != "User" {
        v.push("\nUser:".into());
    }
    v
}

async fn stream_reply(
    state: &AppState,
    p: &Prepared,
    channel: &Channel<StreamEvent>,
) -> CmdResult<engine::Streamed> {
    state.cancel.store(false, Ordering::SeqCst);
    let mut settings = p.character.model.clone();
    let user = if p.user_name.is_empty() {
        "User"
    } else {
        p.user_name.as_str()
    };
    settings.stop = stop_strings(user);
    let out = engine::chat_stream_full(
        &p.engine,
        &p.messages,
        &settings,
        |t| {
            let _ = channel.send(StreamEvent::Token {
                text: t.to_string(),
            });
        },
        || state.cancel.load(Ordering::SeqCst),
    )
    .await
    .map_err(err)?;
    let text = engine::trim_reply(&out.text, &p.character.name, &settings.stop);
    if text.is_empty() {
        if state.cancel.load(Ordering::SeqCst) {
            return Err(STOPPED.into());
        }
        return Err(
            "The model returned an empty reply. Try regenerating or check the engine.".into(),
        );
    }
    Ok(engine::Streamed {
        text,
        truncated: out.truncated,
    })
}

/// Returned when the user pressed Stop before any text arrived; the UI shows nothing for it.
const STOPPED: &str = "Stopped.";

/// Sends a user message (or a stage direction / narration) and streams the reply.
#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    chat_id: String,
    text: String,
    role: Option<Role>,
    channel: Channel<StreamEvent>,
) -> CmdResult<Message> {
    let role = role.unwrap_or(Role::User);
    let text = text.trim().to_string();
    if !text.is_empty() {
        state
            .store
            .lock()
            .unwrap()
            .add_message(&chat_id, role, &text)
            .map_err(err)?;
    }
    let p = prepare(&state, &chat_id, None).await?;
    let out = match stream_reply(&state, &p, &channel).await {
        Ok(r) => r,
        Err(e) => {
            let _ = channel.send(StreamEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    let reply = out.text;
    let msg = state
        .store
        .lock()
        .unwrap()
        .add_message(&chat_id, Role::Character, &reply)
        .map_err(err)?;
    let _ = channel.send(StreamEvent::Done {
        message: msg.clone(),
        truncated: out.truncated,
    });
    if p.character.consistency.summaries && p.dropped > p.summarized {
        spawn_summary(app.clone(), chat_id.clone(), &p);
    }
    if role == Role::User && settings(&state).auto_reflect {
        spawn_reflection(app, p, text, reply);
    }
    Ok(msg)
}

/// Writes a new version of a character message and makes it the shown one.
#[tauri::command]
pub async fn regenerate(
    state: State<'_, AppState>,
    message_id: String,
    channel: Channel<StreamEvent>,
) -> CmdResult<Message> {
    let (chat_id, index) = state
        .store
        .lock()
        .unwrap()
        .message_position(&message_id)
        .map_err(err)?;
    let p = prepare(&state, &chat_id, Some(index)).await?;
    let out = match stream_reply(&state, &p, &channel).await {
        Ok(r) => r,
        Err(e) => {
            let _ = channel.send(StreamEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    let msg = state
        .store
        .lock()
        .unwrap()
        .add_variant(&message_id, &out.text)
        .map_err(err)?;
    let _ = channel.send(StreamEvent::Done {
        message: msg.clone(),
        truncated: out.truncated,
    });
    Ok(msg)
}

/// Continues a character reply that was cut off, appending to the shown version.
#[tauri::command]
pub async fn continue_reply(
    state: State<'_, AppState>,
    message_id: String,
    channel: Channel<StreamEvent>,
) -> CmdResult<Message> {
    let (chat_id, index) = state
        .store
        .lock()
        .unwrap()
        .message_position(&message_id)
        .map_err(err)?;
    let mut p = prepare(&state, &chat_id, Some(index + 1)).await?;
    let current = state
        .store
        .lock()
        .unwrap()
        .get_message(&message_id)
        .map_err(err)?;
    let so_far = current.text().to_string();
    p.messages.push(ChatMessage::new(
        "system",
        "[Your last message was cut off. Continue it exactly where it stopped, without repeating anything.]",
    ));
    let out = match stream_reply(&state, &p, &channel).await {
        Ok(r) => r,
        Err(e) => {
            let _ = channel.send(StreamEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    let joiner = if so_far.ends_with(char::is_whitespace)
        || out.text.starts_with(['.', ',', '!', '?', ';', ':'])
    {
        ""
    } else {
        " "
    };
    let msg = state
        .store
        .lock()
        .unwrap()
        .edit_message(&message_id, &format!("{so_far}{joiner}{}", out.text))
        .map_err(err)?;
    let _ = channel.send(StreamEvent::Done {
        message: msg.clone(),
        truncated: out.truncated,
    });
    Ok(msg)
}

#[tauri::command]
pub fn stop_generation(state: State<AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

/// Streams a reply for an unsaved character, for the studio's live preview.
#[tauri::command]
pub async fn preview_reply(
    state: State<'_, AppState>,
    mut character: Character,
    history: Vec<Message>,
    channel: Channel<StreamEvent>,
) -> CmdResult<String> {
    if character.age < ember_core::character::MIN_CHARACTER_AGE {
        return Err("Set an adult age (18 or over) first.".into());
    }
    character.check_text_is_adult().map_err(err)?;
    let profile: UserProfile = state
        .store
        .lock()
        .unwrap()
        .get_setting("profile")
        .ok()
        .flatten()
        .unwrap_or_default();
    let engine = engine_for(&state, &character)?;
    fit_to_engine(&state, &engine, &mut character).await;
    let scenario = Scenario {
        setup: character.default_scenario.clone(),
        ..Default::default()
    };
    let built = context::build(&PromptInput {
        character: &character,
        user: &profile,
        scenario: &scenario,
        memories: &[],
        history: &history,
        now: Local::now(),
        last_seen: None,
        summary: None,
    });
    let p = Prepared {
        character,
        engine,
        messages: built.messages,
        dropped: 0,
        report: built.report,
        summarized: 0,
        user_message_id: None,
        user_name: String::new(),
    };
    let out = stream_reply(&state, &p, &channel).await?;
    Ok(out.text)
}

#[tauri::command]
pub async fn suggest_replies(
    state: State<'_, AppState>,
    chat_id: String,
) -> CmdResult<Vec<String>> {
    let p = prepare(&state, &chat_id, None).await?;
    let req = prompt::suggestions_request(&p.character, &p.messages);
    let mut s = p.character.model.clone();
    s.temperature = 0.8;
    s.max_tokens = 200;
    let text = engine::chat_once(&p.engine, &req, &s).await.map_err(err)?;
    let replies = prompt::extract_json(&text)
        .and_then(|v| v.get("replies").cloned())
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default();
    Ok(replies
        .into_iter()
        .filter(|r| !r.trim().is_empty())
        .take(3)
        .collect())
}

/// After a reply, asks the model how the character's feelings moved and what to remember.
fn spawn_reflection(app: AppHandle, p: Prepared, user_text: String, reply: String) {
    let Some(message_id) = p.user_message_id.clone() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        // The memories closest to this exchange, so the model can correct instead of duplicate.
        let known: Vec<Memory> = {
            let state = app.state::<AppState>();
            let store = state.store.lock().unwrap();
            let all = store.list_memories(&p.character.id).unwrap_or_default();
            let unpinned: Vec<&Memory> = all.iter().filter(|m| !m.pinned).collect();
            let names = [p.character.name.as_str(), p.user_name.as_str()];
            let query = Query::from_text(&format!("{user_text}\n{reply}"), &names);
            recall::related_memories(&unpinned, &query)
                .into_iter()
                .take(8)
                .cloned()
                .collect()
        };
        let req =
            prompt::reflection_request(&p.character, &p.user_name, &user_text, &reply, &known);
        let mut s = p.character.model.clone();
        s.temperature = 0.2;
        s.max_tokens = 350;
        let Ok(text) = engine::chat_once(&p.engine, &req, &s).await else {
            return;
        };
        let Some(mut r) =
            prompt::extract_json(&text).and_then(|v| serde_json::from_value::<Reflection>(v).ok())
        else {
            return;
        };
        r.drop_facts_about(&p.character.name, &p.user_name);
        let state = app.state::<AppState>();
        let applied =
            state
                .store
                .lock()
                .unwrap()
                .apply_reflection(&p.character.id, &message_id, &known, &r);
        if applied.is_err() {
            return;
        }
        let _ = app.emit("character-updated", p.character.id.clone());
    });
}

/// Folds the messages that fell out of the context into the chat's running summary, in as many
/// steps as it takes to fit each request into the context.
fn spawn_summary(app: AppHandle, chat_id: String, p: &Prepared) {
    let (character, engine) = (p.character.clone(), p.engine.clone());
    let (from, to, user_name) = (p.summarized, p.dropped, p.user_name.clone());
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let (mut previous, msgs) = {
            let store = state.store.lock().unwrap();
            let Ok(all) = store.list_messages(&chat_id) else {
                return;
            };
            let prev = store.get_summary(&chat_id).ok().flatten();
            // Another job got here first.
            if prev.as_ref().map_or(0, |(n, _)| *n) != from {
                return;
            }
            (
                prev.map(|(_, t)| t),
                all[from.min(all.len())..to.min(all.len())].to_vec(),
            )
        };
        let words = context::summary_words(&character.model);
        let mut s = character.model.clone();
        s.temperature = 0.3;
        s.max_tokens = words * 2;
        let mut done = from;
        for batch in context::summary_batches(&msgs, &character.model) {
            let req =
                prompt::summary_request(&character, previous.as_deref(), batch, &user_name, words);
            let Ok(text) = engine::chat_once(&engine, &req, &s).await else {
                return;
            };
            let text = text.trim();
            done += batch.len();
            let Some(last) = batch.last().filter(|_| !text.is_empty()) else {
                return;
            };
            let stored = state.store.lock().unwrap().fold_summary(
                &chat_id,
                previous.as_deref(),
                done,
                &last.id,
                text,
            );
            if !matches!(stored, Ok(true)) {
                return;
            }
            previous = Some(text.to_string());
        }
    });
}

#[tauri::command]
pub fn get_summary(state: State<AppState>, chat_id: String) -> CmdResult<Option<String>> {
    Ok(state
        .store
        .lock()
        .unwrap()
        .get_summary(&chat_id)
        .map_err(err)?
        .map(|(_, t)| t))
}

#[tauri::command]
pub fn set_summary(state: State<AppState>, chat_id: String, text: String) -> CmdResult<()> {
    let store = state.store.lock().unwrap();
    let upto = store
        .get_summary(&chat_id)
        .map_err(err)?
        .map(|(n, _)| n)
        .unwrap_or(0);
    store.set_summary(&chat_id, upto, &text).map_err(err)
}

// ---- memories ----

#[tauri::command]
pub fn list_memories(state: State<AppState>, character_id: String) -> CmdResult<Vec<Memory>> {
    state
        .store
        .lock()
        .unwrap()
        .list_memories(&character_id)
        .map_err(err)
}

/// Facts that stopped being true; kept so a wrong correction can be undone.
#[tauri::command]
pub fn list_past_memories(state: State<AppState>, character_id: String) -> CmdResult<Vec<Memory>> {
    state
        .store
        .lock()
        .unwrap()
        .list_past_memories(&character_id)
        .map_err(err)
}

#[tauri::command]
pub fn restore_memory(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().restore_memory(&id).map_err(err)
}

/// What went into the prompt for the latest message of a chat.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatContext {
    #[serde(flatten)]
    report: ContextReport,
    /// The context size set in the studio, and the one the engine really loaded, if it says.
    set_window: u32,
    loaded_window: Option<u32>,
    engine_name: String,
}

#[tauri::command]
pub async fn context_report(
    state: State<'_, AppState>,
    chat_id: String,
) -> CmdResult<Option<ChatContext>> {
    // Up to the newest user message, which is what the shown reply was written from.
    let (end, set_window) = {
        let store = state.store.lock().unwrap();
        let chat = store.get_chat(&chat_id).map_err(err)?;
        let c = store.get_character(&chat.character_id).map_err(err)?;
        let msgs = store.list_messages(&chat_id).map_err(err)?;
        (
            msgs.iter().rposition(|m| m.role == Role::User),
            c.model.context_tokens,
        )
    };
    let Some(end) = end else {
        return Ok(None);
    };
    let p = prepare(&state, &chat_id, Some(end + 1)).await?;
    let loaded_window = loaded_context(&state, &p.engine, &p.character).await;
    Ok(Some(ChatContext {
        report: p.report,
        set_window,
        loaded_window,
        engine_name: p.engine.name,
    }))
}

#[tauri::command]
pub fn add_memory(
    state: State<AppState>,
    character_id: String,
    text: String,
    category: String,
    pinned: bool,
) -> CmdResult<Memory> {
    state
        .store
        .lock()
        .unwrap()
        .add_memory(&character_id, &text, &category, pinned)
        .map_err(err)
}

#[tauri::command]
pub fn update_memory(
    state: State<AppState>,
    id: String,
    text: String,
    category: String,
    pinned: bool,
) -> CmdResult<()> {
    state
        .store
        .lock()
        .unwrap()
        .update_memory(&id, &text, &category, pinned)
        .map_err(err)
}

// ---- training ----

/// Thumbs up (1), down (-1) or clear (0) on a character reply. A thumbs up also
/// keeps the exchange as an example of the voice the user likes.
#[tauri::command]
pub fn rate_message(
    state: State<AppState>,
    message_id: String,
    rating: i8,
    note: String,
) -> CmdResult<Character> {
    let store = state.store.lock().unwrap();
    let (chat_id, index) = store.message_position(&message_id).map_err(err)?;
    let chat = store.get_chat(&chat_id).map_err(err)?;
    let msgs = store.list_messages(&chat_id).map_err(err)?;
    let reply = msgs[index].text().to_string();
    // The version rated before (the user may have swiped since): its example goes too.
    let previous = store
        .list_feedback(&chat.character_id)
        .map_err(err)?
        .into_iter()
        .find(|f| f.message_id == message_id)
        .map(|f| f.reply);
    store
        .rate_message(&chat.character_id, &message_id, rating, &note, &reply)
        .map_err(err)?;
    let mut c = store.get_character(&chat.character_id).map_err(err)?;
    // Pair the reply with the user line right before it, if that is what prompted it.
    let user_line = index
        .checked_sub(1)
        .and_then(|i| msgs.get(i))
        .filter(|m| m.role == Role::User)
        .map(|m| m.text().to_string());
    let example = match user_line {
        Some(u) => format!("{{{{user}}}}: {u}\n{{{{char}}}}: {reply}"),
        None => format!("{{{{char}}}}: {reply}"),
    };
    let ends_with = |e: &String, r: &str| e.ends_with(&format!("{{{{char}}}}: {r}"));
    c.learned
        .liked_examples
        .retain(|e| !ends_with(e, &reply) && !previous.as_deref().is_some_and(|p| ends_with(e, p)));
    if rating > 0 {
        c.learned.liked_examples.insert(0, example);
        c.learned.liked_examples.truncate(8);
    }
    store.save_character(c).map_err(err)
}

#[tauri::command]
pub fn list_feedback(state: State<AppState>, character_id: String) -> CmdResult<Vec<Feedback>> {
    state
        .store
        .lock()
        .unwrap()
        .list_feedback(&character_id)
        .map_err(err)
}

/// Condenses all ratings and notes into style rules the character follows.
#[tauri::command]
pub async fn learn_style(state: State<'_, AppState>, character_id: String) -> CmdResult<Character> {
    let (c, feedback) = {
        let store = state.store.lock().unwrap();
        (
            store.get_character(&character_id).map_err(err)?,
            store.list_feedback(&character_id).map_err(err)?,
        )
    };
    if feedback.is_empty() {
        return Err(
            "Rate a few replies first (thumbs up or down, with a note if you like).".into(),
        );
    }
    let engine = engine_for(&state, &c)?;
    let mut s = c.model.clone();
    s.temperature = 0.3;
    s.max_tokens = 600;
    let notes = engine::chat_once(&engine, &prompt::learn_request(&c, &feedback), &s)
        .await
        .map_err(err)?;
    let store = state.store.lock().unwrap();
    let mut c = store.get_character(&character_id).map_err(err)?;
    c.learned.style_notes = notes.trim().to_string();
    store.save_character(c).map_err(err)
}

/// Exports liked conversations as JSONL chat samples, for fine-tuning a local
/// model (mlx-lm LoRA, Unsloth, Axolotl all read this format).
#[tauri::command]
pub fn export_training_data(state: State<AppState>, character_id: String) -> CmdResult<String> {
    let store = state.store.lock().unwrap();
    let c = store.get_character(&character_id).map_err(err)?;
    // The reply the user actually liked, as it was when rated (not a later swipe).
    let liked: std::collections::HashMap<String, String> = store
        .list_feedback(&character_id)
        .map_err(err)?
        .into_iter()
        .filter(|f| f.rating > 0 && !f.reply.trim().is_empty())
        .map(|f| (f.message_id, f.reply))
        .collect();
    let disliked: std::collections::HashSet<String> = store
        .list_feedback(&character_id)
        .map_err(err)?
        .into_iter()
        .filter(|f| f.rating < 0)
        .map(|f| f.message_id)
        .collect();
    if liked.is_empty() {
        return Err(
            "No liked replies yet. Give a thumbs up to replies you want the model to learn from."
                .into(),
        );
    }
    // Training samples must not contain their own answers (liked examples), the user's private
    // profile, or live relationship numbers.
    let mut sheet = c.clone();
    sheet.learned.liked_examples.clear();
    sheet.consistency.reminder = String::new();
    sheet.consistency.auto_reminder = false;
    sheet.relationship.affection = 50;
    sheet.relationship.trust = 50;
    let anon = UserProfile {
        name: "User".into(),
        ..Default::default()
    };
    let mut out = String::new();
    for chat in store.list_chats(&character_id).map_err(err)? {
        let msgs = store.list_messages(&chat.id).map_err(err)?;
        for (i, m) in msgs.iter().enumerate() {
            let Some(reply) = liked.get(&m.id) else {
                continue;
            };
            let start = i.saturating_sub(20);
            // Disliked replies are not shown to the model as good context.
            let context: Vec<Message> = msgs[start..i]
                .iter()
                .filter(|x| !disliked.contains(&x.id))
                .cloned()
                .collect();
            let input = PromptInput {
                character: &sheet,
                user: &anon,
                scenario: &chat.scenario,
                memories: &[],
                history: &context,
                now: Local::now(),
                last_seen: None,
                summary: None,
            };
            let built = context::build(&input).messages;
            let mut sample = engine::to_openai_messages(&built);
            sample.push(serde_json::json!({ "role": "assistant", "content": reply }));
            out.push_str(
                &serde_json::to_string(&serde_json::json!({ "messages": sample })).map_err(err)?,
            );
            out.push('\n');
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn delete_memory(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_memory(&id).map_err(err)
}
