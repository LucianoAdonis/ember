//! Measures how much of a long chat's past is in front of the model when it's asked about,
//! and how much of each prompt a local engine has to read again.
//!
//! Uses LoCoMo (https://github.com/snap-research/locomo): ten conversations of 369 to 689
//! messages over months, with questions and the messages that answer them. The data is
//! CC BY-NC 4.0, so it isn't part of this repository:
//!
//!   curl -LO https://raw.githubusercontent.com/snap-research/locomo/main/data/locomo10.json
//!   cargo run --release -p ember-core --example memory_eval -- locomo10.json
//!
//! No model runs here. "Evidence" is counted as present when the message that answers the
//! question, or a fact noted from it, is in the prompt. That is the most a model could get
//! right, not what one does get right.

use std::collections::HashMap;

use chrono::{Local, NaiveDateTime, TimeZone};
use ember_core::character::Character;
use ember_core::chat::{Memory, Message, Role, Scenario, UserProfile};
use ember_core::context;
use ember_core::prompt::{estimate_tokens, PromptInput};
use serde_json::Value;

struct Talk {
    user: String,
    character: Character,
    history: Vec<Message>,
    facts: Vec<(Memory, Vec<String>)>,
    /// (question, ids of the messages that answer it)
    questions: Vec<(String, Vec<String>)>,
}

fn message(id: &str, role: Role, text: &str, at: &str) -> Message {
    Message {
        id: id.into(),
        chat_id: "c".into(),
        role,
        variants: vec![text.into()],
        active: 0,
        created_at: at.into(),
    }
}

/// "1:56 pm on 8 May, 2023"
fn when(s: &str) -> String {
    NaiveDateTime::parse_from_str(&s.to_uppercase(), "%I:%M %p ON %d %B, %Y")
        .ok()
        .and_then(|t| Local.from_local_datetime(&t).single())
        .map(|t| t.to_rfc3339())
        .unwrap_or_default()
}

fn ids(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => s
            .split([';', ',', ' '])
            .filter(|x| x.starts_with('D') && x.contains(':'))
            .map(str::to_string)
            .collect(),
        Value::Array(a) => a.iter().flat_map(ids).collect(),
        _ => Vec::new(),
    }
}

fn load(path: &str) -> Vec<Talk> {
    let raw: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    raw.iter()
        .map(|d| {
            let conv = &d["conversation"];
            let user = conv["speaker_a"].as_str().unwrap().to_string();
            let name = conv["speaker_b"].as_str().unwrap().to_string();
            let mut history = Vec::new();
            let mut facts = Vec::new();
            for n in 1.. {
                let Some(turns) = conv[format!("session_{n}")].as_array() else {
                    if conv.get(format!("session_{n}_date_time")).is_none() {
                        break;
                    }
                    continue;
                };
                let at = when(
                    conv[format!("session_{n}_date_time")]
                        .as_str()
                        .unwrap_or(""),
                );
                for t in turns {
                    let role = if t["speaker"] == user.as_str() {
                        Role::User
                    } else {
                        Role::Character
                    };
                    let id = t["dia_id"].as_str().unwrap();
                    history.push(message(id, role, t["text"].as_str().unwrap_or(""), &at));
                }
                let notes = d["observation"][format!("session_{n}_observation")].as_object();
                for (_, list) in notes.into_iter().flatten() {
                    for f in list.as_array().into_iter().flatten() {
                        let from = ids(&f[1]);
                        facts.push((
                            Memory {
                                id: format!("f{}", facts.len()),
                                text: f[0].as_str().unwrap_or("").into(),
                                created_at: at.clone(),
                                source_message_id: from.first().cloned(),
                                ..Default::default()
                            },
                            from,
                        ));
                    }
                }
            }
            facts.reverse(); // newest first, like the store
            let known: Vec<&str> = history.iter().map(|m| m.id.as_str()).collect();
            let questions = d["qa"]
                .as_array()
                .unwrap()
                .iter()
                // Category 5 asks about things that never happened.
                .filter(|q| q["category"] != 5)
                .map(|q| {
                    (
                        q["question"].as_str().unwrap().to_string(),
                        ids(&q["evidence"]),
                    )
                })
                .filter(|(_, e)| !e.is_empty() && e.iter().all(|x| known.contains(&x.as_str())))
                .collect();
            Talk {
                user,
                character: Character {
                    name,
                    age: 30,
                    ..Default::default()
                },
                history,
                facts,
                questions,
            }
        })
        .collect()
}

