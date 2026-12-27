//! SQLite storage for characters, chats, messages, memories, feedback and settings.
//!
//! When the vault is on, every private field (character sheets, chat titles and
//! scenes, messages, memories, summaries, feedback, the user profile and engine
//! keys) is sealed with the vault key before it touches the disk. Only ids,
//! timestamps, roles and a few flags stay readable.

use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use crate::character::Character;
use crate::chat::{Chat, Feedback, Memory, Message, Role, Scenario};
use crate::error::{Error, Result};
use crate::prompt::Reflection;
use crate::recall;
use crate::vault::{self, VaultKey};

mod data;
mod ratings;

pub use ratings::RatedInChat;

pub struct Store {
    conn: Connection,
    key: Option<VaultKey>,
    vault_enabled: bool,
    /// The database is from an older version and couldn't be updated yet; see `finish_update`.
    update_pending: Cell<bool>,
}

fn now() -> String {
    Local::now().to_rfc3339()
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Settings keys that stay readable while the vault is locked.
const PLAIN_SETTINGS: &[&str] = &["app"];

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
    category TEXT NOT NULL DEFAULT '',
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    source_message_id TEXT,
    retired_at TEXT,
    retired_by TEXT
);
CREATE TABLE IF NOT EXISTS summaries (
    chat_id TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    upto INTEGER NOT NULL,
    text TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS feedback (
    id TEXT PRIMARY KEY,
    character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL,
    rating INTEGER NOT NULL,
    note TEXT NOT NULL,
    reply TEXT NOT NULL,
    created_at TEXT NOT NULL,
    chat_id TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS feedback_message ON feedback(message_id);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS vault (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    salt BLOB NOT NULL,
    check_value TEXT NOT NULL
);
"#;

/// Columns added after the first release, as (table, column, type).
const ADDED_COLUMNS: &[(&str, &str, &str)] = &[
    ("memories", "source_message_id", "TEXT"),
    ("memories", "retired_at", "TEXT"),
    ("memories", "retired_by", "TEXT"),
];
const SCHEMA_VERSION: i64 = 1;

/// The columns an older database still lacks.
fn missing_columns(
    conn: &Connection,
) -> Result<Vec<&'static (&'static str, &'static str, &'static str)>> {
    let mut missing = Vec::new();
    for added in ADDED_COLUMNS {
        let known: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1, 'main') WHERE name = ?2",
            [added.0, added.1],
            |r| r.get(0),
        )?;
        if known == 0 {
            missing.push(added);
        }
    }
    Ok(missing)
}

/// Brings a database made by an older version up to date. Safe to run on every start, and
/// writes nothing when there is nothing to do.
fn migrate(conn: &Connection) -> Result<()> {
    let version = || conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    if missing_columns(conn)?.is_empty() && version()? >= SCHEMA_VERSION {
        return Ok(());
    }
    // Takes the write lock before looking again: another Ember may be doing the same.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    for (table, column, kind) in missing_columns(conn)? {
        conn.execute_batch(&format!(
            "ALTER TABLE main.{table} ADD COLUMN {column} {kind};"
        ))?;
    }
    if version()? < SCHEMA_VERSION {
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    }
    tx.commit()?;
    Ok(())
}

