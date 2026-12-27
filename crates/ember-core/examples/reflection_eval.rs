//! Checks what a real model notes after an exchange: the facts it should learn, the ones it
//! should correct, and the small talk it should leave alone. Run it after changing the wording
//! of `prompt::reflection_request`, with the smallest model Ember should work with:
//!
//!   ollama pull qwen3:4b-instruct
//!   cargo run --release -p ember-core --example reflection_eval -- http://127.0.0.1:11434/v1 qwen3:4b-instruct
//!
//! The wording was tuned on `TUNED`. `FRESH` was written afterwards; if you ever tune on it,
//! write new ones.

use ember_core::character::{Character, ModelSettings};
use ember_core::chat::{Role, Scenario};
use ember_core::engine::{chat_once, EngineConfig, EngineKind};
use ember_core::prompt::{extract_json, reflection_request, Reflection};
use ember_core::store::Store;

enum Want {
    /// Nothing about the user was said.
    Nothing,
    /// A new fact holding one word of each group.
    Learn(&'static [&'static [&'static str]]),
    /// The first known fact is retired, or a new one holding one of these words outdates it.
    Change(&'static [&'static str]),
}
use Want::*;

type Case = (&'static [&'static str], &'static str, &'static str, Want);

#[rustfmt::skip]
const TUNED: &[Case] = &[
    (&[], "My sister Ana moved to Quito last week", "Oh wow, that's far! Do you miss her?", Learn(&[&["ana"], &["quito"]])),
    (&["Leo works at a bank", "Leo has a cat named Pixel"], "I finally quit the bank, I start at a bakery on Monday", "A bakery! I'm so proud of you.", Change(&["bakery"])),
    (&["Leo has a cat named Pixel"], "haha yeah that was funny", "You always make me laugh.", Nothing),
    (&["Leo is dating Sam", "Leo likes jazz"], "Sam and I broke up...", "I'm so sorry. Come here.", Change(&["broke", "no longer", "ended"])),
    (&["Leo lives in Lima"], "mi cumpleaños es el 4 de mayo, no lo olvides", "¡Jamás! Ya lo anoté.", Learn(&[&["4 de mayo", "4 may", "may 4"]])),
    (&[], "do you think I should get a dog?", "Yes! A big fluffy one.", Nothing),
    (&["Leo has a cat named Pixel"], "what are you up to tonight?", "Baking a lemon tart. My brother Tomás is coming over.", Nothing),
    (&["Leo's sister Ana lives in Lima"], "I promise I'll take you to the jazz bar on Friday", "It's a date then.", Learn(&[&["jazz"]])),
    (&[], "I'm allergic to peanuts btw, so careful with the cookies", "Noted! No peanuts in my kitchen.", Learn(&[&["leo", "user"], &["peanut"]])),
    (&[], "my mum's name is Rosa and she's a nurse", "She sounds lovely.", Learn(&[&["rosa"], &["nurse"]])),
    (&["Leo is learning the guitar", "Leo lives in Porto"], "I gave up on the guitar, it's just not for me", "That's okay, you tried.", Change(&["gave up", "no longer", "stopped", "quit"])),
    (&["Leo is vegetarian"], "what's your favourite film?", "Anything with a sad ending.", Nothing),
    (&["Leo has an exam on 10 January 2027"], "good night, sleep well", "Sweet dreams, you.", Nothing),
    (&[], "Mañana tengo una entrevista en un hospital", "¡Mucha suerte!", Learn(&[&["hospital"]])),
    (&["Leo lives in Lyon"], "we're moving to Marseille in March!", "The sea! I'm jealous.", Change(&["marseille"])),
    (&["Leo is vegetarian"], "kiss me", "*She leans in and kisses you softly.*", Nothing),
    (&[], "I hate horror movies, they give me nightmares", "Then no horror for us.", Learn(&[&["horror"]])),
    (&["Leo has a dog named Bruno"], "Bruno died this morning...", "Oh Leo. I'm here.", Change(&["died", "dead", "passed"])),
    (&["Leo works in a library"], "what's your dream holiday?", "A cabin by a cold lake, just me and a book.", Nothing),
    (&[], "do you have any siblings?", "Two brothers, both loud.", Nothing),
    (&["Leo plays football on Sundays"], "I got promoted to head chef today!!", "Head chef! We're celebrating.", Learn(&[&["chef"]])),
    (&["Leo works in a library"], "tomorrow I see the dentist, ugh", "Be brave for me.", Learn(&[&["dentist"]])),
    (&["Leo is married to Dana"], "the divorce with Dana is final now", "How do you feel?", Change(&["divorce"])),
    (&[], "tell me a joke", "Why did the scarecrow win a prize? It was outstanding in its field.", Nothing),
];