/// (messages, message texts) for one reply.
fn prompt(t: &Talk, c: &Character, history: &[Message], memories: &[Memory]) -> Vec<String> {
    let user = UserProfile {
        name: t.user.clone(),
        ..Default::default()
    };
    let scenario = Scenario::default();
    context::build(&PromptInput {
        character: c,
        user: &user,
        scenario: &scenario,
        memories,
        history,
        now: Local::now(),
        last_seen: None,
        summary: None,
    })
    .messages
    .into_iter()
    .map(|m| m.content)
    .collect()
}

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sized(t: &Talk, ctx: u32) -> Character {
    let mut c = t.character.clone();
    c.model.context_tokens = ctx;
    if let Ok(s) = std::env::var("SHARE") {
        c.consistency.memory_share = s.parse().unwrap();
    }
    c
}

/// Share of questions with all, and with any, of their evidence in the prompt.
fn evidence(talks: &[Talk], ctx: u32, with_facts: bool) -> (f64, f64, f64) {
    let (mut all, mut any, mut n, mut tokens) = (0, 0, 0, 0u64);
    for t in talks {
        let c = sized(t, ctx);
        let memories: Vec<Memory> = if with_facts {
            t.facts.iter().map(|f| f.0.clone()).collect()
        } else {
            Vec::new()
        };
        let by_id: HashMap<&str, String> = t
            .history
            .iter()
            .map(|m| (m.id.as_str(), flat(m.text())))
            .collect();
        for (q, ev) in &t.questions {
            let mut h = t.history.clone();
            h.push(message("q", Role::User, q, &Local::now().to_rfc3339()));
            let p = prompt(t, &c, &h, &memories);
            tokens += p.iter().map(|x| estimate_tokens(x) as u64).sum::<u64>();
            let text = flat(&p.join("\n"));
            let hits = ev
                .iter()
                .filter(|id| {
                    // A quote may be cut around the relevant part; 60 characters in a row count.
                    let m = &by_id[id.as_str()];
                    let whole = text.contains(m.as_str());
                    let part = || {
                        let ch: Vec<char> = m.chars().collect();
                        ch.len() > 280
                            && ch
                                .windows(60)
                                .step_by(20)
                                .any(|w| text.contains(&w.iter().collect::<String>()))
                    };
                    let noted = || {
                        with_facts
                            && t.facts
                                .iter()
                                .any(|(f, from)| from.contains(id) && text.contains(&flat(&f.text)))
                    };
                    whole || part() || noted()
                })
                .count();
            n += 1;
            all += (hits == ev.len()) as usize;
            any += (hits > 0) as usize;
        }
    }
    let n = n as f64;
    (all as f64 / n, any as f64 / n, tokens as f64 / n)
}

/// Plays a chat message by message. Returns the share of each prompt, once the chat is longer
/// than the context, that differs from the prompt before it and so has to be read again.
fn reread(talks: &[Talk], ctx: u32) -> (f64, f64) {
    let (mut again, mut total, mut n) = (0u64, 0u64, 0u64);
    for t in talks {
        let c0 = sized(t, ctx);
        let mut before = String::new();
        let memories: Vec<Memory> = t.facts.iter().map(|f| f.0.clone()).collect();
        for i in 1..=t.history.len() {
            if t.history[i - 1].role != Role::User {
                continue;
            }
            let mut c = c0.clone();
            // Feelings move a little after every reply, as they do in the app.
            c.relationship.affection = 40 + (i % 20) as u8;
            let known: Vec<Memory> = memories
                .iter()
                .filter(|m| m.created_at <= t.history[i - 1].created_at)
                .cloned()
                .collect();
            let p = prompt(t, &c, &t.history[..i], &known).join("\u{1}");
            if i > t.history.len() / 2 {
                let same = p
                    .bytes()
                    .zip(before.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                again += (p.len() - same) as u64;
                total += p.len() as u64;
                n += 1;
            }
            before = p;
        }
    }
    (again as f64 / total as f64, again as f64 / 4.0 / n as f64)
}

fn main() {
    let path = std::env::args().nth(1).expect("path to locomo10.json");
    let talks = load(&path);
    let q: usize = talks.iter().map(|t| t.questions.len()).sum();
    println!("{} chats, {q} questions", talks.len());
    println!("context  facts  all evidence  some evidence  prompt tokens  re-read per reply");
    for ctx in [4096, 8192, 16384] {
        let (share, tokens) = reread(&talks, ctx);
        for facts in [false, true] {
            let (all, any, size) = evidence(&talks, ctx, facts);
            println!(
                "{ctx:>7}  {:>5}  {:>11.1}%  {:>12.1}%  {size:>13.0}  {:>8.0}% ({tokens:.0} tokens)",
                if facts { "yes" } else { "no" },
                all * 100.0,
                any * 100.0,
                share * 100.0
            );
        }
    }
}
