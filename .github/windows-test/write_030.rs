//! Writes the data the upgrade tests start from. The workflow compiles this file against the
//! source of version 0.3.0, so the databases are what that version really leaves behind.
//! Every person and line in it is made up.
use std::path::Path;

use ember_core::character::Character;
use ember_core::chat::{Role, Scenario};
use ember_core::store::Store;

fn write(path: &Path, vault: bool) {
    let mut s = Store::open(path).unwrap();
    let mut c = s
        .save_character(Character {
            name: "Mia Ravenscroft".into(),
            age: 27,
            tagline: "zqx-sheet".into(),
            ..Default::default()
        })
        .unwrap();
    let chat = s
        .create_chat(&c.id, "zqx-title", &Scenario::default())
        .unwrap();
    s.add_message(&chat.id, Role::User, "zqx-user").unwrap();
    let reply = s
        .add_message(&chat.id, Role::Character, "zqx-reply")
        .unwrap();
    s.add_memory(&c.id, "zqx-memory", "about you", true)
        .unwrap();
    s.set_summary(&chat.id, 1, "zqx-summary").unwrap();
    s.rate_message(&c.id, &reply.id, 1, "zqx-note", "zqx-reply")
        .unwrap();
    c.learned.liked_examples = vec!["{{user}}: zqx-user\n{{char}}: zqx-reply".into()];
    let c = s.save_character(c).unwrap();
    s.set_setting("character_defaults", &c).unwrap();
    if vault {
        s.set_passphrase(None, "hunter22").unwrap();
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("a folder to write to");
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    write(&dir.join("plain.db"), false);
    write(&dir.join("vault.db"), true);
}