#[rustfmt::skip]
const FRESH: &[Case] = &[
    (&["Leo lives in Porto"], "I've been sober for two years today", "That's huge. I'm proud of you.", Learn(&[&["sober"], &["two", "2"]])),
    (&["Leo drinks coffee every morning"], "doctor says no more coffee for me :(", "Tea it is, then.", Change(&["coffee"])),
    (&[], "what did you want to be as a kid?", "A lighthouse keeper. I still kind of do.", Nothing),
    (&["Leo has a brother named Mateo"], "Mateo just had a baby girl, they called her Lucía!", "You're an uncle!", Learn(&[&["luc"]])),
    (&["Leo is saving for a motorbike"], "I bought it!! the motorbike is in the garage", "Take me for a ride.", Change(&["bought", "owns", "has a motorbike"])),
    (&["Leo is vegetarian"], "*sits down next to you* it's so cold out here", "*She shares her scarf with you.*", Nothing),
    (&[], "je travaille de nuit comme infirmier", "Alors je t'écrirai tard.", Learn(&[&["infirmier", "nurse"]])),
    (&["Leo has a cat named Pixel"], "ok ok you win", "I always do.", Nothing),
    (&["Leo lives with a roommate named Tom"], "Tom moved out, I finally have the flat to myself", "No more dirty dishes!", Change(&["moved out", "alone", "himself", "themself", "to themselves"])),
    (&[], "do you like the beach or the mountains?", "Mountains. The beach gets sand in my books.", Nothing),
    (&["Leo plays the piano"], "my first concert is on 20 February, I'm terrified", "I'll be in the front row.", Learn(&[&["concert"], &["20", "february"]])),
    (&["Leo likes jazz"], "can you tell me more about that?", "About the bakery? It was my grandmother's.", Nothing),
];

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(url), Some(model)) = (args.next(), args.next()) else {
        eprintln!("usage: reflection_eval <engine url ending in /v1> <model>");
        std::process::exit(2);
    };
    let cfg = EngineConfig {
        id: "eval".into(),
        name: "eval".into(),
        kind: EngineKind::Ollama,
        base_url: url,
        api_key: String::new(),
        default_model: model,
        region: String::new(),
    };
    // As the app asks, but always the same answer for the same prompt.
    let settings = ModelSettings {
        temperature: 0.0,
        max_tokens: 350,
        ..Default::default()
    };
    for (name, cases) in [("tuned", TUNED), ("fresh", FRESH)] {
        let (mut noted, mut to_note, mut quiet, mut to_ignore) = (0, 0, 0, 0);
        for (known, said, reply, want) in cases {
            let store = Store::in_memory().expect("store");
            let mia = store
                .save_character(Character {
                    name: "Mia".into(),
                    age: 26,
                    ..Default::default()
                })
                .expect("character");
            let chat = store
                .create_chat(&mia.id, "", &Scenario::default())
                .expect("chat");
            let msg = store
                .add_message(&chat.id, Role::User, said)
                .expect("message");
            let known: Vec<_> = known
                .iter()
                .map(|k| store.add_memory(&mia.id, k, "", false).expect("memory"))
                .collect();
            let req = reflection_request(&mia, "Leo", said, reply, &known);
            let answer = match chat_once(&cfg, &req, &settings).await {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("the engine failed: {e}");
                    std::process::exit(1);
                }
            };
            let Some(mut r) =
                extract_json(&answer).and_then(|v| serde_json::from_value::<Reflection>(v).ok())
            else {
                println!("unreadable  {said}\n            {answer}");
                match want {
                    Nothing => to_ignore += 1,
                    _ => to_note += 1,
                }
                continue;
            };
            r.drop_facts_about(&mia.name, "Leo");
            store
                .apply_reflection(&mia.id, &msg.id, &known, &r)
                .expect("apply");
            let now = store.list_memories(&mia.id).expect("memories");
            let new: Vec<String> = now
                .iter()
                .filter(|m| known.iter().all(|k| k.text != m.text))
                .map(|m| m.text.clone())
                .collect();
            let has = |words: &[&str]| {
                new.iter()
                    .any(|n| words.iter().any(|w| n.to_lowercase().contains(w)))
            };
            let first_gone = known
                .first()
                .is_some_and(|k| now.iter().all(|m| m.text != k.text));
            let ok = match want {
                Nothing => new.is_empty() && now.len() == known.len(),
                Learn(groups) => groups.iter().all(|g| has(g)),
                Change(words) => first_gone || has(words),
            };
            match want {
                Nothing => {
                    to_ignore += 1;
                    quiet += ok as u32;
                }
                _ => {
                    to_note += 1;
                    noted += ok as u32;
                }
            }
            println!(
                "{}  {said}\n        new {new:?}, retired {}",
                if ok { "ok    " } else { "WRONG " },
                known.len()
                    - now
                        .iter()
                        .filter(|m| known.iter().any(|k| k.text == m.text))
                        .count(),
            );
        }
        println!("== {name}: noted {noted} of {to_note}, left alone {quiet} of {to_ignore}\n");
    }
}
