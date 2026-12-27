//! Upgrades databases written by the real version 0.3.0, also while other programs hold them.
//! Skipped unless asked for. `EMBER_030_DIR` names a folder made by
//! `.github/windows-test/write_030.rs`; each test works on its own copy:
//!
//!   EMBER_030_DIR=... cargo test -p ember-core --test from_030 -- --ignored
use std::path::{Path, PathBuf};

use ember_core::character::Character;
use ember_core::chat::Role;
use ember_core::store::Store;
use rusqlite::Connection;

const PASS: &str = "hunter22";

fn copy_of(name: &str) -> PathBuf {
    let from = PathBuf::from(std::env::var("EMBER_030_DIR").expect("EMBER_030_DIR")).join(name);
    let dir = std::env::temp_dir().join(format!("ember-030-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ember.db");
    std::fs::copy(from, &path).unwrap();
    // Proof that this really is an old file, so no test here passes on a new one.
    let raw = Connection::open(&path).unwrap();
    for (table, column) in [("memories", "retired_at"), ("feedback", "chat_id")] {
        let sql = "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2";
        let known: i64 = raw.query_row(sql, [table, column], |r| r.get(0)).unwrap();
        assert_eq!(known, 0, "{table}.{column} is already there");
    }
    drop(raw);
    path
}

fn on_disk(path: &Path, word: &str) -> bool {
    ["db", "db-wal", "db-shm", "db-journal"].iter().any(|ext| {
        std::fs::read(path.with_extension(ext))
            .unwrap_or_default()
            .windows(word.len())
            .any(|w| w == word.as_bytes())
    })
}

/// Everything version 0.3.0 saved is there. Returns the character and the chat.
fn all_there(s: &Store) -> (Character, String) {
    let c = s.list_characters().unwrap().remove(0);
    assert_eq!((c.name.as_str(), c.age), ("Mia Ravenscroft", 27));
    assert_eq!(c.tagline, "zqx-sheet");
    let chat = s.list_chats(&c.id).unwrap().remove(0);
    assert_eq!(chat.title, "zqx-title");
    let texts: Vec<_> = s
        .list_messages(&chat.id)
        .unwrap()
        .iter()
        .map(|m| m.text().to_string())
        .collect();
    assert_eq!(texts, ["zqx-user", "zqx-reply"]);
    let memory = s.list_memories(&c.id).unwrap().remove(0);
    assert_eq!((memory.text.as_str(), memory.pinned), ("zqx-memory", true));
    let summary = s.get_summary(&chat.id).unwrap();
    assert_eq!(summary, Some((1, "zqx-summary".to_string())));
    assert_eq!(s.list_feedback(&c.id).unwrap()[0].note, "zqx-note");
    (c, chat.id)
}

#[test]
#[ignore = "needs files from version 0.3.0"]
fn upgrades_and_keeps_everything() {
    for (name, vault) in [("plain.db", false), ("vault.db", true)] {
        let path = copy_of(name);
        for start in 0..2 {
            let mut s = Store::open(&path).unwrap();
            if vault {
                assert!(s.list_characters().is_err(), "locked");
                s.unlock(PASS).unwrap();
            }
            let (c, _) = all_there(&s);
            assert_eq!(s.list_memories(&c.id).unwrap().len(), 1 + start);
            s.add_memory(&c.id, "Leo has a dog", "", false).unwrap();
        }
    }
}

#[test]
#[ignore = "needs files from version 0.3.0"]
fn a_chat_and_its_ratings_can_be_deleted_after_the_upgrade() {
    for (name, vault) in [("plain.db", false), ("vault.db", true)] {
        let path = copy_of(name);
        let mut s = Store::open(&path).unwrap();
        if vault {
            s.unlock(PASS).unwrap();
        }
        let (c, chat) = all_there(&s);
        s.delete_chat_and_ratings(&chat).unwrap();
        assert!(s.list_chats(&c.id).unwrap().is_empty());
        assert!(s.list_feedback(&c.id).unwrap().is_empty());
        if vault {
            // Sealed text can't be searched for, so look at it opened.
            s.disable_vault(PASS).unwrap();
        }
        for word in ["zqx-title", "zqx-user", "zqx-reply", "zqx-note"] {
            assert!(!on_disk(&path, word), "{name}: {word}");
        }
        assert_eq!(s.list_memories(&c.id).unwrap().len(), 1);
    }
}

#[test]
#[ignore = "needs files from version 0.3.0"]
fn opens_while_another_program_is_writing() {
    let path = copy_of("plain.db");
    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let mut s = Store::open(&path).unwrap();
    let (c, _) = all_there(&s);
    assert!(s.add_memory(&c.id, "too early", "", false).is_err());
    assert!(s.erase_everything().is_err());
    all_there(&s);

    other.execute_batch("ROLLBACK;").unwrap();
    s.add_memory(&c.id, "Leo has a dog", "", false).unwrap();
    assert_eq!(s.list_memories(&c.id).unwrap().len(), 2);
}

/// The mark works for every Windows user, administrators included, so this can't skip itself.
#[cfg(windows)]
#[test]
#[ignore = "needs files from version 0.3.0"]
fn a_read_only_file_opens_and_nothing_in_it_changes() {
    let path = copy_of("plain.db");
    let before = std::fs::read(&path).unwrap();
    let writable = std::fs::metadata(&path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&path, read_only).unwrap();

    let mut s = Store::open(&path).unwrap();
    let (c, chat) = all_there(&s);
    assert!(s.delete_chat(&chat).is_err());
    assert!(s.delete_character(&c.id).is_err());
    assert!(s.erase_everything().is_err());
    all_there(&s);
    drop(s);
    assert!(before == std::fs::read(&path).unwrap());

    std::fs::set_permissions(&path, writable).unwrap();
    let s = Store::open(&path).unwrap();
    s.delete_chat(&chat).unwrap();
    assert!(s.list_chats(&c.id).unwrap().is_empty());
}

#[test]
#[ignore = "needs files from version 0.3.0"]
fn erases_everything() {
    for name in ["plain.db", "vault.db"] {
        let path = copy_of(name);
        // Also with a locked vault: whoever forgot the passphrase can still start over.
        let mut s = Store::open(&path).unwrap();
        s.erase_everything().unwrap();
        assert!(!s.vault_status().enabled);
        assert!(s.list_characters().unwrap().is_empty());
        assert!(!on_disk(&path, "zqx-") && !on_disk(&path, "Ravenscroft"));
        // Ember goes on working in the same file.
        let c = s
            .save_character(Character {
                name: "New".into(),
                age: 30,
                ..Default::default()
            })
            .unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.list_characters().unwrap()[0].id, c.id);
    }
}

