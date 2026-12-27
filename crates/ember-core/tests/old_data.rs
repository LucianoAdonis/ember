//! Starting with files in a bad state, and data from version 0.3.0. Everything here is made up.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ember_core::character::Character;
use ember_core::chat::{Role, Scenario};
use ember_core::store::Store;
use rusqlite::Connection;

fn tmp() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ember-old-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("ember.db")
}

fn mia(s: &Store) -> Character {
    s.save_character(Character {
        name: "Mia".into(),
        age: 27,
        ..Default::default()
    })
    .unwrap()
}

/// Everything on disk: the database, its log and its index.
fn on_disk(path: &Path, word: &str) -> bool {
    ["db", "db-wal", "db-shm", "db-journal"].iter().any(|ext| {
        std::fs::read(path.with_extension(ext))
            .unwrap_or_default()
            .windows(word.len())
            .any(|w| w == word.as_bytes())
    })
}

/// Makes a file as 0.3.0 leaves it: ratings that don't know their chat.
fn as_030(path: &Path) {
    let raw = Connection::open(path).unwrap();
    let known: i64 = raw
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('feedback') WHERE name = 'chat_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if known > 0 {
        raw.execute_batch("ALTER TABLE feedback DROP COLUMN chat_id;")
            .unwrap();
    }
}

/// One chat with one liked reply, in a 0.3.0 file. Returns character, chat and reply ids.
fn old_file(path: &Path, vault: bool) -> (String, String, String) {
    let mut s = Store::open(path).unwrap();
    let c = mia(&s);
    let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
    s.add_message(&chat.id, Role::User, "zqx-line").unwrap();
    let m = s
        .add_message(&chat.id, Role::Character, "zqx-reply")
        .unwrap();
    s.rate_reply(&m.id, 1, "zqx-note").unwrap();
    if vault {
        s.set_passphrase(None, "hunter22").unwrap();
    }
    drop(s);
    as_030(path);
    (c.id, chat.id, m.id)
}

#[test]
fn starting_changes_nothing_and_needs_no_lock() {
    let path = tmp();
    let (character, chat, _) = old_file(&path, false);
    let before = std::fs::read(&path).unwrap();
    drop(Store::open(&path).unwrap());
    assert!(
        before == std::fs::read(&path).unwrap(),
        "start wrote to the file"
    );

    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let start = Instant::now();
    let s = Store::open(&path).unwrap();
    assert_eq!(s.list_chats(&character).unwrap().len(), 1);
    assert_eq!(s.list_messages(&chat).unwrap().len(), 2);
    assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "waited for the lock"
    );
}

#[test]
fn starts_twice_at_once_and_rates_from_both() {
    for _ in 0..20 {
        let path = tmp();
        let (_, chat, reply) = old_file(&path, false);
        let both: Vec<_> = [1, -1]
            .into_iter()
            .map(|rating| {
                let (path, reply) = (path.clone(), reply.clone());
                std::thread::spawn(move || {
                    let s = Store::open(&path).unwrap();
                    s.rate_reply(&reply, rating, "").unwrap();
                })
            })
            .collect();
        for t in both {
            t.join().unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);
    }
}

/// Root and some file systems ignore the read-only mark; then there is nothing to test.
#[test]
fn a_read_only_file_can_be_read() {
    let path = tmp();
    let (_, chat, reply) = old_file(&path, false);
    let mut mode = std::fs::metadata(&path).unwrap().permissions();
    mode.set_readonly(true);
    std::fs::set_permissions(&path, mode).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
        eprintln!("SKIPPED: this user can write to read-only files");
        return;
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.list_messages(&chat).unwrap().len(), 2);
    assert_eq!(s.rated_in_chat(&chat).unwrap().here, 1);
    assert!(s.delete_message(&reply).is_err());
    assert_eq!(s.list_messages(&chat).unwrap().len(), 2);
}

