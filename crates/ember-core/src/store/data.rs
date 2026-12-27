//! What the user can do with everything Ember holds: take it out, or erase it.

use rusqlite::types::ValueRef;
use serde_json::{json, Map, Value};

use super::Store;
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
        self.finish_update()?;
        let tables = self.data_tables()?;
        let tx = self.conn.transaction()?;
        for table in tables {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM vault", [])?;
        tx.commit()?;
        self.key = None;
        self.vault_enabled = false;
        // Two steps, because a busy log is reported as a result, not as an error.
        let why = match self
            .conn
            .execute_batch("VACUUM;")
            .map_err(Error::from)
            .and_then(|()| self.clear_log())
        {
            Ok(true) => return Ok(()),
            Ok(false) => "another program is using the file".to_string(),
            Err(e) => e.to_string(),
        };
        Err(Error::Invalid(format!(
            "Everything was deleted, but traces may remain in Ember's data file until you close Ember ({why})."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::Character;
    use crate::chat::{Role, Scenario};
    use crate::engine::presets;
    use rusqlite::Connection;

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
        assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);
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

    /// Deletes a rated reply in the given way, then its chat with "Also delete", and checks
    /// that the reply is nowhere: not in the ratings, the voice examples or the file.
    fn rated_reply_is_gone_after(remove: impl Fn(&Store, &str)) {
        for vault in [false, true] {
            let (s, path, chat) = filled(vault);
            let c = s.list_characters().unwrap().remove(0);
            let rated = s.list_feedback(&c.id).unwrap().remove(0).message_id;
            // Another chat's rating, which has to survive.
            let other = s.create_chat(&c.id, "other", &Scenario::default()).unwrap();
            let kept = s
                .add_message(&other.id, Role::Character, "kept-reply")
                .unwrap();
            s.rate_message(&c.id, &kept.id, 1, "", "kept-reply")
                .unwrap();

            remove(&s, &rated);
            assert_eq!(
                s.rated_in_chat(&chat).unwrap().here,
                1,
                "the dialog still offers it"
            );
            s.delete_chat_and_ratings(&chat).unwrap();

            let left = s.list_feedback(&c.id).unwrap();
            assert_eq!(left.len(), 1, "vault {vault}");
            assert_eq!(left[0].reply, "kept-reply");
            let c = s.get_character(&c.id).unwrap();
            assert_eq!(c.learned.liked_examples, vec!["{{char}}: other"]);
            drop(s);
            let raw = std::fs::read(&path).unwrap();
            assert!(!raw.windows(9).any(|w| w == b"zqx-reply"));
        }
    }

    #[test]
    fn deleting_a_rated_reply_first_changes_nothing() {
        rated_reply_is_gone_after(|s, id| s.delete_message(id).unwrap());
    }

    #[test]
    fn rewinding_a_rated_reply_first_changes_nothing() {
        rated_reply_is_gone_after(|s, id| s.rewind_to(id).unwrap());
    }

    #[test]
    fn rewinding_past_a_rated_reply_first_changes_nothing() {
        rated_reply_is_gone_after(|s, id| {
            let chat = s.get_message(id).unwrap().chat_id;
            let first = s.list_messages(&chat).unwrap().remove(0);
            s.rewind_to(&first.id).unwrap();
        });
    }

    #[test]
    fn other_ways_to_delete_still_work() {
        // Without "Also delete", the rating stays, as before.
        let (s, _, chat) = filled(false);
        let c = s.list_characters().unwrap().remove(0);
        s.delete_chat(&chat).unwrap();
        assert_eq!(s.list_feedback(&c.id).unwrap().len(), 1);

        // Taking a rating back removes it at once.
        let (s, _, chat) = filled(false);
        let c = s.list_characters().unwrap().remove(0);
        let rated = s.list_feedback(&c.id).unwrap().remove(0).message_id;
        s.rate_message(&c.id, &rated, 0, "", "").unwrap();
        assert_eq!(s.rated_in_chat(&chat).unwrap().here, 0);

        // Deleting a branch takes the branch's ratings, not those of the chat it came from.
        let (s, _, chat) = filled(false);
        let c = s.list_characters().unwrap().remove(0);
        let rated = s.list_feedback(&c.id).unwrap().remove(0).message_id;
        let branch = s.branch_chat(&rated).unwrap();
        assert_eq!(s.rated_in_chat(&branch.id).unwrap().here, 0);
        s.delete_chat_and_ratings(&branch.id).unwrap();
        assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);

        // Deleting the character takes everything, a deleted reply's rating included.
        s.delete_message(&rated).unwrap();
        s.delete_character(&c.id).unwrap();
        assert!(s.list_feedback(&c.id).unwrap().is_empty());
    }

    #[test]
    fn ratings_from_an_older_version_learn_their_chat() {
        let (s, path, chat) = filled(true);
        let c = s.list_characters().unwrap().remove(0);
        let gone = s.add_message(&chat, Role::Character, "zqx-orphan").unwrap();
        s.rate_message(&c.id, &gone.id, 1, "", "zqx-orphan")
            .unwrap();
        s.delete_message(&gone.id).unwrap();
        drop(s);
        // What version 0.3.0 leaves behind: no chat on any rating.
        let raw = Connection::open(&path).unwrap();
        raw.execute_batch("ALTER TABLE feedback DROP COLUMN chat_id;")
            .unwrap();
        drop(raw);

        for _ in 0..2 {
            let mut s = Store::open(&path).unwrap();
            assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);
            s.unlock("hunter22").unwrap();
            // The reply deleted before the upgrade can't be placed any more; it is kept, and
            // goes with its character or with "Erase everything".
            assert_eq!(s.list_feedback(&c.id).unwrap().len(), 2);
        }
    }
}
