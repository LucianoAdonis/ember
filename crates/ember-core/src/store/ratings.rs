//! Rated replies: which chat they came from, what the character learned from them, and how
//! they are deleted.
//!
//! A rating keeps the text of the reply, so it has to be found again when its chat is deleted,
//! even if the reply itself is long gone. Version 0.3.0 didn't record the chat. The column for
//! it is added when it is first needed, never when Ember starts: opening the app must not
//! depend on being able to write, or on the ratings being intact.

use std::time::Duration;

use rusqlite::{params, ErrorCode, OptionalExtension, Params, Transaction, TransactionBehavior};
use serde::Serialize;

use super::{new_id, now, Store};
use crate::character::Character;
use crate::chat::{Message, Role};
use crate::error::{Error, Result};

/// What deleting a chat should tell about ratings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RatedInChat {
    /// Ratings from this chat, those of deleted replies included.
    pub here: usize,
    /// Ratings of this character whose reply was deleted before Ember recorded the chat.
    pub unplaced: usize,
}

const LIKED_EXAMPLES: usize = 8;
const CLEAR_LOG_WAIT_MS: i64 = 100;

fn damaged(e: &Error) -> bool {
    matches!(e, Error::Db(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseCorrupt))
}

fn ending(reply: &str) -> String {
    format!("{{{{char}}}}: {reply}")
}

/// The reply with the user line right before it, if that is what prompted it.
fn example(messages: &[Message], index: usize, reply: &str) -> String {
    match index.checked_sub(1).and_then(|i| messages.get(i)) {
        Some(m) if m.role == Role::User => {
            format!("{{{{user}}}}: {}\n{}", m.text(), ending(reply))
        }
        _ => ending(reply),
    }
}

impl Store {
    /// Runs a deletion as one step, then clears what the deleted text left in the database's
    /// temporary log. Clearing is best effort: another program reading the file can delay it
    /// until the next deletion or until Ember closes.
    pub(super) fn deleting<T>(&self, delete: impl FnOnce() -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let out = delete()?;
        tx.commit()?;
        self.clear_log_soon();
        Ok(out)
    }