#[test]
fn damaged_ratings_block_neither_chats_nor_deleting() {
    let path = tmp();
    let (character, chat, reply) = old_file(&path, false);
    let (page, size): (i64, i64) = {
        let raw = Connection::open(&path).unwrap();
        let root = "SELECT rootpage FROM sqlite_master WHERE type = 'table' AND name = 'feedback'";
        (
            raw.query_row(root, [], |r| r.get(0)).unwrap(),
            raw.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap(),
        )
    };
    let mut bytes = std::fs::read(&path).unwrap();
    let start = ((page - 1) * size) as usize;
    bytes[start..start + size as usize].fill(0x5a);
    std::fs::write(&path, bytes).unwrap();

    let mut s = Store::open(&path).unwrap();
    assert_eq!(s.list_messages(&chat).unwrap().len(), 2);
    s.add_message(&chat, Role::User, "still works").unwrap();
    assert!(s.rated_in_chat(&chat).is_err(), "the dialog has to say so");
    assert!(s.delete_chat_and_ratings(&chat).is_err());
    assert_eq!(s.list_messages(&chat).unwrap().len(), 3, "all or nothing");
    // Known limits: these need every table.
    assert!(s.export_everything().is_err());
    assert!(s.erase_everything().is_err());
    assert_eq!(s.list_messages(&chat).unwrap().len(), 3, "all or nothing");

    s.delete_message(&reply).unwrap();
    s.delete_chat(&chat).unwrap();
    assert!(s.list_chats(&character).unwrap().is_empty());
}

#[test]
fn old_ratings_go_with_their_chat() {
    for vault in [false, true] {
        for remove_first in [false, true] {
            let path = tmp();
            let (character, chat, reply) = old_file(&path, vault);
            let mut s = Store::open(&path).unwrap();
            if vault {
                assert!(s.delete_chat_and_ratings(&chat).is_err(), "locked");
                s.unlock("hunter22").unwrap();
            }
            if remove_first {
                s.delete_message(&reply).unwrap();
            }
            let rated = s.rated_in_chat(&chat).unwrap();
            assert_eq!((rated.here, rated.unplaced), (1, 0));
            s.delete_chat_and_ratings(&chat).unwrap();
            assert!(s.list_feedback(&character).unwrap().is_empty());
            let c = s.get_character(&character).unwrap();
            assert!(c.learned.liked_examples.is_empty());
            for word in ["zqx-reply", "zqx-note", "zqx-line"] {
                assert!(!on_disk(&path, word), "{word} while Ember is open");
            }
        }
    }
}

/// Text can't be searched for in a file sealed by the vault, so this opens the vault again.
#[test]
fn nothing_deleted_is_left_inside_the_vault() {
    let path = tmp();
    let (_, chat, reply) = old_file(&path, true);
    let mut s = Store::open(&path).unwrap();
    s.unlock("hunter22").unwrap();
    s.rewind_to(&reply).unwrap();
    s.delete_chat_and_ratings(&chat).unwrap();
    assert!(!s.export_everything().unwrap().to_string().contains("zqx-"));
    s.disable_vault("hunter22").unwrap();
    assert!(!on_disk(&path, "zqx-"));
}

/// The limit: 0.3.0 deleted the reply, so nothing says which chat its rating came from.
#[test]
fn ratings_of_replies_030_deleted_are_counted_but_stay() {
    let path = tmp();
    let (character, chat, reply) = old_file(&path, false);
    // 0.3.0 also blanks what it deletes.
    let raw = Connection::open(&path).unwrap();
    raw.execute_batch("PRAGMA secure_delete = ON;").unwrap();
    raw.execute("DELETE FROM messages WHERE id = ?1", [&reply])
        .unwrap();
    drop(raw);
    let s = Store::open(&path).unwrap();
    let rated = s.rated_in_chat(&chat).unwrap();
    assert_eq!((rated.here, rated.unplaced), (0, 1));
    s.delete_chat_and_ratings(&chat).unwrap();
    assert_eq!(s.list_feedback(&character).unwrap().len(), 1);
    assert!(on_disk(&path, "zqx-reply"));
    // It goes with the character.
    s.delete_character(&character).unwrap();
    for word in ["zqx-reply", "zqx-note", "zqx-line"] {
        assert!(!on_disk(&path, word), "{word}");
    }
}