/// As with a second program that reads the database, such as a backup that opens it properly.
#[test]
#[ignore = "needs files from version 0.3.0"]
fn says_so_when_a_reader_keeps_traces_alive() {
    let path = copy_of("plain.db");
    let mut s = Store::open(&path).unwrap();
    let (_, chat) = all_there(&s);
    s.add_message(&chat, Role::User, "zqx-late").unwrap();
    let reader = Connection::open(&path).unwrap();
    reader
        .execute_batch("BEGIN; SELECT COUNT(*) FROM messages;")
        .unwrap();
    let error = s.erase_everything().unwrap_err().to_string();
    assert!(error.contains("traces may remain"), "{error}");
    assert!(s.list_characters().unwrap().is_empty());
    drop(reader);
    drop(s);
    assert!(!on_disk(&path, "zqx-"));
}

/// Windows lets a program open a file and refuse others the right to change it meanwhile.
#[cfg(windows)]
mod held_by_another_program {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    const SHARE_READ: u32 = 1;
    const SHARE_ALL: u32 = 7;

    fn hold(path: &Path, share: u32) -> std::fs::File {
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(share)
            .open(path)
            .unwrap()
    }

    /// Like an antivirus scan that lets others read only.
    #[test]
    #[ignore = "needs files from version 0.3.0"]
    fn a_scan_that_blocks_changes_loses_nothing() {
        let path = copy_of("plain.db");
        let scan = hold(&path, SHARE_READ);
        let mut s = Store::open(&path).unwrap();
        let (c, _) = all_there(&s);
        assert!(s.delete_character(&c.id).is_err());
        assert!(s.erase_everything().is_err());
        all_there(&s);
        drop((s, scan));

        let s = Store::open(&path).unwrap();
        all_there(&s);
        s.delete_character(&c.id).unwrap();
        assert!(!on_disk(&path, "zqx-") && !on_disk(&path, "Ravenscroft"));
    }

    /// Like a program that shares nothing: Ember can't start, and the data has to survive that.
    #[test]
    #[ignore = "needs files from version 0.3.0"]
    fn a_file_nobody_may_open_is_left_alone() {
        let path = copy_of("plain.db");
        let held = hold(&path, 0);
        assert!(Store::open(&path).is_err());
        drop(held);
        all_there(&Store::open(&path).unwrap());
    }

    /// Like a copy or backup that shares everything while Ember erases.
    #[test]
    #[ignore = "needs files from version 0.3.0"]
    fn erases_under_a_program_that_shares_the_file() {
        let path = copy_of("plain.db");
        let mut s = Store::open(&path).unwrap();
        let (_, chat) = all_there(&s);
        s.add_message(&chat, Role::User, "zqx-late").unwrap();
        let _db = hold(&path, SHARE_ALL);
        let _log = hold(&path.with_extension("db-wal"), SHARE_ALL);
        s.erase_everything().unwrap();
        assert!(!on_disk(&path, "zqx-") && !on_disk(&path, "Ravenscroft"));
    }
}

/// For the workflow: the database the real app was started with, after it closed.
#[test]
#[ignore = "needs a file the app has opened"]
fn the_app_upgraded_its_own_database() {
    let path = PathBuf::from(std::env::var("EMBER_APP_DB").expect("EMBER_APP_DB"));
    let raw = Connection::open(&path).unwrap();
    let version: i64 = raw
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 1, "the app didn't upgrade it");
    drop(raw);
    all_there(&Store::open(&path).unwrap());
}
