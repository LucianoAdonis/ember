//! Privacy and durability checks (t08). Several of these document CURRENT behaviour
//! that is a finding; names starting with `finding_` assert the problem exists.
use ember_core::character::Character;
use ember_core::chat::{Role, Scenario};
use ember_core::engine::presets;
use ember_core::store::Store;
use rusqlite::Connection;
use std::path::PathBuf;

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("ember-t08-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d.join("ember.db")
}
fn has(b: &[u8], n: &str) -> bool {
    b.windows(n.len()).any(|w| w == n.as_bytes())
}
fn mia(s: &Store) -> Character {
    s.save_character(Character {
        name: "Mia".into(),
        age: 27,
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn finding_metadata_readable_while_vault_on() {
    let p = tmp();
    {
        let mut s = Store::open(&p).unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        for i in 0..7 {
            s.add_message(
                &chat.id,
                if i % 2 == 0 {
                    Role::User
                } else {
                    Role::Character
                },
                "x",
            )
            .unwrap();
        }
        s.add_memory(&c.id, "secret fact", "health condition", false)
            .unwrap();
        s.set_passphrase(None, "hunter22").unwrap();
    }
    let raw = Connection::open(&p).unwrap();
    let cat: String = raw
        .query_row("SELECT category FROM memories", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        cat, "health condition",
        "memory category is stored in clear"
    );
    let n: i64 = raw
        .query_row("SELECT COUNT(*) FROM messages WHERE role='user'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(n, 4, "per-chat message counts and roles readable");
    let ts: String = raw
        .query_row("SELECT MAX(created_at) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert!(
        ts.contains('T') && (ts.contains('+') || ts.contains('-')),
        "local timestamps with UTC offset readable: {ts}"
    );
}

#[test]
fn finding_api_keys_plaintext_without_vault() {
    let p = tmp();
    {
        let s = Store::open(&p).unwrap();
        let mut e = presets();
        e[0].api_key = "sk-THISISAKEY".into();
        s.set_setting("engines", &e).unwrap();
    }
    assert!(has(&std::fs::read(&p).unwrap(), "sk-THISISAKEY"));
}

#[test]
fn finding_deleting_chat_keeps_rated_reply_text() {
    let s = Store::in_memory().unwrap();
    let c = mia(&s);
    let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
    let m = s
        .add_message(&chat.id, Role::Character, "PRIVATE REPLY")
        .unwrap();
    s.rate_message(&c.id, &m.id, 1, "loved it", "PRIVATE REPLY")
        .unwrap();
    s.delete_chat(&chat.id).unwrap();
    let f = s.list_feedback(&c.id).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(
        f[0].reply, "PRIVATE REPLY",
        "deleted chat's text survives in feedback"
    );
}

#[test]
fn deleting_character_cascades() {
    let s = Store::in_memory().unwrap();
    let c = mia(&s);
    let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
    let m = s.add_message(&chat.id, Role::Character, "r").unwrap();
    s.add_memory(&c.id, "m", "", false).unwrap();
    s.rate_message(&c.id, &m.id, 1, "", "r").unwrap();
    s.set_summary(&chat.id, 1, "sum").unwrap();
    s.set_setting("character_defaults", &s.get_character(&c.id).unwrap())
        .unwrap();
    s.delete_character(&c.id).unwrap();
    assert!(s.list_chats(&c.id).unwrap().is_empty());
    assert!(s.list_memories(&c.id).unwrap().is_empty());
    assert!(s.list_feedback(&c.id).unwrap().is_empty());
    assert!(s.get_summary(&chat.id).unwrap().is_none());
    assert!(s.list_messages(&chat.id).unwrap().is_empty());
    // ...but a copy saved with "Use as defaults" survives (finding).
    let d: Option<Character> = s.get_setting("character_defaults").unwrap();
    assert_eq!(d.unwrap().name, "Mia");
}

#[test]
fn finding_one_damaged_row_hides_whole_chat() {
    let p = tmp();
    let (cid, chat_id) = {
        let mut s = Store::open(&p).unwrap();
        let c = mia(&s);
        let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
        for _ in 0..50 {
            s.add_message(&chat.id, Role::User, "fine").unwrap();
        }
        s.set_passphrase(None, "hunter22").unwrap();
        (c.id, chat.id)
    };
    {
        let raw = Connection::open(&p).unwrap();
        // flip one character in one sealed message (bit rot, bad sync, partial restore)
        raw.execute("UPDATE messages SET variants = substr(variants,1,20) || 'A' || substr(variants,22) WHERE seq = 10", []).unwrap();
    }
    let mut s = Store::open(&p).unwrap();
    s.unlock("hunter22").unwrap();
    let e = s.list_messages(&chat_id).unwrap_err().to_string();
    assert!(e.contains("Wrong passphrase"), "misleading error: {e}");
    assert_eq!(s.list_chats(&cid).unwrap().len(), 1);
}

#[test]
fn finding_no_schema_version() {
    let p = tmp();
    drop(Store::open(&p).unwrap());
    let v: i64 = Connection::open(&p)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        v, 0,
        "no schema version recorded; future ALTERs have nothing to key on"
    );
}

#[test]
fn finding_deleted_plaintext_lingers_in_wal_while_running() {
    let p = tmp();
    let s = Store::open(&p).unwrap();
    let c = mia(&s);
    let chat = s.create_chat(&c.id, "t", &Scenario::default()).unwrap();
    let m = s
        .add_message(&chat.id, Role::User, "DELETE-ME-XYZ")
        .unwrap();
    s.delete_message(&m.id).unwrap();
    let wal = std::fs::read(p.with_extension("db-wal")).unwrap_or_default();
    let db = std::fs::read(&p).unwrap();
    assert!(
        has(&wal, "DELETE-ME-XYZ") || has(&db, "DELETE-ME-XYZ"),
        "expected leftover"
    );
    drop(s);
    let wal = std::fs::read(p.with_extension("db-wal")).unwrap_or_default();
    assert!(
        !has(&std::fs::read(&p).unwrap(), "DELETE-ME-XYZ") && !has(&wal, "DELETE-ME-XYZ"),
        "gone after clean close"
    );
}

#[test]
fn wrong_passphrase_has_no_throttle() {
    let p = tmp();
    let mut s = Store::open(&p).unwrap();
    mia(&s);
    s.set_passphrase(None, "hunter22").unwrap();
    s.lock();
    let t = std::time::Instant::now();
    for i in 0..5 {
        assert!(s.unlock(&format!("guess{i}")).is_err());
    }
    eprintln!("5 wrong guesses took {:?}", t.elapsed());
    s.unlock("hunter22").unwrap();
    assert!(
        s.set_passphrase(Some("hunter22"), "abcd").is_ok(),
        "4-char passphrase accepted"
    );
}