#[test]
fn going_back_to_030_and_forward_again() {
    let path = tmp();
    let (character, chat, _) = old_file(&path, false);
    let s = Store::open(&path).unwrap();
    let m = s.add_message(&chat, Role::Character, "second").unwrap();
    s.rate_reply(&m.id, 1, "").unwrap();
    drop(s);
    // What 0.3.0 runs to rate: it names its columns and knows nothing of the new one.
    let raw = Connection::open(&path).unwrap();
    let old = "INSERT INTO feedback(id, character_id, message_id, rating, note, reply, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(message_id) DO UPDATE SET rating = excluded.rating, note = excluded.note, reply = excluded.reply";
    raw.execute(
        "INSERT INTO messages(id, chat_id, seq, role, variants, active, created_at)
         VALUES ('m9', ?1, 99, 'character', '[\"third\"]', 0, '2026-12-01T10:00:00+00:00')",
        [&chat],
    )
    .unwrap();
    for (id, message, reply) in [("f9", "m9", "third"), ("f8", m.id.as_str(), "second")] {
        raw.execute(
            old,
            (
                id,
                &character,
                message,
                1,
                "",
                reply,
                "2026-12-01T10:00:00+00:00",
            ),
        )
        .unwrap();
    }
    drop(raw);

    let s = Store::open(&path).unwrap();
    assert_eq!(s.rated_in_chat(&chat).unwrap().here, 3);
    s.delete_message("m9").unwrap();
    assert_eq!(s.rated_in_chat(&chat).unwrap().here, 3);
    s.delete_chat_and_ratings(&chat).unwrap();
    assert!(s.list_feedback(&character).unwrap().is_empty());
}

/// Two chats, each with its own line answered by the same words.
fn same_reply_twice(s: &Store) -> (String, [(String, String); 2]) {
    let c = mia(s);
    let made = ["from-a", "from-b"].map(|line| {
        let chat = s.create_chat(&c.id, line, &Scenario::default()).unwrap();
        s.add_message(&chat.id, Role::User, line).unwrap();
        let m = s
            .add_message(&chat.id, Role::Character, "Hey you.")
            .unwrap();
        (chat.id, m.id)
    });
    (c.id, made)
}

fn liked(s: &Store, character: &str) -> Vec<String> {
    s.get_character(character).unwrap().learned.liked_examples
}

#[test]
fn a_reply_liked_in_two_chats_keeps_the_other_example() {
    const A: &str = "{{user}}: from-a\n{{char}}: Hey you.";
    const B: &str = "{{user}}: from-b\n{{char}}: Hey you.";
    // Whichever was liked last holds the example; deleting A must leave B's, never A's line.
    for last_a in [true, false] {
        let s = Store::in_memory().unwrap();
        let (c, [a, b]) = same_reply_twice(&s);
        let order = if last_a { [&b, &a] } else { [&a, &b] };
        for (_, reply) in order {
            s.rate_reply(reply, 1, "").unwrap();
        }
        assert_eq!(liked(&s, &c), [if last_a { A } else { B }]);
        s.delete_chat_and_ratings(&a.0).unwrap();
        assert_eq!(liked(&s, &c), [B]);
        assert_eq!(s.list_feedback(&c).unwrap().len(), 1);
        s.delete_chat_and_ratings(&b.0).unwrap();
        assert!(liked(&s, &c).is_empty());
    }
    // Taking a rating back, or turning it into a thumbs down, follows the same rule.
    for rating in [0, -1] {
        let s = Store::in_memory().unwrap();
        let (c, [a, b]) = same_reply_twice(&s);
        s.rate_reply(&b.1, 1, "").unwrap();
        s.rate_reply(&a.1, 1, "").unwrap();
        s.rate_reply(&a.1, rating, "").unwrap();
        assert_eq!(liked(&s, &c), [B]);
    }
    // A thumbs down elsewhere doesn't keep an example.
    let s = Store::in_memory().unwrap();
    let (c, [a, b]) = same_reply_twice(&s);
    s.rate_reply(&b.1, -1, "").unwrap();
    s.rate_reply(&a.1, 1, "").unwrap();
    s.delete_chat_and_ratings(&a.0).unwrap();
    assert!(liked(&s, &c).is_empty());
}

