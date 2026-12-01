use std::sync::atomic::Ordering;

use chrono::{DateTime, Local};
use ember_core::card::{self, Imported};
use ember_core::character::Character;
use ember_core::chat::{Chat, Memory, Message, Role, Scenario, UserProfile};
use ember_core::engine::{self, EngineConfig};
use ember_core::prompt::{self, ChatMessage, PromptInput, Reflection};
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
    Token { text: String },
    Done { message: Message },
    Error { message: String },
}

// ---- settings ----

fn settings(state: &AppState) -> AppSettings {
    state.store.lock().unwrap().get_setting("app").ok().flatten().unwrap_or_default()
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> AppSettings {
    settings(&state)
}

#[tauri::command]
pub fn save_settings(state: State<AppState>, value: AppSettings) -> CmdResult<()> {
    state.store.lock().unwrap().set_setting("app", &value).map_err(err)
}

#[tauri::command]
pub fn get_profile(state: State<AppState>) -> UserProfile {
    state.store.lock().unwrap().get_setting("profile").ok().flatten().unwrap_or_default()
}

#[tauri::command]
pub fn save_profile(state: State<AppState>, value: UserProfile) -> CmdResult<()> {
    state.store.lock().unwrap().set_setting("profile", &value).map_err(err)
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
pub fn save_engines(state: State<AppState>, value: Vec<EngineConfig>) -> CmdResult<()> {
    state.store.lock().unwrap().set_setting("engines", &value).map_err(err)
}

#[tauri::command]
pub async fn engine_models(value: EngineConfig) -> CmdResult<Vec<String>> {
    engine::list_models(&value).await.map_err(err)
}

fn engine_for(state: &AppState, c: &Character) -> CmdResult<EngineConfig> {
    let all = engines(state);
    let wanted = if c.model.engine_id.is_empty() { settings(state).default_engine_id } else { c.model.engine_id.clone() };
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

#[tauri::command]
pub fn new_character() -> Character {
    Character::default()
}

#[tauri::command]
pub fn save_character(state: State<AppState>, value: Character) -> CmdResult<Character> {
    state.store.lock().unwrap().save_character(value).map_err(err)
}

#[tauri::command]
pub fn delete_character(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_character(&id).map_err(err)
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
pub fn import_card(state: State<AppState>, bytes: Vec<u8>, avatar: Option<String>) -> CmdResult<ImportResult> {
    let Imported { mut character, needs_age } = card::import_bytes(&bytes).map_err(err)?;
    if character.avatar.is_none() {
        character.avatar = avatar;
    }
    if needs_age {
        return Ok(ImportResult { character, needs_age });
    }
    let saved = state.store.lock().unwrap().save_character(character).map_err(err)?;
    Ok(ImportResult { character: saved, needs_age: false })
}

#[tauri::command]
pub fn export_card(state: State<AppState>, id: String) -> CmdResult<String> {
    let c = state.store.lock().unwrap().get_character(&id).map_err(err)?;
    serde_json::to_string_pretty(&card::export_v2(&c)).map_err(err)
}

// ---- chats ----

#[tauri::command]
pub fn list_chats(state: State<AppState>, character_id: String) -> CmdResult<Vec<Chat>> {
    state.store.lock().unwrap().list_chats(&character_id).map_err(err)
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
    let profile: UserProfile = store.get_setting("profile").ok().flatten().unwrap_or_default();
    let chat = store.create_chat(&character_id, &title, &scenario).map_err(err)?;
    if let Some(text) = c.greetings.get(greeting.unwrap_or(0)) {
        let user = if profile.name.is_empty() { "you" } else { profile.name.as_str() };
        let text = text.replace("{{char}}", &c.name).replace("{{user}}", user);
        store.add_message(&chat.id, Role::Character, &text).map_err(err)?;
    }
    Ok(chat)
}

#[tauri::command]
pub fn update_chat(state: State<AppState>, id: String, title: String, scenario: Scenario) -> CmdResult<()> {
    state.store.lock().unwrap().update_chat(&id, &title, &scenario).map_err(err)
}

#[tauri::command]
pub fn delete_chat(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_chat(&id).map_err(err)
}

#[tauri::command]
pub fn list_messages(state: State<AppState>, chat_id: String) -> CmdResult<Vec<Message>> {
    state.store.lock().unwrap().list_messages(&chat_id).map_err(err)
}

#[tauri::command]
pub fn edit_message(state: State<AppState>, id: String, text: String) -> CmdResult<Message> {
    state.store.lock().unwrap().edit_message(&id, &text).map_err(err)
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
    state.store.lock().unwrap().branch_chat(&message_id).map_err(err)
}

#[tauri::command]
pub fn set_active_variant(state: State<AppState>, id: String, active: usize) -> CmdResult<Message> {
    state.store.lock().unwrap().set_active_variant(&id, active).map_err(err)
}

// ---- generation ----

struct Prepared {
    character: Character,
    engine: EngineConfig,
    messages: Vec<ChatMessage>,
}

/// Gathers everything for a reply while holding the lock, then releases it.
fn prepare(state: &AppState, chat_id: &str, history_end: Option<usize>) -> CmdResult<Prepared> {
    let store = state.store.lock().unwrap();
    let chat = store.get_chat(chat_id).map_err(err)?;
    let character = store.get_character(&chat.character_id).map_err(err)?;
    let profile: UserProfile = store.get_setting("profile").ok().flatten().unwrap_or_default();
    let mut history = store.list_messages(chat_id).map_err(err)?;
    if let Some(end) = history_end {
        history.truncate(end);
    }
    let memories = store.list_memories(&character.id).map_err(err)?;
    let last_seen = store
        .last_user_message_at(&character.id)
        .ok()
        .flatten()
        .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
        .map(|t| t.with_timezone(&Local));
    drop(store);

    let scenario = if chat.scenario.is_empty() && !character.default_scenario.is_empty() {
        Scenario { setup: character.default_scenario.clone(), ..Default::default() }
    } else {
        chat.scenario.clone()
    };
    // Keep the prompt focused: pinned memories plus the 30 most recent.
    let memories: Vec<Memory> = memories.into_iter().take(30).collect();
    let engine = engine_for(state, &character)?;
    let messages = prompt::build_messages(&PromptInput {
        character: &character,
        user: &profile,
        scenario: &scenario,
        memories: &memories,
        history: &history,
        now: Local::now(),
        last_seen,
    });
    Ok(Prepared { character, engine, messages })
}

async fn stream_reply(state: &AppState, p: &Prepared, channel: &Channel<StreamEvent>) -> CmdResult<String> {
    state.cancel.store(false, Ordering::SeqCst);
    let text = engine::chat_stream(
        &p.engine,
        &p.messages,
        &p.character.model,
        |t| {
            let _ = channel.send(StreamEvent::Token { text: t.to_string() });
        },
        || state.cancel.load(Ordering::SeqCst),
    )
    .await
    .map_err(err)?;
    if text.is_empty() {
        return Err("The model returned an empty reply. Try regenerating or check the engine.".into());
    }
    Ok(text)
}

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
        state.store.lock().unwrap().add_message(&chat_id, role, &text).map_err(err)?;
    }
    let p = prepare(&state, &chat_id, None)?;
    let reply = match stream_reply(&state, &p, &channel).await {
        Ok(r) => r,
        Err(e) => {
            let _ = channel.send(StreamEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    let msg = state.store.lock().unwrap().add_message(&chat_id, Role::Character, &reply).map_err(err)?;
    let _ = channel.send(StreamEvent::Done { message: msg.clone() });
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
    let (chat_id, index) = state.store.lock().unwrap().message_position(&message_id).map_err(err)?;
    let p = prepare(&state, &chat_id, Some(index))?;
    let reply = match stream_reply(&state, &p, &channel).await {
        Ok(r) => r,
        Err(e) => {
            let _ = channel.send(StreamEvent::Error { message: e.clone() });
            return Err(e);
        }
    };
    let msg = state.store.lock().unwrap().add_variant(&message_id, &reply).map_err(err)?;
    let _ = channel.send(StreamEvent::Done { message: msg.clone() });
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
    character: Character,
    history: Vec<Message>,
    channel: Channel<StreamEvent>,
) -> CmdResult<String> {
    if character.age < ember_core::character::MIN_CHARACTER_AGE {
        return Err("Set an adult age (18 or over) first.".into());
    }
    let profile: UserProfile = state.store.lock().unwrap().get_setting("profile").ok().flatten().unwrap_or_default();
    let engine = engine_for(&state, &character)?;
    let scenario = Scenario { setup: character.default_scenario.clone(), ..Default::default() };
    let messages = prompt::build_messages(&PromptInput {
        character: &character,
        user: &profile,
        scenario: &scenario,
        memories: &[],
        history: &history,
        now: Local::now(),
        last_seen: None,
    });
    let p = Prepared { character, engine, messages };
    let text = stream_reply(&state, &p, &channel).await?;
    Ok(text)
}

#[tauri::command]
pub async fn suggest_replies(state: State<'_, AppState>, chat_id: String) -> CmdResult<Vec<String>> {
    let p = prepare(&state, &chat_id, None)?;
    let req = prompt::suggestions_request(&p.character, &p.messages);
    let mut s = p.character.model.clone();
    s.temperature = 0.8;
    s.max_tokens = 200;
    let text = engine::chat_once(&p.engine, &req, &s).await.map_err(err)?;
    let replies = prompt::extract_json(&text)
        .and_then(|v| v.get("replies").cloned())
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
        .unwrap_or_default();
    Ok(replies.into_iter().filter(|r| !r.trim().is_empty()).take(3).collect())
}

/// After a reply, asks the model how the character's feelings moved and what to remember.
fn spawn_reflection(app: AppHandle, p: Prepared, user_text: String, reply: String) {
    tauri::async_runtime::spawn(async move {
        let req = prompt::reflection_request(&p.character, &user_text, &reply);
        let mut s = p.character.model.clone();
        s.temperature = 0.2;
        s.max_tokens = 250;
        let Ok(text) = engine::chat_once(&p.engine, &req, &s).await else { return };
        let Some(r) = prompt::extract_json(&text).and_then(|v| serde_json::from_value::<Reflection>(v).ok())
        else {
            return;
        };
        let state = app.state::<AppState>();
        let store = state.store.lock().unwrap();
        let Ok(mut c) = store.get_character(&p.character.id) else { return };
        let step = |old: u8, new: Option<i64>| -> u8 {
            match new {
                Some(n) => (n.clamp(old as i64 - 5, old as i64 + 5)).clamp(0, 100) as u8,
                None => old,
            }
        };
        c.relationship.affection = step(c.relationship.affection, r.affection);
        c.relationship.trust = step(c.relationship.trust, r.trust);
        if let Some(m) = r.mood.filter(|m| !m.trim().is_empty() && m.len() < 40) {
            c.relationship.mood = m.trim().to_lowercase();
        }
        let _ = store.save_character(c.clone());
        let existing: Vec<String> = store
            .list_memories(&c.id)
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.text.to_lowercase())
            .collect();
        for m in r.memories.iter().map(|m| m.trim()).filter(|m| m.len() > 3).take(3) {
            if !existing.contains(&m.to_lowercase()) {
                let _ = store.add_memory(&c.id, m, false);
            }
        }
        drop(store);
        let _ = app.emit("character-updated", c.id.clone());
    });
}

// ---- memories ----

#[tauri::command]
pub fn list_memories(state: State<AppState>, character_id: String) -> CmdResult<Vec<Memory>> {
    state.store.lock().unwrap().list_memories(&character_id).map_err(err)
}

#[tauri::command]
pub fn add_memory(state: State<AppState>, character_id: String, text: String, pinned: bool) -> CmdResult<Memory> {
    state.store.lock().unwrap().add_memory(&character_id, &text, pinned).map_err(err)
}

#[tauri::command]
pub fn update_memory(state: State<AppState>, id: String, text: String, pinned: bool) -> CmdResult<()> {
    state.store.lock().unwrap().update_memory(&id, &text, pinned).map_err(err)
}

#[tauri::command]
pub fn delete_memory(state: State<AppState>, id: String) -> CmdResult<()> {
    state.store.lock().unwrap().delete_memory(&id).map_err(err)
}