    /// Makes a deletion fail if rows it should have removed are still in the table. SQLite finds
    /// rows through indexes, and with a damaged one it can miss them without an error, so this
    /// reads the table itself. `rows` is a condition whose columns are written `+column`, which
    /// keeps SQLite from using an index.
    pub(super) fn really_gone(&self, table: &str, rows: &str, of: impl Params) -> Result<()> {
        let left: bool = self.conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} NOT INDEXED WHERE {rows})"),
            of,
            |r| r.get(0),
        )?;
        if left {
            return Err(Error::Invalid(
                "Ember's data file is damaged, so this can't be deleted. Nothing was changed."
                    .into(),
            ));
        }
        Ok(())
    }

    pub(super) fn chat_really_gone(&self, chat_id: &str) -> Result<()> {
        self.really_gone("chats", "+id = ?1", [chat_id])?;
        self.really_gone("messages", "+chat_id = ?1", [chat_id])?;
        self.really_gone("summaries", "+chat_id = ?1", [chat_id])
    }

    /// Clears the log without keeping the user waiting: a program that reads the file for longer
    /// than a moment would otherwise hold up every deletion and rating.
    fn clear_log_soon(&self) {
        let timeout = |ms: i64| {
            self.conn
                .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
                .and_then(|before| {
                    self.conn.busy_timeout(Duration::from_millis(ms as u64))?;
                    Ok(before)
                })
        };
        if let Ok(before) = timeout(CLEAR_LOG_WAIT_MS) {
            let _ = self.clear_log();
            let _ = timeout(before);
        }
    }

    /// Moves the write-ahead log into the database and empties it. False if something else is
    /// using the file, so that older text may still be in the log.
    pub(super) fn clear_log(&self) -> Result<bool> {
        let busy: i64 = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        Ok(busy == 0)
    }

    fn ratings_know_their_chat(&self) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('feedback') WHERE name = 'chat_id'",
            [],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    fn let_ratings_know_their_chat(&self) -> Result<()> {
        if self.ratings_know_their_chat()? {
            return Ok(());
        }
        let added = self
            .conn
            .execute_batch("ALTER TABLE feedback ADD COLUMN chat_id TEXT;");
        // Another copy of Ember may have added it in the meantime.
        if added.is_err() && self.ratings_know_their_chat()? {
            return Ok(());
        }
        Ok(added?)
    }

    /// A deletion that checks afterwards, with `really_gone`, that nothing was missed; `delete`
    /// is told whether to. Damage elsewhere in the table can make the check itself fail, and must
    /// not stop people from deleting what still can be deleted. SQLite gives up on a whole
    /// transaction after it runs into damage, so then the deletion runs again without the check.
    pub(super) fn deleting_checked<T>(&self, delete: impl Fn(bool) -> Result<T>) -> Result<T> {
        match self.deleting(|| delete(true)) {
            Err(e) if damaged(&e) => self.deleting(|| delete(false)),
            other => other,
        }
    }

    /// Deletes messages `from_seq..=to_seq` of a chat with `delete`, first recording the chat of
    /// their ratings. If the ratings are damaged, the messages are deleted without that.
    pub(super) fn deleting_messages(
        &self,
        chat_id: &str,
        from_seq: i64,
        to_seq: i64,
        delete: impl Fn(bool) -> Result<()>,
    ) -> Result<()> {
        let done = self.deleting_checked(|check| {
            self.keep_chat_of_ratings(chat_id, from_seq, to_seq)?;
            delete(check)
        });
        match done {
            Err(e) if damaged(&e) => self.deleting_checked(delete),
            other => other,
        }
    }

    fn keep_chat_of_ratings(&self, chat_id: &str, from_seq: i64, to_seq: i64) -> Result<()> {
        const THESE: &str = "message_id IN
            (SELECT id FROM messages WHERE chat_id = ?1 AND seq BETWEEN ?2 AND ?3)";
        let which = params![chat_id, from_seq, to_seq];
        let any: bool = self.conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM feedback WHERE {THESE})"),
            which,
            |r| r.get(0),
        )?;
        if any {
            self.let_ratings_know_their_chat()?;
            self.conn.execute(
                &format!("UPDATE feedback SET chat_id = ?1 WHERE chat_id IS NULL AND {THESE}"),
                which,
            )?;
        }
        Ok(())
    }

    /// SQL for "this rating came from chat ?1". Works before the column exists, and for ratings
    /// an older Ember added since.
    fn from_chat(&self) -> Result<&'static str> {
        Ok(if self.ratings_know_their_chat()? {
            "(chat_id = ?1 OR (chat_id IS NULL AND message_id IN (SELECT id FROM messages WHERE chat_id = ?1)))"
        } else {
            "message_id IN (SELECT id FROM messages WHERE chat_id = ?1)"
        })
    }

    pub fn rated_in_chat(&self, chat_id: &str) -> Result<RatedInChat> {
        let here: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM feedback WHERE {}", self.from_chat()?),
            [chat_id],
            |r| r.get(0),
        )?;
        let no_chat = if self.ratings_know_their_chat()? {
            "chat_id IS NULL AND"
        } else {
            ""
        };
        let unplaced: i64 = self.conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM feedback WHERE {no_chat} message_id NOT IN (SELECT id FROM messages)
                 AND character_id = (SELECT character_id FROM chats WHERE id = ?1)"
            ),
            [chat_id],
            |r| r.get(0),
        )?;
        Ok(RatedInChat {
            here: here as usize,
            unplaced: unplaced as usize,
        })
    }

    /// Stores a rating; rating again replaces the earlier one. Rating 0 removes it.
    pub fn rate_message(
        &self,
        character_id: &str,
        message_id: &str,
        rating: i8,
        note: &str,
        reply: &str,
    ) -> Result<()> {
        self.ensure_open()?;
        if rating == 0 {
            self.conn
                .execute("DELETE FROM feedback WHERE message_id = ?1", [message_id])?;
            return Ok(());
        }
        self.let_ratings_know_their_chat()?;
        self.conn.execute(
            "INSERT INTO feedback(id, character_id, message_id, rating, note, reply, created_at, chat_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, (SELECT chat_id FROM messages WHERE id = ?3))
             ON CONFLICT(message_id) DO UPDATE SET rating = excluded.rating, note = excluded.note,
                 reply = excluded.reply, chat_id = excluded.chat_id",
            params![new_id(), character_id, message_id, rating.signum() as i64, self.seal(note.trim()), self.seal(reply), now()],
        )?;
        Ok(())
    }

    /// Rates the shown version of a reply (0 takes the rating back) and updates the voice
    /// examples to match.
    pub fn rate_reply(&self, message_id: &str, rating: i8, note: &str) -> Result<Character> {
        self.ensure_open()?;
        self.deleting_checked(|check| {
            let (chat_id, index) = self.message_position(message_id)?;
            let character_id = self.get_chat(&chat_id)?.character_id;
            let messages = self.list_messages(&chat_id)?;
            let reply = messages[index].text();
            // The version rated before (the user may have swiped since): its example goes too.
            let mut gone = vec![reply.to_string()];
            let before: Option<String> = self
                .conn
                .query_row(
                    "SELECT reply FROM feedback WHERE message_id = ?1",
                    [message_id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(before) = before {
                gone.push(self.unseal(before)?);
            }
            self.rate_message(&character_id, message_id, rating, note, reply)?;
            if rating == 0 && check {
                self.really_gone("feedback", "+message_id = ?1", [message_id])?;
            }
            let mut c = self.get_character(&character_id)?;
            self.forget_examples(&mut c, &gone, message_id)?;
            if rating > 0 {
                let liked = &mut c.learned.liked_examples;
                liked.retain(|e| !e.ends_with(&ending(reply)));
                liked.insert(0, example(&messages, index, reply));
                liked.truncate(LIKED_EXAMPLES);
            }
            self.clean_defaults()?;
            self.save_character(c)
        })
    }

    /// Takes the voice examples of these replies away. If the same words are still liked in
    /// another chat, the example is made again from there, so nothing of this chat stays in it.
    /// Call it once the ratings that go away are deleted; `message_id` is one still being rated.
    fn forget_examples(
        &self,
        c: &mut Character,
        replies: &[String],
        message_id: &str,
    ) -> Result<()> {
        let mut kept = Vec::new();
        for old in std::mem::take(&mut c.learned.liked_examples) {
            // The longest match is the reply itself, not one that merely ends the same way.
            let reply = replies
                .iter()
                .filter(|r| old.ends_with(&ending(r)))
                .max_by_key(|r| r.len());
            let example = match reply {
                Some(reply) => self.example_from_elsewhere(&c.id, reply, message_id)?,
                None => Some(old),
            };
            kept.extend(example.filter(|e| !kept.contains(e)));
        }
        c.learned.liked_examples = kept;
        Ok(())
    }

    fn example_from_elsewhere(
        &self,
        character_id: &str,
        reply: &str,
        message_id: &str,
    ) -> Result<Option<String>> {
        for f in self.list_feedback(character_id)? {
            if f.rating <= 0 || f.reply != reply || f.message_id == message_id {
                continue;
            }
            if let Ok((chat_id, index)) = self.message_position(&f.message_id) {
                let messages = self.list_messages(&chat_id)?;
                return Ok(Some(example(&messages, index, reply)));
            }
            // Its message is gone. If its chat is known to be another one, the words are enough.
            if self.ratings_know_their_chat()? {
                let placed: bool = self.conn.query_row(
                    "SELECT chat_id IS NOT NULL FROM feedback WHERE id = ?1",
                    [&f.id],
                    |r| r.get(0),
                )?;
                if placed {
                    return Ok(Some(ending(reply)));
                }
            }
        }
        Ok(None)
    }

    /// Deletes a chat together with its rated replies and the voice examples made from them.
    pub fn delete_chat_and_ratings(&self, chat_id: &str) -> Result<()> {
        self.ensure_open()?;
        self.deleting_checked(|check| {
            let chat = self.get_chat(chat_id)?;
            let from_chat = self.from_chat()?;
            let sealed: Vec<String> = {
                let mut st = self
                    .conn
                    .prepare(&format!("SELECT reply FROM feedback WHERE {from_chat}"))?;
                let rows = st.query_map([chat_id], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let replies = sealed
                .into_iter()
                .map(|r| self.unseal(r))
                .collect::<Result<Vec<_>>>()?;
            self.conn.execute(
                &format!("DELETE FROM feedback WHERE {from_chat}"),
                [chat_id],
            )?;
            self.conn
                .execute("DELETE FROM chats WHERE id = ?1", [chat_id])?;
            if check {
                self.chat_really_gone(chat_id)?;
            }
            if !replies.is_empty() {
                let mut c = self.get_character(&chat.character_id)?;
                self.forget_examples(&mut c, &replies, "")?;
                self.save_character(c)?;
            }
            self.clean_defaults()
        })
    }

    /// Saves a character's settings as the starting point for new ones.
    pub fn set_defaults(&self, c: Character) -> Result<()> {
        self.deleting(|| self.set_setting("character_defaults", &c.into_defaults()))
    }

    /// Version 0.3.0 kept a full copy of the character as defaults, liked replies included.
    /// This reduces such a copy to the settings it is for. Skipped while the vault is locked.
    pub(super) fn clean_defaults(&self) -> Result<()> {
        if self.ensure_open().is_err() {
            return Ok(());
        }
        // A copy that can't be read is of no use to anyone, but it isn't ours to judge here.
        let Ok(Some(saved)) = self.get_setting::<Character>("character_defaults") else {
            return Ok(());
        };
        let clean = saved.clone().into_defaults();
        if serde_json::to_string(&saved)? != serde_json::to_string(&clean)? {
            self.set_setting("character_defaults", &clean)?;
        }
        Ok(())
    }
}