#[test]
fn rating_another_version_replaces_the_example() {
    let s = Store::in_memory().unwrap();
    let (c, [a, _]) = same_reply_twice(&s);
    s.rate_reply(&a.1, 1, "").unwrap();
    s.add_variant(&a.1, "Hello again.").unwrap();
    s.rate_reply(&a.1, 1, "").unwrap();
    assert_eq!(liked(&s, &c), ["{{user}}: from-a\n{{char}}: Hello again."]);
    s.edit_message(&a.1, "Edited later.").unwrap();
    s.delete_chat_and_ratings(&a.0).unwrap();
    assert!(liked(&s, &c).is_empty());
}

#[test]
fn defaults_hold_settings_and_no_one() {
    let path = tmp();
    let s = Store::open(&path).unwrap();
    let mut c = mia(&s);
    c.tagline = "zqx-sheet".into();
    c.personality.likes = vec!["zqx-like".into()];
    c.personality.neediness = 91;
    c.learned.liked_examples = vec!["{{char}}: zqx-liked".into()];
    c.learned.style_notes = "zqx-style".into();
    s.set_defaults(c.clone()).unwrap();
    assert!(!on_disk(&path, "zqx-"));
    let d: Character = s.get_setting("character_defaults").unwrap().unwrap();
    assert_eq!(d.personality.neediness, 91);

    // Pressing it again leaves nothing of 0.3.0's full copy either.
    s.set_setting("character_defaults", &c).unwrap();
    assert!(on_disk(&path, "zqx-"));
    s.set_defaults(c.clone()).unwrap();
    assert!(!on_disk(&path, "zqx-"));

    // A full copy from 0.3.0 is cleaned when a character is deleted.
    for vault in [false, true] {
        let path = tmp();
        let mut s = Store::open(&path).unwrap();
        s.set_setting("character_defaults", &c).unwrap();
        if vault {
            s.set_passphrase(None, "hunter22").unwrap();
        }
        let gone = mia(&s);
        s.delete_character(&gone.id).unwrap();
        let d: Character = s.get_setting("character_defaults").unwrap().unwrap();
        assert_eq!(d.personality.neediness, 91);
        assert!(!serde_json::to_string(&d).unwrap().contains("zqx-"));
        assert!(!on_disk(&path, "zqx-"));
    }
}

/// The limit: a program reading the file at that moment keeps the log alive.
#[test]
fn a_reader_delays_clearing_the_log_until_the_next_deletion() {
    let path = tmp();
    let (_, chat, reply) = old_file(&path, false);
    let s = Store::open(&path).unwrap();
    let extra = s.add_message(&chat, Role::User, "zqx-late").unwrap();
    let reader = Connection::open(&path).unwrap();
    reader
        .execute_batch("BEGIN; SELECT COUNT(*) FROM messages;")
        .unwrap();
    let start = Instant::now();
    s.delete_message(&extra.id).unwrap();
    s.rate_reply(&reply, -1, "").unwrap();
    s.rate_reply(&reply, 1, "").unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "waited for the reader"
    );
    assert_eq!(
        s.list_messages(&chat).unwrap().len(),
        2,
        "deleted all the same"
    );
    assert!(on_disk(&path, "zqx-late"));
    reader.execute_batch("COMMIT;").unwrap();
    s.delete_message(&reply).unwrap();
    assert!(!on_disk(&path, "zqx-late"));
}

#[test]
fn what_also_delete_leaves_on_purpose() {
    let s = Store::in_memory().unwrap();
    let (c, [a, _]) = same_reply_twice(&s);
    s.rate_reply(&a.1, 1, "").unwrap();
    let mut mia = s.get_character(&c).unwrap();
    mia.learned.style_notes = "Says: Hey you.".into();
    s.save_character(mia).unwrap();
    s.add_memory(&c, "Leo said from-a", "", false).unwrap();
    let branch = s.branch_chat(&a.1).unwrap();
    s.delete_chat_and_ratings(&a.0).unwrap();
    assert_eq!(
        s.get_character(&c).unwrap().learned.style_notes,
        "Says: Hey you."
    );
    assert_eq!(s.list_memories(&c).unwrap().len(), 1);
    assert_eq!(s.list_messages(&branch.id).unwrap().len(), 2);
}

