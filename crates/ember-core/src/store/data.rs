//! What the user can do with everything Ember holds: take it out, or erase it.

use rusqlite::types::ValueRef;
use serde_json::{json, Map, Value};

use super::Store;
use crate::character::Character;
use crate::error::{Error, Result};

/// Columns that hold JSON; exported as values instead of as text inside text.
const JSON_COLUMNS: &[&str] = &["data", "scenario", "variants", "value"];

impl Store {
    /// Every table except the vault's own, so a table added later is never forgotten.
    fn data_tables(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name <> 'vault' ORDER BY name",
        )?;
        let names = st.query_map([], |r| r.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything Ember stores, readable, as one JSON document. Engine API keys are left out.
    pub fn export_everything(&self) -> Result<Value> {
        self.ensure_open()?;
        let mut tables = Map::new();
        for table in self.data_tables()? {
            let mut st = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
            let columns: Vec<String> = st.column_names().iter().map(|c| c.to_string()).collect();
            let mut rows = st.query([])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                let mut item = Map::new();
                for (i, column) in columns.iter().enumerate() {
                    let value = match row.get_ref(i)? {
                        ValueRef::Integer(n) => json!(n),
                        ValueRef::Real(n) => json!(n),
                        ValueRef::Text(t) => {
                            let text = self.unseal(String::from_utf8_lossy(t).into_owned())?;
                            if JSON_COLUMNS.contains(&column.as_str()) {
                                serde_json::from_str(&text)?
                            } else {
                                json!(text)
                            }
                        }
                        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                    };
                    item.insert(column.clone(), value);
                }
                if table == "settings" {
                    if let Some(engines) = item.get_mut("value").and_then(Value::as_array_mut) {
                        for engine in engines.iter_mut().filter_map(Value::as_object_mut) {
                            engine.remove("apiKey");
                        }
                    }
                }
                out.push(Value::Object(item));
            }
            tables.insert(table, Value::Array(out));
        }
        Ok(json!({ "app": "Ember", "format": 1, "exportedAt": super::now(), "data": tables }))
    }

    /// Deletes everything, the vault and engine keys included, and scrubs what the database
    /// file and its log still held. There is no way back.
    pub fn erase_everything(&mut self) -> Result<()> {
        let tables = self.data_tables()?;
        let tx = self.conn.transaction()?;
        for table in tables {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM vault", [])?;
        tx.commit()?;
        self.key = None;
        self.vault_enabled = false;
        self.conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| {
                Error::Invalid(format!(
                    "Everything was deleted, but traces may remain in Ember's data file until you close Ember ({e})."
                ))
            })
    }

    /// How many replies in this chat were rated. Ratings outlive the chat on their own.
    pub fn rated_in_chat(&self, chat_id: &str) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM feedback WHERE message_id IN (SELECT id FROM messages WHERE chat_id = ?1)",
            [chat_id],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// Deletes a chat together with its rated replies and the voice examples made from them.
    pub fn delete_chat_and_ratings(&self, chat_id: &str) -> Result<()> {
        self.ensure_open()?;
        let chat = self.get_chat(chat_id)?;
        let messages = self.list_messages(chat_id)?;
        let mut character: Character = self.get_character(&chat.character_id)?;
        let endings: Vec<String> = self
            .list_feedback(&chat.character_id)?
            .into_iter()
            .filter(|f| messages.iter().any(|m| m.id == f.message_id))
            .map(|f| format!("{{{{char}}}}: {}", f.reply))
            .collect();
        character
            .learned
            .liked_examples
            .retain(|e| !endings.iter().any(|end| e.ends_with(end)));
        let tx = self.conn.unchecked_transaction()?;
        if !endings.is_empty() {
            self.save_character(character)?;
        }
        tx.execute(
            "DELETE FROM feedback WHERE message_id IN (SELECT id FROM messages WHERE chat_id = ?1)",
            [chat_id],
        )?;
        tx.execute("DELETE FROM chats WHERE id = ?1", [chat_id])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{Role, Scenario};
    use crate::engine::presets;

    /// A store on disk with one private word in every place Ember writes text.
    fn filled(vault: bool) -> (Store, std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("ember-data-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ember.db");
        let mut s = Store::open(&path).unwrap();
        let mut c = s
            .save_character(Character {
                name: "Mia".into(),
                age: 27,
                tagline: "zqx-sheet".into(),
                ..Default::default()
            })
            .unwrap();
        let chat = s
            .create_chat(&c.id, "zqx-title", &Scenario::default())
            .unwrap();
        s.add_message(&chat.id, Role::User, "zqx-user").unwrap();
        let m = s
            .add_message(&chat.id, Role::Character, "zqx-reply")
            .unwrap();
        s.add_memory(&c.id, "zqx-memory", "about you", false)
            .unwrap();
        s.set_summary(&chat.id, 1, "zqx-summary").unwrap();
        s.rate_message(&c.id, &m.id, 1, "zqx-note", "zqx-reply")
            .unwrap();
        c.learned.liked_examples = vec![
            "{{user}}: zqx-user\n{{char}}: zqx-reply".into(),
            "{{char}}: other".into(),
        ];
        s.save_character(c).unwrap();
        let mut e = presets();
        e[0].api_key = "zqx-key".into();
        s.set_setting("engines", &e).unwrap();
        if vault {
            s.set_passphrase(None, "hunter22").unwrap();
        }
        (s, path, chat.id)
    }

    #[test]
    fn export_has_everything_but_keys() {
        for vault in [false, true] {
            let (mut s, _, _) = filled(vault);
            let out = s.export_everything().unwrap().to_string();
            for word in [
                "sheet", "title", "user", "reply", "memory", "summary", "note",
            ] {
                assert!(
                    out.contains(&format!("zqx-{word}")),
                    "{word}, vault {vault}"
                );
            }
            assert!(!out.contains("zqx-key") && !out.contains("apiKey"));
            assert!(!crate::vault::is_sealed(&out));
            if vault {
                s.lock();
                assert!(
                    s.export_everything().is_err(),
                    "a locked vault can't be exported"
                );
            }
        }
    }

    #[test]
    fn erase_leaves_nothing_on_disk() {
        for vault in [false, true] {
            let (mut s, path, _) = filled(vault);
            s.erase_everything().unwrap();
            assert!(s.list_characters().unwrap().is_empty());
            assert!(!s.vault_status().enabled);
            for file in [path.clone(), path.with_extension("db-wal")] {
                let raw = std::fs::read(file).unwrap_or_default();
                assert!(!raw.windows(4).any(|w| w == b"zqx-"), "vault {vault}");
            }
            // Ember goes on working in the same session.
            s.save_character(Character {
                name: "New".into(),
                age: 30,
                ..Default::default()
            })
            .unwrap();
        }
    }

    #[test]
    fn deleting_a_chat_can_take_its_ratings() {
        let (s, _, chat) = filled(true);
        assert_eq!(s.rated_in_chat(&chat).unwrap(), 1);
        let c = s.list_characters().unwrap().remove(0);
        s.delete_chat_and_ratings(&chat).unwrap();
        assert!(s.list_chats(&c.id).unwrap().is_empty());
        assert!(s.list_feedback(&c.id).unwrap().is_empty());
        let left = s.get_character(&c.id).unwrap().learned.liked_examples;
        assert_eq!(left, vec!["{{char}}: other".to_string()]);
        assert_eq!(
            s.list_memories(&c.id).unwrap().len(),
            1,
            "memories are the character's"
        );
    }
}
