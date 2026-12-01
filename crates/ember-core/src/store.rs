//! SQLite storage for characters, chats, messages, memories and settings.

use std::path::Path;

use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use crate::character::Character;
use crate::chat::{Chat, Memory, Message, Role, Scenario};
use crate::error::{Error, Result};

pub struct Store {
    conn: Connection,
}

fn now() -> String {
    Local::now().to_rfc3339()
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS characters (
    id TEXT PRIMARY KEY,
    data TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS chats (
    id TEXT PRIMARY KEY,
    character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    scenario TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL,
    variants TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS messages_chat ON messages(chat_id, seq);
CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    // ---- settings ----

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?;
        Ok(match raw {
            Some(r) => Some(serde_json::from_str(&r)?),
            None => None,
        })
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    // ---- characters ----

    pub fn list_characters(&self) -> Result<Vec<Character>> {
        let mut st = self.conn.prepare("SELECT data FROM characters ORDER BY updated_at DESC")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for raw in rows {
            out.push(serde_json::from_str(&raw?)?);
        }
        Ok(out)
    }

    pub fn get_character(&self, id: &str) -> Result<Character> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT data FROM characters WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let raw = raw.ok_or_else(|| Error::NotFound(format!("character {id}")))?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Validates and saves; assigns an id and timestamps on first save.
    pub fn save_character(&self, mut c: Character) -> Result<Character> {
        c.validate()?;
        let ts = now();
        if c.id.is_empty() {
            c.id = new_id();
            c.created_at = ts.clone();
        }
        c.updated_at = ts.clone();
        self.conn.execute(
            "INSERT INTO characters(id, data, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
            params![c.id, serde_json::to_string(&c)?, ts],
        )?;
        Ok(c)
    }

    pub fn delete_character(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM characters WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- chats ----

    fn row_to_chat(r: &rusqlite::Row) -> rusqlite::Result<(Chat, String)> {
        let scenario: String = r.get(3)?;
        Ok((
            Chat {
                id: r.get(0)?,
                character_id: r.get(1)?,
                title: r.get(2)?,
                scenario: Scenario::default(),
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            },
            scenario,
        ))
    }

    pub fn list_chats(&self, character_id: &str) -> Result<Vec<Chat>> {
        let mut st = self.conn.prepare(
            "SELECT id, character_id, title, scenario, created_at, updated_at FROM chats
             WHERE character_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = st.query_map([character_id], Self::row_to_chat)?;
        let mut out = Vec::new();
        for row in rows {
            let (mut chat, sc) = row?;
            chat.scenario = serde_json::from_str(&sc)?;
            out.push(chat);
        }
        Ok(out)
    }

    pub fn get_chat(&self, id: &str) -> Result<Chat> {
        let row = self
            .conn
            .query_row(
                "SELECT id, character_id, title, scenario, created_at, updated_at FROM chats WHERE id = ?1",
                [id],
                Self::row_to_chat,
            )
            .optional()?;
        let (mut chat, sc) = row.ok_or_else(|| Error::NotFound(format!("chat {id}")))?;
        chat.scenario = serde_json::from_str(&sc)?;
        Ok(chat)
    }

    pub fn create_chat(&self, character_id: &str, title: &str, scenario: &Scenario) -> Result<Chat> {
        let ts = now();
        let chat = Chat {
            id: new_id(),
            character_id: character_id.into(),
            title: title.into(),
            scenario: scenario.clone(),
            created_at: ts.clone(),
            updated_at: ts,
        };
        self.conn.execute(
            "INSERT INTO chats(id, character_id, title, scenario, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![chat.id, chat.character_id, chat.title, serde_json::to_string(&chat.scenario)?, chat.created_at, chat.updated_at],
        )?;
        Ok(chat)
    }

    pub fn update_chat(&self, id: &str, title: &str, scenario: &Scenario) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET title = ?2, scenario = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, title, serde_json::to_string(scenario)?, now()],
        )?;
        Ok(())
    }

    pub fn delete_chat(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM chats WHERE id = ?1", [id])?;
        Ok(())
    }

    fn touch_chat(&self, id: &str) -> Result<()> {
        self.conn.execute("UPDATE chats SET updated_at = ?2 WHERE id = ?1", params![id, now()])?;
        Ok(())
    }

    // ---- messages ----

    pub fn list_messages(&self, chat_id: &str) -> Result<Vec<Message>> {
        let mut st = self.conn.prepare(
            "SELECT id, chat_id, role, variants, active, created_at FROM messages WHERE chat_id = ?1 ORDER BY seq",
        )?;
        let rows = st.query_map([chat_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, chat_id, role, variants, active, created_at) = row?;
            out.push(Message {
                id,
                chat_id,
                role: Role::parse(&role),
                variants: serde_json::from_str(&variants)?,
                active: active.max(0) as usize,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn add_message(&self, chat_id: &str, role: Role, text: &str) -> Result<Message> {
        let seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE chat_id = ?1",
            [chat_id],
            |r| r.get(0),
        )?;
        let m = Message {
            id: new_id(),
            chat_id: chat_id.into(),
            role,
            variants: vec![text.into()],
            active: 0,
            created_at: now(),
        };
        self.conn.execute(
            "INSERT INTO messages(id, chat_id, seq, role, variants, active, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![m.id, chat_id, seq, role.as_str(), serde_json::to_string(&m.variants)?, m.created_at],
        )?;
        self.touch_chat(chat_id)?;
        Ok(m)
    }

    fn get_message(&self, id: &str) -> Result<Message> {
        let chat_id: String = self
            .conn
            .query_row("SELECT chat_id FROM messages WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        self.list_messages(&chat_id)?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| Error::NotFound(format!("message {id}")))
    }

    /// The chat a message belongs to and its index in that chat.
    pub fn message_position(&self, id: &str) -> Result<(String, usize)> {
        let chat_id: String = self
            .conn
            .query_row("SELECT chat_id FROM messages WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        let index = self
            .list_messages(&chat_id)?
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        Ok((chat_id, index))
    }

    fn write_variants(&self, m: &Message) -> Result<()> {
        self.conn.execute(
            "UPDATE messages SET variants = ?2, active = ?3 WHERE id = ?1",
            params![m.id, serde_json::to_string(&m.variants)?, m.active as i64],
        )?;
        Ok(())
    }

    /// Replaces the text of the shown variant.
    pub fn edit_message(&self, id: &str, text: &str) -> Result<Message> {
        let mut m = self.get_message(id)?;
        if let Some(v) = m.variants.get_mut(m.active) {
            *v = text.into();
        }
        self.write_variants(&m)?;
        Ok(m)
    }

    /// Adds a new variant (a regenerate) and makes it the shown one.
    pub fn add_variant(&self, id: &str, text: &str) -> Result<Message> {
        let mut m = self.get_message(id)?;
        m.variants.push(text.into());
        m.active = m.variants.len() - 1;
        self.write_variants(&m)?;
        Ok(m)
    }

    pub fn set_active_variant(&self, id: &str, active: usize) -> Result<Message> {
        let mut m = self.get_message(id)?;
        if active < m.variants.len() {
            m.active = active;
            self.write_variants(&m)?;
        }
        Ok(m)
    }

    pub fn delete_message(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM messages WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Deletes this message and everything after it (rewind).
    pub fn rewind_to(&self, id: &str) -> Result<()> {
        let (chat_id, seq): (String, i64) = self
            .conn
            .query_row("SELECT chat_id, seq FROM messages WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        self.conn.execute("DELETE FROM messages WHERE chat_id = ?1 AND seq >= ?2", params![chat_id, seq])?;
        Ok(())
    }

    /// Copies a chat up to and including `message_id` into a new chat (branch).
    pub fn branch_chat(&self, message_id: &str) -> Result<Chat> {
        let msg = self.get_message(message_id)?;
        let src = self.get_chat(&msg.chat_id)?;
        let chat = self.create_chat(&src.character_id, &format!("{} (branch)", src.title), &src.scenario)?;
        for m in self.list_messages(&src.id)? {
            let copy = self.add_message(&chat.id, m.role, "")?;
            let mut copy = copy;
            copy.variants = m.variants.clone();
            copy.active = m.active;
            self.write_variants(&copy)?;
            if m.id == message_id {
                break;
            }
        }
        Ok(chat)
    }

    /// When the user last wrote to this character, across all chats.
    pub fn last_user_message_at(&self, character_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT MAX(m.created_at) FROM messages m JOIN chats c ON c.id = m.chat_id
                 WHERE c.character_id = ?1 AND m.role = 'user'",
                [character_id],
                |r| r.get::<_, Option<String>>(0),
            )?)
    }

    // ---- memories ----

    pub fn list_memories(&self, character_id: &str) -> Result<Vec<Memory>> {
        let mut st = self.conn.prepare(
            "SELECT id, character_id, text, pinned, created_at FROM memories WHERE character_id = ?1
             ORDER BY pinned DESC, created_at DESC",
        )?;
        let rows = st.query_map([character_id], |r| {
            Ok(Memory {
                id: r.get(0)?,
                character_id: r.get(1)?,
                text: r.get(2)?,
                pinned: r.get::<_, i64>(3)? != 0,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_memory(&self, character_id: &str, text: &str, pinned: bool) -> Result<Memory> {
        let m = Memory {
            id: new_id(),
            character_id: character_id.into(),
            text: text.trim().into(),
            pinned,
            created_at: now(),
        };
        self.conn.execute(
            "INSERT INTO memories(id, character_id, text, pinned, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![m.id, m.character_id, m.text, m.pinned as i64, m.created_at],
        )?;
        Ok(m)
    }

    pub fn update_memory(&self, id: &str, text: &str, pinned: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET text = ?2, pinned = ?3 WHERE id = ?1",
            params![id, text.trim(), pinned as i64],
        )?;
        Ok(())
    }

    pub fn delete_memory(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM memories WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mia(store: &Store) -> Character {
        store
            .save_character(Character { name: "Mia".into(), age: 27, ..Default::default() })
            .unwrap()
    }

    #[test]
    fn refuses_minor() {
        let s = Store::in_memory().unwrap();
        assert!(s.save_character(Character { name: "X".into(), age: 12, ..Default::default() }).is_err());
    }

    #[test]
    fn chat_flow() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "First date", &Scenario::default()).unwrap();
        s.add_message(&chat.id, Role::User, "hi").unwrap();
        let reply = s.add_message(&chat.id, Role::Character, "hey you").unwrap();
        let reply = s.add_variant(&reply.id, "hello there").unwrap();
        assert_eq!(reply.text(), "hello there");
        let reply = s.set_active_variant(&reply.id, 0).unwrap();
        assert_eq!(reply.text(), "hey you");
        let branch = s.branch_chat(&reply.id).unwrap();
        assert_eq!(s.list_messages(&branch.id).unwrap().len(), 2);
        s.rewind_to(&reply.id).unwrap();
        assert_eq!(s.list_messages(&chat.id).unwrap().len(), 1);
        assert!(s.last_user_message_at(&c.id).unwrap().is_some());
    }

    #[test]
    fn memories_and_settings() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        s.add_memory(&c.id, "User has a dog named Pixel", false).unwrap();
        s.add_memory(&c.id, "Anniversary is June 3", true).unwrap();
        let m = s.list_memories(&c.id).unwrap();
        assert!(m[0].pinned);
        s.set_setting("k", &vec![1, 2]).unwrap();
        assert_eq!(s.get_setting::<Vec<i32>>("k").unwrap(), Some(vec![1, 2]));
        s.delete_character(&c.id).unwrap();
        assert!(s.list_memories(&c.id).unwrap().is_empty());
    }
}