/// Clearing the log gives up quickly, but deleting still waits for another program's write.
#[test]
fn deleting_still_waits_for_another_write() {
    let path = tmp();
    let (_, chat, reply) = old_file(&path, false);
    let s = Store::open(&path).unwrap();
    let extra = s.add_message(&chat, Role::User, "one").unwrap();
    s.delete_message(&extra.id).unwrap();
    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        other.execute_batch("COMMIT;").unwrap();
    });
    s.delete_message(&reply).unwrap();
    writer.join().unwrap();
}

/// Overwrites the second half of the page an index or table starts on.
fn damage_half(path: &Path, name: &str) {
    let raw = Connection::open(path).unwrap();
    let (page, size): (usize, usize) = (
        raw.query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = ?1",
            [name],
            |r| r.get::<_, i64>(0),
        )
        .unwrap() as usize,
        raw.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))
            .unwrap() as usize,
    );
    drop(raw);
    let mut bytes = std::fs::read(path).unwrap();
    bytes[(page * size - size / 2)..page * size].fill(0x5a);
    std::fs::write(path, bytes).unwrap();
}

/// What the tables hold, read without indexes.
fn rows(path: &Path) -> Vec<i64> {
    let raw = Connection::open(path).unwrap();
    ["characters", "chats", "messages", "memories", "feedback"]
        .iter()
        .map(|t| {
            raw.query_row(
                &format!("SELECT COUNT(id || '') FROM {t} NOT INDEXED"),
                [],
                |r| r.get(0),
            )
            .unwrap()
        })
        .collect()
}

/// A damaged index can hide a row, so that deleting it removes nothing and SQLite reports success.
#[test]
fn a_deletion_that_missed_something_is_an_error_and_changes_nothing() {
    type Delete = fn(&Store, &[String; 4]) -> ember_core::error::Result<()>;
    let cases: [(&str, Delete); 9] = [
        ("sqlite_autoindex_characters_1", |s, i| {
            s.delete_character(&i[0])
        }),
        ("sqlite_autoindex_chats_1", |s, i| s.delete_chat(&i[1])),
        ("sqlite_autoindex_chats_1", |s, i| {
            s.delete_chat_and_ratings(&i[1])
        }),
        ("sqlite_autoindex_messages_1", |s, i| {
            s.delete_message(&i[2])
        }),
        ("sqlite_autoindex_messages_1", |s, i| s.rewind_to(&i[2])),
        ("sqlite_autoindex_memories_1", |s, i| s.delete_memory(&i[3])),
        ("messages_chat", |s, i| s.delete_chat(&i[1])),
        ("messages_chat", |s, i| s.rewind_to(&i[2])),
        ("messages_chat", |s, i| s.delete_character(&i[0])),
    ];
    for (n, (index, delete)) in cases.into_iter().enumerate() {
        let path = tmp();
        let s = Store::open(&path).unwrap();
        let mut all = Vec::new();
        for _ in 0..8 {
            let c = mia(&s);
            let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
            let m = s.add_message(&chat.id, Role::User, "one").unwrap();
            for _ in 0..4 {
                s.add_message(&chat.id, Role::User, "more").unwrap();
            }
            let memory = s.add_memory(&c.id, "fact", "", false).unwrap();
            all.push([c.id, chat.id, m.id, memory.id]);
        }
        drop(s);
        damage_half(&path, index);
        let before = rows(&path);
        let s = Store::open(&path).unwrap();
        let mut refused = 0;
        for ids in &all {
            let had = rows(&path);
            match delete(&s, ids) {
                Err(_) => {
                    refused += 1;
                    assert_eq!(
                        rows(&path),
                        had,
                        "case {n}: a refused deletion changed something"
                    );
                }
                Ok(()) => assert_ne!(rows(&path), had, "case {n}: nothing was deleted"),
            }
        }
        assert!(refused > 0, "case {n}: {before:?}, the damage was not hit");
    }
}