/// Lets an older database that can't be updated right now (locked by another program, read-only,
/// disk full) be read as it is: a temporary view stands in front of `memories` with the new
/// columns empty. Nothing is written to the file.
fn read_as_is(conn: &Connection) -> Result<()> {
    let empty: String = missing_columns(conn)?
        .iter()
        .map(|(_, column, _)| format!(", NULL AS {column}"))
        .collect();
    conn.execute_batch(&format!(
        "PRAGMA temp_store = MEMORY;
         CREATE TEMP VIEW memories AS SELECT *{empty} FROM main.memories;"
    ))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub enabled: bool,
    pub unlocked: bool,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL;")?;
        Self::init(conn)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA secure_delete = ON;")?;
        conn.execute_batch(SCHEMA)?;
        // An update that can't be made now must not keep anyone out of their chats: it is made
        // before the next change to a memory instead (`finish_update`).
        conn.busy_timeout(Duration::from_secs(1))?;
        let updated = migrate(&conn);
        conn.busy_timeout(Duration::from_secs(5))?;
        let update_pending = updated.is_err() && !missing_columns(&conn)?.is_empty();
        if update_pending {
            read_as_is(&conn)?;
        }
        let vault_enabled: bool =
            conn.query_row("SELECT COUNT(*) FROM vault", [], |r| r.get::<_, i64>(0))? > 0;
        Ok(Self {
            conn,
            key: None,
            vault_enabled,
            update_pending: Cell::new(update_pending),
        })
    }

    /// Makes the update that wasn't possible when the database was opened. Needed before
    /// anything that writes to `memories`, and must run outside a transaction.
    fn finish_update(&self) -> Result<()> {
        if self.update_pending.get() {
            migrate(&self.conn)?;
            self.conn
                .execute_batch("DROP VIEW IF EXISTS temp.memories;")?;
            self.update_pending.set(false);
        }
        Ok(())
    }

    // ---- vault ----

    pub fn vault_status(&self) -> VaultStatus {
        VaultStatus {
            enabled: self.vault_enabled,
            unlocked: !self.vault_enabled || self.key.is_some(),
        }
    }

    fn ensure_open(&self) -> Result<()> {
        if self.vault_enabled && self.key.is_none() {
            return Err(Error::Locked("The vault is locked.".into()));
        }
        Ok(())
    }

    pub fn unlock(&mut self, passphrase: &str) -> Result<()> {
        let (salt, check): (Vec<u8>, String) = self
            .conn
            .query_row(
                "SELECT salt, check_value FROM vault WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| Error::Invalid("The vault is not turned on.".into()))?;
        let key = vault::derive(passphrase, &salt)?;
        if !vault::verify(&key, &check) {
            return Err(Error::Locked("Wrong passphrase.".into()));
        }
        self.key = Some(key);
        Ok(())
    }

    /// Forgets the key; private data can't be read until the next unlock.
    pub fn lock(&mut self) {
        if self.vault_enabled {
            self.key = None;
        }
    }

    /// Turns the vault on (or changes the passphrase) and re-seals everything.
    pub fn set_passphrase(&mut self, current: Option<&str>, new_pass: &str) -> Result<()> {
        if self.vault_enabled {
            self.unlock(current.unwrap_or(""))?;
        }
        let salt = vault::new_salt();
        let key = vault::derive(new_pass, &salt)?;
        let check = vault::check_value(&key);
        self.reseal(Some(key.clone()), Some((salt, check)))?;
        self.vault_enabled = true;
        self.key = Some(key);
        Ok(())
    }

    /// Turns the vault off: everything is written back readable.
    pub fn disable_vault(&mut self, passphrase: &str) -> Result<()> {
        self.unlock(passphrase)?;
        self.reseal(None, None)?;
        self.vault_enabled = false;
        self.key = None;
        Ok(())
    }

    /// Rewrites every private column with `new_key` (or readable when `None`), in one transaction.
    /// The vault row (salt + check value) is written in the SAME transaction, so a crash
    /// or error leaves either the old key and old data, or the new key and new data.
    fn reseal(
        &mut self,
        new_key: Option<VaultKey>,
        vault_row: Option<(Vec<u8>, String)>,
    ) -> Result<()> {
        // (table, key column, private columns)
        const COLS: &[(&str, &str, &[&str])] = &[
            ("characters", "id", &["data"]),
            ("chats", "id", &["title", "scenario"]),
            ("messages", "id", &["variants"]),
            ("memories", "id", &["text"]),
            ("summaries", "chat_id", &["text"]),
            ("feedback", "id", &["note", "reply"]),
            ("settings", "key", &["value"]),
        ];
        self.finish_update()?;
        let tx = self.conn.transaction()?;
        for (table, idcol, cols) in COLS {
            let select = format!("SELECT {idcol}, {} FROM {table}", cols.join(", "));
            let rows: Vec<Vec<String>> = {
                let mut st = tx.prepare(&select)?;
                let n = cols.len() + 1;
                let rows = st.query_map([], |r| (0..n).map(|i| r.get::<_, String>(i)).collect())?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for row in rows {
                if *table == "settings" && PLAIN_SETTINGS.contains(&row[0].as_str()) {
                    continue;
                }
                let mut values = Vec::new();
                for v in &row[1..] {
                    let plain = if vault::is_sealed(v) {
                        let k = self
                            .key
                            .as_ref()
                            .ok_or_else(|| Error::Locked("The vault is locked.".into()))?;
                        vault::open(k, v)?
                    } else {
                        v.clone()
                    };
                    values.push(match &new_key {
                        Some(k) => vault::seal(k, &plain),
                        None => plain,
                    });
                }
                let sets: Vec<String> = cols
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{c} = ?{}", i + 2))
                    .collect();
                let sql = format!("UPDATE {table} SET {} WHERE {idcol} = ?1", sets.join(", "));
                let mut p: Vec<&dyn rusqlite::ToSql> = vec![&row[0]];
                for v in &values {
                    p.push(v);
                }
                tx.execute(&sql, p.as_slice())?;
            }
        }
        match &vault_row {
            Some((salt, check)) => tx.execute(
                "INSERT INTO vault(id, salt, check_value) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET salt = excluded.salt, check_value = excluded.check_value",
                params![salt, check],
            )?,
            None => tx.execute("DELETE FROM vault", [])?,
        };
        tx.commit()?;
        // Old readable copies can linger in free pages and the write-ahead log; scrub them.
        // Best effort: the data is already consistent, so a failure here (disk full) must not
        // be reported as if the passphrase change failed.
        let _ = self
            .conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    fn seal(&self, plain: &str) -> String {
        match &self.key {
            Some(k) if self.vault_enabled => vault::seal(k, plain),
            _ => plain.to_string(),
        }
    }

    fn unseal(&self, stored: String) -> Result<String> {
        if !vault::is_sealed(&stored) {
            return Ok(stored);
        }
        let k = self
            .key
            .as_ref()
            .ok_or_else(|| Error::Locked("The vault is locked.".into()))?;
        vault::open(k, &stored)
    }

    fn seal_json<T: Serialize>(&self, v: &T) -> Result<String> {
        Ok(self.seal(&serde_json::to_string(v)?))
    }

    fn unseal_json<T: DeserializeOwned>(&self, stored: String) -> Result<T> {
        Ok(serde_json::from_str(&self.unseal(stored)?)?)
    }

    // ---- settings ----

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        match raw {
            Some(r) => Ok(Some(self.unseal_json(r)?)),
            None => Ok(None),
        }
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let stored = if PLAIN_SETTINGS.contains(&key) {
            serde_json::to_string(value)?
        } else {
            self.ensure_open()?;
            self.seal_json(value)?
        };
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, stored],
        )?;
        Ok(())
    }

    // ---- characters ----

    pub fn list_characters(&self) -> Result<Vec<Character>> {
        self.ensure_open()?;
        let mut st = self
            .conn
            .prepare("SELECT data FROM characters ORDER BY updated_at DESC")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for raw in rows {
            out.push(self.unseal_json(raw?)?);
        }
        Ok(out)
    }

    pub fn get_character(&self, id: &str) -> Result<Character> {
        self.ensure_open()?;
        let raw: Option<String> = self
            .conn
            .query_row("SELECT data FROM characters WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let raw = raw.ok_or_else(|| Error::NotFound(format!("character {id}")))?;
        self.unseal_json(raw)
    }

    /// Validates and saves; assigns an id and timestamps on first save.
    pub fn save_character(&self, mut c: Character) -> Result<Character> {
        self.ensure_open()?;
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
            params![c.id, self.seal_json(&c)?, ts],
        )?;
        Ok(c)
    }

    pub fn delete_character(&self, id: &str) -> Result<()> {
        self.deleting_checked(|check| {
            // Only for the check below, so a list that can't be read doesn't stop the deletion.
            let chats = self.list_chat_ids(id).unwrap_or_default();
            self.conn
                .execute("DELETE FROM characters WHERE id = ?1", [id])?;
            if check {
                self.really_gone("characters", "+id = ?1", [id])?;
                for table in ["chats", "memories", "feedback"] {
                    self.really_gone(table, "+character_id = ?1", [id])?;
                }
                for chat in &chats {
                    self.chat_really_gone(chat)?;
                }
            }
            self.clean_defaults()
        })
    }

    // ---- chats ----

    fn chat_from_row(&self, row: (String, String, String, String, String, String)) -> Result<Chat> {
        let (id, character_id, title, scenario, created_at, updated_at) = row;
        Ok(Chat {
            id,
            character_id,
            title: self.unseal(title)?,
            scenario: self.unseal_json(scenario)?,
            created_at,
            updated_at,
        })
    }

    fn chat_rows(&self, sql: &str, arg: &str) -> Result<Vec<Chat>> {
        self.ensure_open()?;
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map([arg], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(self.chat_from_row(row?)?);
        }
        Ok(out)
    }

    pub fn list_chats(&self, character_id: &str) -> Result<Vec<Chat>> {
        self.chat_rows(
            "SELECT id, character_id, title, scenario, created_at, updated_at FROM chats
             WHERE character_id = ?1 ORDER BY updated_at DESC",
            character_id,
        )
    }

    pub fn get_chat(&self, id: &str) -> Result<Chat> {
        self.chat_rows(
            "SELECT id, character_id, title, scenario, created_at, updated_at FROM chats WHERE id = ?1",
            id,
        )?
        .pop()
        .ok_or_else(|| Error::NotFound(format!("chat {id}")))
    }

    pub fn create_chat(
        &self,
        character_id: &str,
        title: &str,
        scenario: &Scenario,
    ) -> Result<Chat> {
        self.ensure_open()?;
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
            params![chat.id, chat.character_id, self.seal(&chat.title), self.seal_json(&chat.scenario)?, chat.created_at, chat.updated_at],
        )?;
        Ok(chat)
    }

    pub fn update_chat(&self, id: &str, title: &str, scenario: &Scenario) -> Result<()> {
        self.ensure_open()?;
        self.conn.execute(
            "UPDATE chats SET title = ?2, scenario = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, self.seal(title), self.seal_json(scenario)?, now()],
        )?;
        Ok(())
    }

    /// Read without an index, so a damaged one can't hide a chat.
    fn list_chat_ids(&self, character_id: &str) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT id FROM chats NOT INDEXED WHERE +character_id = ?1")?;
        let ids = st.query_map([character_id], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_chat(&self, id: &str) -> Result<()> {
        self.deleting_messages(id, i64::MIN, i64::MAX, |check| {
            self.conn.execute("DELETE FROM chats WHERE id = ?1", [id])?;
            if check {
                self.chat_really_gone(id)?;
            }
            Ok(())
        })
    }

    fn touch_chat(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET updated_at = ?2 WHERE id = ?1",
            params![id, now()],
        )?;
        Ok(())
    }

    // ---- messages ----

    pub fn list_messages(&self, chat_id: &str) -> Result<Vec<Message>> {
        self.ensure_open()?;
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
                variants: self.unseal_json(variants)?,
                active: active.max(0) as usize,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn add_message(&self, chat_id: &str, role: Role, text: &str) -> Result<Message> {
        self.ensure_open()?;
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
            params![m.id, chat_id, seq, role.as_str(), self.seal_json(&m.variants)?, m.created_at],
        )?;
        self.touch_chat(chat_id)?;
        Ok(m)
    }

    /// The chat a message belongs to and its index in that chat.
    pub fn message_position(&self, id: &str) -> Result<(String, usize)> {
        let chat_id: String = self
            .conn
            .query_row("SELECT chat_id FROM messages WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        let index = self
            .list_messages(&chat_id)?
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        Ok((chat_id, index))
    }

    pub fn get_message(&self, id: &str) -> Result<Message> {
        let (chat_id, index) = self.message_position(id)?;
        Ok(self.list_messages(&chat_id)?.swap_remove(index))
    }

    fn write_variants(&self, m: &Message) -> Result<()> {
        self.conn.execute(
            "UPDATE messages SET variants = ?2, active = ?3 WHERE id = ?1",
            params![m.id, self.seal_json(&m.variants)?, m.active as i64],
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
        let at: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT chat_id, seq FROM messages WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((chat_id, seq)) = at else {
            return self.really_gone("messages", "+id = ?1", [id]);
        };
        self.deleting_messages(&chat_id, seq, seq, |check| {
            // The summary counts messages from the start of the chat, so one fewer moves its end.
            self.conn.execute(
                "UPDATE summaries SET upto = upto - 1 WHERE upto > 0 AND EXISTS (
                     SELECT 1 FROM messages m WHERE m.id = ?1 AND m.chat_id = summaries.chat_id
                     AND (SELECT COUNT(*) FROM messages e WHERE e.chat_id = m.chat_id AND e.seq <= m.seq)
                         <= summaries.upto)",
                [id],
            )?;
            self.conn
                .execute("DELETE FROM messages WHERE id = ?1", [id])?;
            if check {
                self.really_gone("messages", "+id = ?1", [id])?;
            }
            Ok(())
        })
    }

    /// Deletes this message and everything after it (rewind), and undoes what the character
    /// learned from those messages: new facts go, and facts they replaced are true again.
    pub fn rewind_to(&self, id: &str) -> Result<()> {
        self.finish_update()?;
        let (chat_id, seq): (String, i64) = self
            .conn
            .query_row(
                "SELECT chat_id, seq FROM messages WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("message {id}")))?;
        self.deleting_messages(&chat_id, seq, i64::MAX, |check| {
            self.conn.execute(
                "DELETE FROM memories WHERE pinned = 0 AND source_message_id IN
                     (SELECT id FROM messages WHERE chat_id = ?1 AND seq >= ?2)",
                params![chat_id, seq],
            )?;
            self.conn.execute(
                "UPDATE memories SET retired_at = NULL, retired_by = NULL WHERE retired_by IN
                     (SELECT id FROM messages WHERE chat_id = ?1 AND seq >= ?2)",
                params![chat_id, seq],
            )?;
            self.conn.execute(
                "DELETE FROM messages WHERE chat_id = ?1 AND seq >= ?2",
                params![chat_id, seq],
            )?;
            if check {
                self.really_gone(
                    "messages",
                    "+chat_id = ?1 AND +seq >= ?2",
                    params![chat_id, seq],
                )?;
            }
            // A summary that covered rewound messages is no longer true.
            let remaining: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE chat_id = ?1",
                [&chat_id],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "DELETE FROM summaries WHERE chat_id = ?1 AND upto > ?2",
                params![chat_id, remaining],
            )?;
            Ok(())
        })
    }

    /// Copies a chat up to and including `message_id` into a new chat (branch).
    pub fn branch_chat(&self, message_id: &str) -> Result<Chat> {
        let msg = self.get_message(message_id)?;
        let src = self.get_chat(&msg.chat_id)?;
        let chat = self.create_chat(
            &src.character_id,
            &format!("{} (branch)", src.title),
            &src.scenario,
        )?;
        let mut copied = 0;
        for m in self.list_messages(&src.id)? {
            copied += 1;
            let mut copy = self.add_message(&chat.id, m.role, "")?;
            copy.variants = m.variants.clone();
            copy.active = m.active;
            self.write_variants(&copy)?;
            if m.id == message_id {
                break;
            }
        }
        // The story so far comes along, unless it already tells what happens after the branch.
        if let Some((upto, text)) = self.get_summary(&src.id)? {
            if upto <= copied {
                self.set_summary(&chat.id, upto, &text)?;
            }
        }
        Ok(chat)
    }

    /// When the user last wrote to this character, across all chats.
    pub fn last_user_message_at(&self, character_id: &str) -> Result<Option<String>> {
        self.last_user_message_before(character_id, None)
    }

    /// When the user last wrote to this character before `before` (an RFC 3339 time), so the
    /// message being answered right now doesn't count as "last time".
    pub fn last_user_message_before(
        &self,
        character_id: &str,
        before: Option<&str>,
    ) -> Result<Option<String>> {
        Ok(self.conn.query_row(
            "SELECT MAX(m.created_at) FROM messages m JOIN chats c ON c.id = m.chat_id
             WHERE c.character_id = ?1 AND m.role = 'user' AND (?2 IS NULL OR m.created_at < ?2)",
            params![character_id, before],
            |r| r.get::<_, Option<String>>(0),
        )?)
    }

    // ---- summaries ----

    /// The rolling summary of a chat and how many messages it covers.
    pub fn get_summary(&self, chat_id: &str) -> Result<Option<(usize, String)>> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT upto, text FROM summaries WHERE chat_id = ?1",
                [chat_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((upto, text)) => Ok(Some((upto.max(0) as usize, self.unseal(text)?))),
            None => Ok(None),
        }
    }

    pub fn set_summary(&self, chat_id: &str, upto: usize, text: &str) -> Result<()> {
        self.ensure_open()?;
        self.conn.execute(
            "INSERT INTO summaries(chat_id, upto, text) VALUES (?1, ?2, ?3)
             ON CONFLICT(chat_id) DO UPDATE SET upto = excluded.upto, text = excluded.text",
            params![chat_id, upto as i64, self.seal(text)],
        )?;
        Ok(())
    }

    /// Saves a summary the model wrote of messages `from..from + read.len()`, on top of the
    /// summary there was `before`. False, and nothing saved, if either changed meanwhile: the
    /// summary would bring back text that was deleted or edited.
    pub fn finish_summary(
        &self,
        chat_id: &str,
        before: &Option<(usize, String)>,
        from: usize,
        read: &[Message],
        text: &str,
    ) -> Result<bool> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let now = self.list_messages(chat_id)?;
        let same = now.get(from..from + read.len()).is_some_and(|now| {
            now.iter()
                .zip(read)
                .all(|(a, b)| a.id == b.id && a.text() == b.text())
        });
        if !same || self.get_summary(chat_id)? != *before {
            return Ok(false);
        }
        self.set_summary(chat_id, from + read.len(), text)?;
        tx.commit()?;
        Ok(true)
    }

    // ---- memories ----

    /// Everything the character holds true now, pinned first, then newest first.
    pub fn list_memories(&self, character_id: &str) -> Result<Vec<Memory>> {
        self.memory_rows(
            character_id,
            "retired_at IS NULL ORDER BY pinned DESC, created_at DESC",
        )
    }

    /// Facts that stopped being true, most recently retired first.
    pub fn list_past_memories(&self, character_id: &str) -> Result<Vec<Memory>> {
        self.memory_rows(
            character_id,
            "retired_at IS NOT NULL ORDER BY retired_at DESC",
        )
    }

    fn memory_rows(&self, character_id: &str, filter_and_order: &str) -> Result<Vec<Memory>> {
        self.ensure_open()?;
        let mut st = self.conn.prepare(&format!(
            "SELECT id, character_id, text, category, pinned, created_at, source_message_id, retired_at
             FROM memories WHERE character_id = ?1 AND {filter_and_order}"
        ))?;
        let rows = st.query_map([character_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, character_id, text, category, pinned, created_at, source, retired) = row?;
            out.push(Memory {
                id,
                character_id,
                text: self.unseal(text)?,
                category,
                pinned: pinned != 0,
                created_at,
                source_message_id: source,
                retired_at: retired,
            });
        }
        Ok(out)
    }

    pub fn add_memory(
        &self,
        character_id: &str,
        text: &str,
        category: &str,
        pinned: bool,
    ) -> Result<Memory> {
        self.insert_memory(character_id, text, category, pinned, None)
    }

    fn insert_memory(
        &self,
        character_id: &str,
        text: &str,
        category: &str,
        pinned: bool,
        source_message_id: Option<&str>,
    ) -> Result<Memory> {
        self.ensure_open()?;
        self.finish_update()?;
        let m = Memory {
            id: new_id(),
            character_id: character_id.into(),
            text: text.trim().into(),
            category: category.trim().to_lowercase(),
            pinned,
            created_at: now(),
            source_message_id: source_message_id.map(str::to_string),
            retired_at: None,
        };
        self.conn.execute(
            "INSERT INTO memories(id, character_id, text, category, pinned, created_at, source_message_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![m.id, m.character_id, self.seal(&m.text), m.category, m.pinned as i64, m.created_at, m.source_message_id],
        )?;
        Ok(m)
    }

    /// A change made by the user. New wording makes the fact theirs, so rewinding the chat it
    /// came from no longer takes it away.
    pub fn update_memory(&self, id: &str, text: &str, category: &str, pinned: bool) -> Result<()> {
        self.ensure_open()?;
        self.finish_update()?;
        let old: Option<String> = self
            .conn
            .query_row("SELECT text FROM memories WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let old = self.unseal(old.ok_or_else(|| Error::NotFound(format!("memory {id}")))?)?;
        if old != text.trim() {
            self.conn.execute(
                "UPDATE memories SET source_message_id = NULL WHERE id = ?1",
                [id],
            )?;
        }
        self.conn.execute(
            "UPDATE memories SET text = ?2, category = ?3, pinned = ?4 WHERE id = ?1",
            params![
                id,
                self.seal(text.trim()),
                category.trim().to_lowercase(),
                pinned as i64
            ],
        )?;
        Ok(())
    }

    pub fn delete_memory(&self, id: &str) -> Result<()> {
        self.finish_update()?;
        self.deleting_checked(|check| {
            self.conn
                .execute("DELETE FROM memories WHERE id = ?1", [id])?;
            if check {
                self.really_gone("memories", "+id = ?1", [id])?;
            }
            Ok(())
        })
    }

    /// Makes a past memory true again.
    pub fn restore_memory(&self, id: &str) -> Result<()> {
        self.finish_update()?;
        self.conn.execute(
            "UPDATE memories SET retired_at = NULL, retired_by = NULL WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// Applies what the model noted after an exchange. `message_id` is the user message it
    /// started with and `known` the memories the model was shown, in that order.
    ///
    /// Small models get this wrong now and then, so nothing here destroys anything: feelings
    /// move at most 4 points, a corrected or forgotten fact is retired rather than deleted,
    /// and pinned memories are never touched.
    pub fn apply_reflection(
        &self,
        character_id: &str,
        message_id: &str,
        known: &[Memory],
        r: &Reflection,
    ) -> Result<()> {
        self.ensure_open()?;
        // The user may have rewound the exchange while the model was thinking about it.
        let still_there: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE id = ?1",
            [message_id],
            |row| row.get(0),
        )?;
        if still_there == 0 {
            return Ok(());
        }
        self.finish_update()?;
        let tx = self.conn.unchecked_transaction()?;
        let mut c = self.get_character(character_id)?;
        let step = |old: u8, new: Option<i64>| -> u8 {
            new.map_or(old, |n| {
                n.clamp(old as i64 - 4, old as i64 + 4).clamp(0, 100) as u8
            })
        };
        c.relationship.affection = step(c.relationship.affection, r.affection);
        c.relationship.trust = step(c.relationship.trust, r.trust);
        if let Some(m) = r.mood.as_deref().map(str::trim) {
            if !m.is_empty() && m.len() < 40 {
                c.relationship.mood = m.to_lowercase();
            }
        }
        self.save_character(c)?;

        let retire = |id: &str| -> Result<bool> {
            Ok(self.conn.execute(
                "UPDATE memories SET retired_at = ?2, retired_by = ?3
                 WHERE id = ?1 AND pinned = 0 AND retired_at IS NULL",
                params![id, now(), message_id],
            )? > 0)
        };
        let updates = r.updates(known.len());
        for (i, text) in &updates {
            let old = &known[*i];
            if recall::says_the_same(text, &old.text) && recall::says_the_same(&old.text, text) {
                continue;
            }
            if retire(&old.id)? {
                self.insert_memory(character_id, text, &old.category, false, Some(message_id))?;
            }
        }
        for i in r.forgets(known.len()) {
            // A number in both lists means "corrected", not "gone".
            if !updates.iter().any(|(u, _)| *u == i) {
                retire(&known[i].id)?;
            }
        }
        // Includes the facts just retired: models like to repeat the old version as a "new" fact
        // next to its correction, which would bring it straight back.
        let mut have: Vec<String> = self
            .list_memories(character_id)?
            .into_iter()
            .chain(known.iter().cloned())
            .map(|m| m.text)
            .collect();
        for (text, category) in r.memory_items().into_iter().take(3) {
            if !have.iter().any(|h| recall::says_the_same(&text, h)) {
                self.insert_memory(character_id, &text, &category, false, Some(message_id))?;
                have.push(text);
            }
        }
        tx.commit()?;
        Ok(())
    }

    // ---- feedback ----

    pub fn list_feedback(&self, character_id: &str) -> Result<Vec<Feedback>> {
        self.ensure_open()?;
        let mut st = self.conn.prepare(
            "SELECT id, character_id, message_id, rating, note, reply, created_at FROM feedback
             WHERE character_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = st.query_map([character_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, character_id, message_id, rating, note, reply, created_at) = row?;
            out.push(Feedback {
                id,
                character_id,
                message_id,
                rating: rating as i8,
                note: self.unseal(note)?,
                reply: self.unseal(reply)?,
                created_at,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mia(store: &Store) -> Character {
        store
            .save_character(Character {
                name: "Mia".into(),
                age: 27,
                ..Default::default()
            })
            .unwrap()
    }

    #[test]
    fn refuses_minor() {
        let s = Store::in_memory().unwrap();
        assert!(s
            .save_character(Character {
                name: "X".into(),
                age: 12,
                ..Default::default()
            })
            .is_err());
    }

    #[test]
    fn chat_flow() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s
            .create_chat(&c.id, "First date", &Scenario::default())
            .unwrap();
        s.add_message(&chat.id, Role::User, "hi").unwrap();
        let reply = s.add_message(&chat.id, Role::Character, "hey you").unwrap();
        let reply = s.add_variant(&reply.id, "hello there").unwrap();
        assert_eq!(reply.text(), "hello there");
        let reply = s.set_active_variant(&reply.id, 0).unwrap();
        assert_eq!(reply.text(), "hey you");
        let branch = s.branch_chat(&reply.id).unwrap();
        assert_eq!(s.list_messages(&branch.id).unwrap().len(), 2);
        s.set_summary(&chat.id, 2, "they said hi").unwrap();
        s.rewind_to(&reply.id).unwrap();
        assert_eq!(s.list_messages(&chat.id).unwrap().len(), 1);
        assert!(s.get_summary(&chat.id).unwrap().is_none());
        assert!(s.last_user_message_at(&c.id).unwrap().is_some());
    }

    #[test]
    fn memories_feedback_settings() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        s.add_memory(&c.id, "User has a dog named Pixel", "about you", false)
            .unwrap();
        s.add_memory(&c.id, "Anniversary is June 3", "relationship", true)
            .unwrap();
        let m = s.list_memories(&c.id).unwrap();
        assert!(m[0].pinned);
        s.rate_message(&c.id, "m1", 1, "", "great reply").unwrap();
        s.rate_message(&c.id, "m1", -1, "too formal", "great reply")
            .unwrap();
        let f = s.list_feedback(&c.id).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].rating, -1);
        s.set_setting("k", &vec![1, 2]).unwrap();
        assert_eq!(s.get_setting::<Vec<i32>>("k").unwrap(), Some(vec![1, 2]));
        s.delete_character(&c.id).unwrap();
        assert!(s.list_memories(&c.id).unwrap().is_empty());
    }

    fn reflect(json: &str) -> Reflection {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn learning_replaces_and_rewinding_undoes_it() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        let m1 = s
            .add_message(&chat.id, Role::User, "I live in Lima")
            .unwrap();
        s.apply_reflection(
            &c.id,
            &m1.id,
            &[],
            &reflect(r#"{"affection":90,"mood":" Happy ","memories":["Leo lives in Lima","Leo lives in Lima."]}"#),
        )
        .unwrap();
        let known = s.list_memories(&c.id).unwrap();
        assert_eq!(known.len(), 1);
        let after = s.get_character(&c.id).unwrap().relationship;
        assert_eq!((after.affection, after.mood.as_str()), (54, "happy"));

        let m2 = s
            .add_message(&chat.id, Role::User, "I moved to Quito")
            .unwrap();
        s.apply_reflection(
            &c.id,
            &m2.id,
            &known,
            &reflect(r#"{"update":[{"number":1,"text":"Leo lives in Quito"}],"forget":[1]}"#),
        )
        .unwrap();
        assert_eq!(
            s.list_memories(&c.id).unwrap()[0].text,
            "Leo lives in Quito"
        );
        assert_eq!(
            s.list_past_memories(&c.id).unwrap()[0].text,
            "Leo lives in Lima"
        );

        // The move never happened.
        s.rewind_to(&m2.id).unwrap();
        let now = s.list_memories(&c.id).unwrap();
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].text, "Leo lives in Lima");
        assert!(s.list_past_memories(&c.id).unwrap().is_empty());

        // A reflection that finishes after the rewind changes nothing.
        s.apply_reflection(&c.id, &m2.id, &now, &reflect(r#"{"forget":[1]}"#))
            .unwrap();
        assert_eq!(s.list_memories(&c.id).unwrap().len(), 1);

        // Reworded by the user: theirs now, so a rewind leaves it.
        s.update_memory(&now[0].id, "Leo grew up in Lima", "events", false)
            .unwrap();
        s.rewind_to(&m1.id).unwrap();
        assert_eq!(s.list_memories(&c.id).unwrap().len(), 1);
    }

    #[test]
    fn a_corrected_fact_does_not_come_back_as_new() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        let m = s
            .add_message(&chat.id, Role::User, "Sam and I broke up")
            .unwrap();
        let known = s
            .add_memory(&c.id, "Leo is dating Sam", "relationship", false)
            .unwrap();
        // What qwen3:4b answered.
        let r = reflect(
            r#"{"memories":[{"text":"Leo is dating Sam","category":"relationship"}],
                "update":[{"number":1,"text":"Leo is no longer dating Sam"}]}"#,
        );
        s.apply_reflection(&c.id, &m.id, &[known], &r).unwrap();
        let left = s.list_memories(&c.id).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "Leo is no longer dating Sam");
    }

    #[test]
    fn the_model_cannot_touch_pinned_and_mistakes_are_restorable() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        let m = s.add_message(&chat.id, Role::User, "hm").unwrap();
        let pinned = s
            .add_memory(&c.id, "Leo is allergic to nuts", "", true)
            .unwrap();
        let loose = s.add_memory(&c.id, "Leo has a cat", "", false).unwrap();
        let r = reflect(r#"{"update":[{"number":1,"text":"Leo loves nuts"}],"forget":["2"]}"#);
        s.apply_reflection(&c.id, &m.id, &[pinned, loose.clone()], &r)
            .unwrap();
        let left = s.list_memories(&c.id).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "Leo is allergic to nuts");
        s.restore_memory(&loose.id).unwrap();
        assert_eq!(s.list_memories(&c.id).unwrap().len(), 2);
    }

    #[test]
    fn summaries_follow_the_chat() {
        let s = Store::in_memory().unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        let ids: Vec<String> = (0..6)
            .map(|i| {
                s.add_message(&chat.id, Role::User, &format!("m{i}"))
                    .unwrap()
                    .id
            })
            .collect();
        let read = s.list_messages(&chat.id).unwrap();
        assert!(s
            .finish_summary(&chat.id, &None, 0, &read[..3], "first")
            .unwrap());
        // Written for another version of the summary, or for messages that changed.
        assert!(!s
            .finish_summary(&chat.id, &None, 0, &read[..4], "late")
            .unwrap());
        assert!(!s
            .finish_summary(&chat.id, &Some((3, "first".into())), 3, &read[4..5], "off")
            .unwrap());
        // A branch after the summarized part keeps it; one before it doesn't.
        let later = s.branch_chat(&ids[4]).unwrap();
        assert_eq!(s.get_summary(&later.id).unwrap(), Some((3, "first".into())));
        let earlier = s.branch_chat(&ids[1]).unwrap();
        assert_eq!(s.get_summary(&earlier.id).unwrap(), None);
        // Deleting a summarized message moves the end; deleting a later one doesn't.
        s.delete_message(&ids[5]).unwrap();
        assert_eq!(s.get_summary(&chat.id).unwrap().unwrap().0, 3);
        s.delete_message(&ids[0]).unwrap();
        assert_eq!(s.get_summary(&chat.id).unwrap().unwrap().0, 2);
        assert_eq!(s.get_summary(&later.id).unwrap().unwrap().0, 3);
    }

    /// A database as Ember 0.3.0 left it, with one memory.
    fn from_0_3_0(dir: &Path) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("ember.db");
        let s = Store::open(&path).unwrap();
        let c = mia(&s);
        s.add_memory(&c.id, "Leo has a cat", "", false).unwrap();
        s.conn
            .execute_batch(
                "ALTER TABLE memories DROP COLUMN source_message_id;
                 ALTER TABLE memories DROP COLUMN retired_at;
                 ALTER TABLE memories DROP COLUMN retired_by;
                 PRAGMA user_version = 0;",
            )
            .unwrap();
        path
    }

    #[test]
    fn a_locked_older_database_opens_and_is_updated_later() {
        let dir = std::env::temp_dir().join(format!("ember-test-{}", Uuid::new_v4()));
        let path = from_0_3_0(&dir);
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE;").unwrap();

        let mut s = Store::open(&path).unwrap();
        let c = s.list_characters().unwrap().remove(0);
        let cat = s.list_memories(&c.id).unwrap().remove(0);
        assert_eq!(cat.text, "Leo has a cat");
        assert!(s.list_past_memories(&c.id).unwrap().is_empty());
        s.conn.busy_timeout(Duration::from_millis(10)).unwrap();
        assert!(s.add_memory(&c.id, "Leo has a dog", "", false).is_err());
        assert!(s.set_passphrase(None, "pass").is_err());
        assert!(!s.vault_status().enabled);

        other.execute_batch("ROLLBACK;").unwrap();
        s.add_memory(&c.id, "Leo has a dog", "", false).unwrap();
        s.delete_memory(&cat.id).unwrap();
        s.set_passphrase(None, "pass").unwrap();
        assert_eq!(s.list_memories(&c.id).unwrap()[0].text, "Leo has a dog");
        drop(s);

        // It all reached the file, not only the stand-in.
        let mut s = Store::open(&path).unwrap();
        assert!(!s.update_pending.get());
        s.unlock("pass").unwrap();
        let left = s.list_memories(&c.id).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "Leo has a dog");
        drop((s, other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Erasing right after such a start has to finish the update first.
    #[test]
    fn a_locked_older_database_can_be_erased_later() {
        for vault in [false, true] {
            let dir = std::env::temp_dir().join(format!("ember-test-{}", Uuid::new_v4()));
            let path = from_0_3_0(&dir);
            if vault {
                // Seals the file without updating it, as 0.3.0 would.
                let mut s = Store::open(&path).unwrap();
                s.set_passphrase(None, "pass").unwrap();
                s.conn
                    .execute_batch(
                        "ALTER TABLE memories DROP COLUMN source_message_id;
                         ALTER TABLE memories DROP COLUMN retired_at;
                         ALTER TABLE memories DROP COLUMN retired_by;
                         PRAGMA user_version = 0;",
                    )
                    .unwrap();
            }
            let other = Connection::open(&path).unwrap();
            other.execute_batch("BEGIN IMMEDIATE;").unwrap();
            let mut s = Store::open(&path).unwrap();
            assert!(s.update_pending.get());
            other.execute_batch("ROLLBACK;").unwrap();
            s.erase_everything().unwrap();
            assert!(!s.vault_status().enabled);
            assert!(s.list_characters().unwrap().is_empty());
            for file in ["ember.db", "ember.db-wal"] {
                let raw = std::fs::read(dir.join(file)).unwrap_or_default();
                for word in ["Leo has a cat", "Mia"] {
                    assert!(!raw.windows(word.len()).any(|w| w == word.as_bytes()));
                }
            }
            drop((s, other));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_read_only_older_database_opens() {
        let dir = std::env::temp_dir().join(format!("ember-test-{}", Uuid::new_v4()));
        let path = from_0_3_0(&dir);
        let writable = std::fs::metadata(&path).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&path, read_only).unwrap();
        // Root ignores the permission and gets the update; everyone else gets the stand-in.
        let s = Store::open(&path).unwrap();
        let c = s.list_characters().unwrap().remove(0);
        assert_eq!(s.list_memories(&c.id).unwrap().len(), 1);
        drop(s);
        std::fs::set_permissions(&path, writable).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_embers_can_update_the_same_database() {
        let dir = std::env::temp_dir().join(format!("ember-test-{}", Uuid::new_v4()));
        let path = from_0_3_0(&dir);
        std::thread::scope(|t| {
            for _ in 0..4 {
                t.spawn(|| {
                    let s = Store::open(&path).unwrap();
                    let c = s.list_characters().unwrap().remove(0);
                    assert_eq!(s.list_memories(&c.id).unwrap().len(), 1);
                });
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opens_a_database_from_0_3_0() {
        let dir = std::env::temp_dir().join(format!("ember-old-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ember.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE characters (id TEXT PRIMARY KEY, data TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE memories (
                     id TEXT PRIMARY KEY,
                     character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
                     text TEXT NOT NULL, category TEXT NOT NULL DEFAULT '',
                     pinned INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
                 INSERT INTO characters VALUES ('c', '{\"id\":\"c\",\"name\":\"Mia\",\"age\":27}', 'x');
                 INSERT INTO memories VALUES ('m', 'c', 'Leo has a cat', 'about you', 1, 'x');",
            )
            .unwrap();
        }
        for _ in 0..2 {
            let s = Store::open(&path).unwrap();
            let m = &s.list_memories("c").unwrap()[0];
            assert_eq!((m.text.as_str(), m.pinned), ("Leo has a cat", true));
            assert_eq!(s.get_character("c").unwrap().consistency.memory_share, 15);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vault_seals_and_locks() {
        let dir = std::env::temp_dir().join(format!("ember-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ember.db");
        {
            let mut s = Store::open(&path).unwrap();
            // Long needles: sealed text is base64, where three letters turn up by chance.
            let c = s
                .save_character(Character {
                    name: "Mia Ravenscroft".into(),
                    age: 27,
                    ..Default::default()
                })
                .unwrap();
            let chat = s
                .create_chat(&c.id, "Secret date", &Scenario::default())
                .unwrap();
            s.add_message(&chat.id, Role::User, "my secret is safe")
                .unwrap();
            s.add_memory(&c.id, "loves rainy days", "", false).unwrap();
            s.set_setting("profile", &"Leo Winterbourne").unwrap();
            s.set_setting("app", &"visible").unwrap();
            s.set_passphrase(None, "hunter22").unwrap();
            // New writes are sealed too.
            s.add_message(&chat.id, Role::Character, "written after")
                .unwrap();
        }
        // Nothing private is readable in the file.
        let raw = std::fs::read(&path).unwrap();
        let wal = std::fs::read(dir.join("ember.db-wal")).unwrap_or_default();
        for needle in [
            "my secret is safe",
            "Secret date",
            "loves rainy days",
            "Mia Ravenscroft",
            "written after",
            "Leo Winterbourne",
        ] {
            let hit = |b: &[u8]| b.windows(needle.len()).any(|w| w == needle.as_bytes());
            assert!(!hit(&raw) && !hit(&wal), "found {needle} in plain text");
        }
        let mut s = Store::open(&path).unwrap();
        assert!(!s.vault_status().unlocked);
        assert!(s.list_characters().is_err());
        assert_eq!(
            s.get_setting::<String>("app").unwrap().as_deref(),
            Some("visible")
        );
        assert!(s.unlock("wrong pass").is_err());
        s.unlock("hunter22").unwrap();
        let c = &s.list_characters().unwrap()[0];
        let chat = &s.list_chats(&c.id).unwrap()[0];
        assert_eq!(chat.title, "Secret date");
        assert_eq!(
            s.list_messages(&chat.id).unwrap()[1].text(),
            "written after"
        );
        s.set_passphrase(Some("hunter22"), "new pass").unwrap();
        s.lock();
        assert!(s.unlock("hunter22").is_err());
        s.unlock("new pass").unwrap();
        s.disable_vault("new pass").unwrap();
        let s2 = Store::open(&path).unwrap();
        assert_eq!(
            s2.get_setting::<String>("profile").unwrap().as_deref(),
            Some("Leo Winterbourne")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
