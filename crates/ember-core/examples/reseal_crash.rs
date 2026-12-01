//! fill <db> <n> | enable <db> <pass> | rekey <db> <old> <new> | check <db> <pass...>
use ember_core::character::Character;
use ember_core::chat::{Role, Scenario};
use ember_core::store::Store;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = Path::new(&a[2]);
    match a[1].as_str() {
        "fill" => {
            let s = Store::open(p).unwrap();
            let c = s
                .save_character(Character {
                    name: "Mia".into(),
                    age: 27,
                    ..Default::default()
                })
                .unwrap();
            let chat = s.create_chat(&c.id, "Date", &Scenario::default()).unwrap();
            let n: usize = a[3].parse().unwrap();
            let long = "x".repeat(400);
            for i in 0..n {
                s.add_message(&chat.id, Role::User, &format!("msg {i} {long}"))
                    .unwrap();
            }
        }
        "enable" => {
            let mut s = Store::open(p).unwrap();
            eprintln!("start");
            s.set_passphrase(None, &a[3]).unwrap();
            eprintln!("done");
        }
        "rekey" => {
            let mut s = Store::open(p).unwrap();
            s.unlock(&a[3]).unwrap();
            s.set_passphrase(Some(&a[3]), &a[4]).unwrap();
        }
        "check" => {
            let mut s = Store::open(p).unwrap();
            let st = s.vault_status();
            let mut ok_with = None;
            if st.enabled {
                for pass in &a[3..] {
                    if s.unlock(pass).is_ok() {
                        ok_with = Some(pass.clone());
                        break;
                    }
                }
            }
            let res = s.list_characters().and_then(|cs| {
                let ch = s.list_chats(&cs[0].id)?;
                s.list_messages(&ch[0].id)
            });
            match res {
                Ok(m) => println!(
                    "OK enabled={} unlocked_with={:?} msgs={}",
                    st.enabled,
                    ok_with,
                    m.len()
                ),
                Err(e) => println!(
                    "LOST enabled={} unlocked_with={:?} err={e}",
                    st.enabled, ok_with
                ),
            }
        }
        _ => unreachable!(),
    }
}