/// The check must not get in the way when some other chat's messages are the damaged ones.
#[test]
fn damage_in_another_chat_does_not_stop_a_deletion() {
    let path = tmp();
    let s = Store::open(&path).unwrap();
    let c = mia(&s);
    let long = "words ".repeat(300);
    let chats: Vec<_> = (0..10)
        .map(|_| {
            let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
            for _ in 0..10 {
                s.add_message(&chat.id, Role::User, &long).unwrap();
            }
            chat.id
        })
        .collect();
    drop(s);
    // The page that holds a message in the middle, found by its id.
    let raw = Connection::open(&path).unwrap();
    let id: String = raw
        .query_row(
            "SELECT id FROM messages WHERE chat_id = ?1 AND seq = (SELECT MAX(seq) FROM messages WHERE chat_id = ?1)",
            [&chats[5]],
            |r| r.get(0),
        )
        .unwrap();
    let size: i64 = raw.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    drop(raw);
    let mut bytes = std::fs::read(&path).unwrap();
    for page in bytes.chunks_mut(size as usize) {
        // 13 marks a table page; the id is in an index page as well.
        if page[0] == 13 && page.windows(id.len()).any(|w| w == id.as_bytes()) {
            page.fill(0x5a);
        }
    }
    std::fs::write(&path, bytes).unwrap();

    let s = Store::open(&path).unwrap();
    s.delete_chat(&chats[0]).unwrap();
    s.delete_chat(&chats[9]).unwrap();
    assert_eq!(s.list_chats(&c.id).unwrap().len(), 8);
    assert!(s.list_messages(&chats[0]).unwrap().is_empty());
}

/// The model takes a while; what the user deletes meanwhile must not return in its summary.
#[test]
fn a_late_summary_does_not_bring_back_deleted_text() {
    type Change = fn(&Store, &str, &[String]);
    let changes: [(&str, Change, bool); 7] = [
        ("nothing", |_, _, _| {}, true),
        (
            "a new message",
            |s, chat, _| drop(s.add_message(chat, Role::User, "new").unwrap()),
            true,
        ),
        (
            "rewind past it",
            |s, _, m| s.rewind_to(&m[5]).unwrap(),
            true,
        ),
        ("rewind", |s, _, m| s.rewind_to(&m[1]).unwrap(), false),
        (
            "delete one",
            |s, _, m| s.delete_message(&m[2]).unwrap(),
            false,
        ),
        (
            "edit one",
            |s, _, m| drop(s.edit_message(&m[2], "changed").unwrap()),
            false,
        ),
        (
            "own summary",
            |s, chat, _| s.set_summary(chat, 6, "mine").unwrap(),
            false,
        ),
    ];
    for vault in [false, true] {
        for before in [None, Some((1, "earlier".to_string()))] {
            for (what, change, kept) in changes {
                let mut s = Store::in_memory().unwrap();
                if vault {
                    s.set_passphrase(None, "hunter22").unwrap();
                }
                let c = mia(&s);
                let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap().id;
                let ids: Vec<String> = (0..6)
                    .map(|i| {
                        s.add_message(&chat, Role::User, &format!("text {i}"))
                            .unwrap()
                            .id
                    })
                    .collect();
                if let Some((upto, text)) = &before {
                    s.set_summary(&chat, *upto, text).unwrap();
                }
                let from = before.as_ref().map_or(0, |b| b.0);
                let read = s.list_messages(&chat).unwrap()[from..4].to_vec();
                change(&s, &chat, &ids);
                let was = s.get_summary(&chat).unwrap();
                let saved = s
                    .finish_summary(&chat, &before, from, &read, "late")
                    .unwrap();
                assert_eq!(saved, kept, "{what}");
                let now = s.get_summary(&chat).unwrap();
                assert_eq!(
                    now,
                    if kept { Some((4, "late".into())) } else { was },
                    "{what}"
                );
            }
        }
    }
    // The whole chat is gone.
    let s = Store::in_memory().unwrap();
    let c = mia(&s);
    let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap().id;
    s.add_message(&chat, Role::User, "text").unwrap();
    let read = s.list_messages(&chat).unwrap();
    s.delete_chat(&chat).unwrap();
    assert!(!s.finish_summary(&chat, &None, 0, &read, "late").unwrap());
}
