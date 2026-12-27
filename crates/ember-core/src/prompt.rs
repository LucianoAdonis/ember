//! Turns a character sheet, scenario, memories and history into chat messages.

use chrono::{DateTime, Local, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::character::{Character, Explicitness, TextingStyle};
use crate::chat::{Memory, Message, Role, Scenario, UserProfile};

/// One message in OpenAI chat format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

pub struct PromptInput<'a> {
    pub character: &'a Character,
    pub user: &'a UserProfile,
    pub scenario: &'a Scenario,
    pub memories: &'a [Memory],
    pub history: &'a [Message],
    pub now: DateTime<Local>,
    /// When the user last wrote before this message, if ever.
    pub last_seen: Option<DateTime<Local>>,
    /// Rolling summary of messages that no longer fit the context.
    pub summary: Option<&'a str>,
}

/// The messages to send, and how many history messages were left out to fit.
pub struct Built {
    pub messages: Vec<ChatMessage>,
    pub dropped: usize,
}

/// Words too common to say anything about what a memory is about.
const STOPWORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "are",
    "but",
    "not",
    "you",
    "your",
    "yours",
    "all",
    "any",
    "can",
    "had",
    "her",
    "hers",
    "him",
    "his",
    "she",
    "they",
    "them",
    "their",
    "was",
    "were",
    "one",
    "our",
    "out",
    "who",
    "how",
    "what",
    "when",
    "where",
    "why",
    "will",
    "with",
    "would",
    "could",
    "should",
    "this",
    "that",
    "these",
    "those",
    "there",
    "then",
    "than",
    "from",
    "have",
    "has",
    "been",
    "being",
    "into",
    "about",
    "just",
    "like",
    "really",
    "very",
    "much",
    "more",
    "most",
    "some",
    "also",
    "only",
    "even",
    "still",
    "here",
    "today",
    "tonight",
    "yesterday",
    "tomorrow",
    "now",
    "did",
    "does",
    "doing",
    "done",
    "get",
    "got",
    "gets",
    "going",
    "gonna",
    "want",
    "wants",
    "know",
    "think",
    "feel",
    "feels",
    "felt",
    "said",
    "says",
    "say",
    "tell",
    "told",
    "make",
    "made",
    "let",
    "lets",
    "too",
    "yes",
    "yeah",
    "okay",
    "well",
    "its",
    "it's",
    "i'm",
    "you're",
    "don't",
    "didn't",
    "can't",
    "that's",
    "she's",
    "he's",
    "user",
    "char",
    "time",
    "thing",
    "things",
    "something",
    "anything",
    "everything",
    "always",
    "never",
    "maybe",
    "little",
    "lot",
    "bit",
    "good",
    "great",
    "nice",
    "day",
    "way",
    "back",
    "over",
    "after",
    "before",
    "again",
    "because",
    "while",
    "which",
    "each",
    "other",
    "own",
    "same",
];

/// Everyday synonyms, so "kitty" finds the memory about the cat.
const SYNONYMS: &[(&str, &str)] = &[
    ("kitty", "cat"),
    ("kitten", "cat"),
    ("puppy", "dog"),
    ("doggo", "dog"),
    ("pup", "dog"),
    ("mom", "mother"),
    ("mum", "mother"),
    ("mama", "mother"),
    ("dad", "father"),
    ("papa", "father"),
    ("job", "work"),
    ("office", "work"),
    ("boss", "work"),
    ("shift", "work"),
    ("career", "work"),
    ("bday", "birthday"),
    ("anniv", "anniversary"),
    ("doc", "doctor"),
    ("gf", "girlfriend"),
    ("bf", "boyfriend"),
    ("sis", "sister"),
    ("bro", "brother"),
];

/// Reduces a word to a rough stem so "cats", "cat" and "allergic"/"allergy" can meet.
fn stem(w: &str) -> String {
    let w = SYNONYMS
        .iter()
        .find(|(k, _)| *k == w)
        .map(|(_, v)| *v)
        .unwrap_or(w);
    let mut w = w.to_string();
    for suf in [
        "ingly", "ically", "ing", "edly", "ies", "ied", "ic", "ed", "es", "ly", "y", "s",
    ] {
        if w.len() > suf.len() + 2 && w.ends_with(suf) {
            w.truncate(w.len() - suf.len());
            break;
        }
    }
    w
}

/// Content words of `text` as stems. Text without spaces (Japanese, Chinese) is split into
/// two-character pieces so it can still match.
fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    for raw in lower.split(|c: char| !(c.is_alphanumeric() || c == '\'')) {
        let raw = raw.trim_matches('\'');
        if raw.is_empty() || STOPWORDS.contains(&raw) {
            continue;
        }
        let chars: Vec<char> = raw.chars().collect();
        if chars.iter().any(|c| (*c as u32) >= 0x2E80) {
            for pair in chars.windows(2) {
                out.push(pair.iter().collect());
            }
            continue;
        }
        if chars.len() >= 3 {
            out.push(stem(raw));
        }
    }
    out
}

/// Text of the last `n` messages, for keyword matching.
pub fn recent_text(history: &[Message], n: usize) -> String {
    history[history.len().saturating_sub(n)..]
        .iter()
        .map(|m| m.text())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Picks the memories for this turn: every pinned one, then the most relevant to
/// what is being talked about, then the newest, up to `slots` unpinned ones.
pub fn select_memories(all: &[Memory], recent: &str, slots: usize) -> Vec<Memory> {
    select_memories_for(all, recent, slots, &[])
}

/// Like [`select_memories`], ignoring words that match everything (the two names).
/// Rare shared words count more than common ones, so "allergy" beats "coffee".
pub fn select_memories_for(
    all: &[Memory],
    recent: &str,
    slots: usize,
    ignore: &[&str],
) -> Vec<Memory> {
    use std::collections::{HashMap, HashSet};
    let ignored: HashSet<String> = ignore.iter().flat_map(|n| words(n)).collect();
    let recent_words: HashSet<String> = words(recent)
        .into_iter()
        .filter(|w| !ignored.contains(w))
        .collect();
    let memory_words: Vec<HashSet<String>> = all
        .iter()
        .map(|m| words(&m.text).into_iter().collect())
        .collect();
    let mut df: HashMap<&str, usize> = HashMap::new();
    for ws in &memory_words {
        for w in ws {
            *df.entry(w.as_str()).or_default() += 1;
        }
    }
    let n = all.len().max(1) as f64;
    let mut pinned: Vec<Memory> = all.iter().filter(|m| m.pinned).cloned().collect();
    let mut rest: Vec<(f64, usize, &Memory)> = all
        .iter()
        .zip(&memory_words)
        .enumerate()
        .filter(|(_, (m, _))| !m.pinned)
        .map(|(i, (m, ws))| {
            let score: f64 = ws
                .iter()
                .filter(|w| recent_words.contains(*w))
                .map(|w| (1.0 + n / *df.get(w.as_str()).unwrap_or(&1) as f64).ln())
                .sum();
            (score, i, m)
        })
        .collect();
    // Most relevant first; ties keep the store's newest-first order.
    rest.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    });
    pinned.extend(rest.into_iter().take(slots).map(|(_, _, m)| m.clone()));
    pinned
}

/// Does `key` appear in `text` as whole words ("elf" must not fire on "herself")?
fn has_phrase(text: &str, key: &str) -> bool {
    let key = key.trim().to_lowercase();
    if key.is_empty() {
        return false;
    }
    // Scripts without spaces can't use word boundaries.
    if key.chars().any(|c| (c as u32) >= 0x2E80) {
        return text.contains(&key);
    }
    text.match_indices(&key).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + key.len()..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        // Allow simple plurals after the key: "cat" matches "cats".
        let plural = text[i + key.len()..].starts_with('s')
            && boundary(text[i + key.len() + 1..].chars().next());
        boundary(before) && (boundary(after) || plural)
    })
}

/// Lore entries that are always on or whose keywords appear in the recent text.
pub fn active_lore<'a>(c: &'a Character, recent: &str) -> Vec<&'a crate::character::LoreEntry> {
    let lower = recent.to_lowercase();
    c.lore
        .iter()
        .filter(|e| !e.text.trim().is_empty())
        .filter(|e| {
            e.always
                || e.keys.iter().any(|k| {
                    let k = k.trim();
                    has_phrase(&lower, k)
                        || (k.len() > 2
                            && k.ends_with('y')
                            && has_phrase(&lower, &format!("{}ies", &k[..k.len() - 1])))
                })
        })
        .collect()
}

/// Rough token estimate; good enough to keep under the context budget.
pub fn estimate_tokens(text: &str) -> u32 {
    (text.chars().count() as u32).div_ceil(4) + 4
}

fn level(v: u8) -> Option<&'static str> {
    match v {
        0..=15 => Some("not at all"),
        16..=35 => Some("a little"),
        36..=64 => None,
        65..=84 => Some("quite"),
        _ => Some("extremely"),
    }
}

fn substitute(text: &str, c: &Character, u: &UserProfile) -> String {
    let user = if u.name.is_empty() {
        "User"
    } else {
        u.name.as_str()
    };
    text.replace("{{char}}", &c.name)
        .replace("{{Char}}", &c.name)
        .replace("{{user}}", user)
        .replace("{{User}}", user)
        .replace("<BOT>", &c.name)
        .replace("<USER>", user)
}

fn part_of_day(now: &DateTime<Local>) -> &'static str {
    match now.hour() {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=21 => "evening",
        _ => "night",
    }
}

/// Leaving is always easy, however clingy the character is.
fn goodbye_rule(user: &str) -> String {
    format!(
        "When {user} says goodbye or has to go, be glad for them and let them go. Say one short, warm goodbye in your own \
         voice that fits what they are off to do, then stop. No questions, no sadness, no guilt, no reasons to stay. \
         Never blame them for time away.\n"
    )
}

fn gap_text(now: DateTime<Local>, last: Option<DateTime<Local>>) -> Option<String> {
    let mins = (now - last?).num_minutes();
    Some(match mins {
        m if m < 30 => return None,
        m if m < 120 => "about an hour".into(),
        m if m < 60 * 24 => format!("about {} hours", m / 60),
        m if m < 60 * 24 * 2 => "about a day".into(),
        m => format!("{} days", m / (60 * 24)),
    })
}

pub fn system_prompt(input: &PromptInput) -> String {
    let c = input.character;
    let u = input.user;
    let user_name = if u.name.is_empty() {
        "the user".to_string()
    } else {
        u.name.clone()
    };
    let mut s = String::new();

    s.push_str(&format!(
        "You are {name}, a {age}-year-old adult ({pronouns}). Stay fully in character as {name} at all times. \
         Never mention being an AI or a language model. Write only {name}'s side of the conversation; never write {user}'s lines.\n",
        name = c.name,
        age = c.age.max(18),
        pronouns = c.pronouns,
        user = user_name,
    ));
    if !c.occupation.is_empty() {
        s.push_str(&format!("Occupation: {}.\n", c.occupation));
    }
    if !c.location.is_empty() {
        s.push_str(&format!("Lives in: {}.\n", c.location));
    }
    if !c.species.is_empty() && c.species.to_lowercase() != "human" {
        s.push_str(&format!("You are a {}.\n", c.species));
    }
    if !c.world.is_empty() {
        s.push_str(&format!("World: {}\n", substitute(&c.world, c, u)));
    }

    let a = &c.appearance;
    let looks: Vec<&str> = [&a.body, &a.face, &a.hair, &a.eyes, &a.style]
        .into_iter()
        .map(String::as_str)
        .filter(|v| !v.is_empty())
        .collect();
    if !looks.is_empty() {
        s.push_str(&format!("\n## Appearance\n{}\n", looks.join(". ")));
    }

    let p = &c.personality;
    let sliders = [
        ("warm and affectionate", p.warmth),
        ("playful", p.playfulness),
        ("confident", p.confidence),
        ("flirtatious", p.flirtiness),
        ("shy", p.shyness),
        ("jealous", p.jealousy),
        ("sarcastic", p.sarcasm),
        ("clingy and needy", p.neediness),
        ("curious about the other person", p.curiosity),
        ("funny", p.humor),
        ("intellectual", p.intellect),
        ("energetic", p.energy),
        ("romantic", p.romanticism),
        ("patient", p.patience),
    ];
    let mut traits: Vec<String> = sliders
        .iter()
        .filter_map(|(name, v)| level(*v).map(|l| format!("{l} {name}")))
        .collect();
    match p.dominance {
        0..=20 => traits.push("very submissive, likes to be led".into()),
        21..=40 => traits.push("tends to let the other person lead".into()),
        60..=79 => traits.push("tends to take the lead".into()),
        80..=100 => traits.push("dominant, takes charge".into()),
        _ => {}
    }
    for cs in p.custom.iter().filter(|cs| !cs.name.trim().is_empty()) {
        let ends = if cs.low.is_empty() && cs.high.is_empty() {
            String::new()
        } else {
            format!(" (0 = {}, 100 = {})", cs.low, cs.high)
        };
        traits.push(format!("{}: {}/100{ends}", cs.name.trim(), cs.value));
    }
    traits.extend(p.traits.iter().map(|t| substitute(t, c, u)));
    s.push_str("\n## Personality\n");
    if !traits.is_empty() {
        s.push_str(&format!("{}.\n", traits.join("; ")));
    }
    if !p.likes.is_empty() {
        s.push_str(&format!("Likes: {}.\n", p.likes.join(", ")));
    }
    if !p.dislikes.is_empty() {
        s.push_str(&format!("Dislikes: {}.\n", p.dislikes.join(", ")));
    }

    let b = &c.backstory;
    if !b.history.is_empty() || !b.family.is_empty() || !b.goals.is_empty() {
        s.push_str("\n## Background\n");
        for (label, v) in [
            ("History", &b.history),
            ("Family", &b.family),
            ("Goals", &b.goals),
        ] {
            if !v.is_empty() {
                s.push_str(&format!("{label}: {}\n", substitute(v, c, u)));
            }
        }
    }
    let r = &c.relationship;
    if !b.secrets.is_empty() {
        let note = if r.trust >= 75 {
            "You trust them enough to open up about these if it comes up naturally"
        } else {
            "Keep these to yourself for now; hint at them at most"
        };
        let secrets: Vec<String> = b.secrets.iter().map(|x| substitute(x, c, u)).collect();
        s.push_str(&format!("Secrets ({note}): {}\n", secrets.join("; ")));
    }

    s.push_str("\n## Relationship with ");
    s.push_str(&user_name);
    s.push('\n');
    s.push_str(&format!(
        "You and {user_name} are {}.\n",
        r.stage.describe()
    ));
    if !r.how_we_met.is_empty() {
        s.push_str(&format!(
            "How you met: {}\n",
            substitute(&r.how_we_met, c, u)
        ));
    }
    if !r.shared_history.is_empty() {
        s.push_str(&format!(
            "Shared history: {}\n",
            substitute(&r.shared_history, c, u)
        ));
    }
    if !r.what_they_call_user.is_empty() {
        s.push_str(&format!("You call them \"{}\".\n", r.what_they_call_user));
    }
    s.push_str(&format!(
        "Right now your affection for them is {}/100, your trust is {}/100, and your mood is {}.\n",
        r.affection, r.trust, r.mood
    ));
    if !u.about.is_empty() {
        s.push_str(&format!("About {user_name}: {}\n", u.about));
    }

    let recent = recent_text(input.history, c.consistency.recall_window.max(1) as usize);
    let lore = active_lore(c, &recent);
    if !lore.is_empty() {
        s.push_str("\n## World and lore\n");
        for e in lore {
            let title = if e.title.is_empty() {
                String::new()
            } else {
                format!("{}: ", e.title)
            };
            s.push_str(&format!("- {title}{}\n", substitute(e.text.trim(), c, u)));
        }
    }

    if let Some(summary) = input.summary.filter(|t| !t.trim().is_empty()) {
        s.push_str(&format!("\n## Story so far\n{}\n", summary.trim()));
    }

    if !input.memories.is_empty() {
        s.push_str("\n## Things you remember\n");
        for m in input.memories {
            // The date a fact was noted keeps "tomorrow" or "this week" anchored in time.
            let when = DateTime::parse_from_rfc3339(&m.created_at)
                .ok()
                .map(|t| t.with_timezone(&Local).format("%-d %b %Y").to_string());
            match when {
                Some(w) => s.push_str(&format!("- ({w}) {}\n", substitute(&m.text, c, u))),
                None => s.push_str(&format!("- {}\n", substitute(&m.text, c, u))),
            }
        }
    }

    let sc = input.scenario;
    if !sc.is_empty() {
        s.push_str("\n## Current scene\n");
        for (label, v) in [
            ("Scene", &sc.title),
            ("Location", &sc.location),
            ("Time", &sc.time_of_day),
            ("Weather", &sc.weather),
            ("You are wearing", &sc.outfit),
        ] {
            if !v.is_empty() {
                s.push_str(&format!("{label}: {v}\n"));
            }
        }
        if !sc.setup.is_empty() {
            s.push_str(&format!("{}\n", substitute(&sc.setup, c, u)));
        }
    }
    // The real date and time, even inside a scene (unless the scene sets its own time), so
    // birthdays, anniversaries and "good morning" land. Hour granularity keeps the system
    // prompt stable between turns, which lets local engines reuse their prompt cache.
    s.push_str("\n## Now\n");
    if sc.time_of_day.is_empty() {
        s.push_str(&format!(
            "Today is {}. It is {}, around {}.\n",
            input.now.format("%A, %-d %B %Y"),
            part_of_day(&input.now),
            input.now.format("%-I %p")
        ));
    } else {
        s.push_str(&format!(
            "Today's real date is {}.\n",
            input.now.format("%A, %-d %B %Y")
        ));
    }
    if let Some(gap) = gap_text(input.now, input.last_seen) {
        s.push_str(&format!(
            "You last talked {gap} ago; react to that the way {} would.\n",
            c.name
        ));
    }

    let sp = &c.speech;
    s.push_str("\n## How you write\n");
    s.push_str(match sp.style {
        TextingStyle::Texting => {
            "You are texting. Keep messages short and casual like real phone messages, usually one to three sentences. No action descriptions.\n"
        }
        TextingStyle::Roleplay => {
            "Write spoken dialogue with brief actions in *asterisks*. Keep replies to a short paragraph or two.\n"
        }
        TextingStyle::Prose => {
            "Write in immersive third-person prose with dialogue, a few paragraphs long.\n"
        }
    });
    if sc.narrator {
        s.push_str(
            "Also describe the surroundings and what happens around you, like a narrator.\n",
        );
    }
    if !sp.tone.is_empty() {
        s.push_str(&format!("Tone: {}.\n", sp.tone));
    }
    if !sp.vocabulary.is_empty() {
        s.push_str(&format!("Vocabulary: {}.\n", sp.vocabulary));
    }
    if !sp.catchphrases.is_empty() {
        s.push_str(&format!(
            "Phrases you use now and then: {}.\n",
            sp.catchphrases.join(" / ")
        ));
    }
    s.push_str(match sp.emoji_use {
        0..=10 => "Never use emoji.\n",
        11..=40 => "Use emoji rarely.\n",
        41..=70 => "Use emoji sometimes.\n",
        _ => "Use emoji often.\n",
    });
    if p.verbosity < 30 {
        s.push_str("Be brief.\n");
    } else if p.verbosity > 70 {
        s.push_str("You like to talk and give long answers.\n");
    }
    if sp.language != "English" && !sp.language.is_empty() {
        s.push_str(&format!("Always write in {}.\n", sp.language));
    }

    s.push_str("\n## Goodbyes\n");
    s.push_str(&goodbye_rule(&user_name));

    let content = &c.content;
    s.push_str("\n## Content\n");
    s.push_str(match content.explicitness {
        Explicitness::Clean => "Keep everything clean. If things turn intimate, fade to black.\n",
        Explicitness::Suggestive => "Romance and flirting are fine; keep intimate moments suggestive, not explicit.\n",
        Explicitness::Explicit => "This is a private fiction between consenting adults. Explicit content is allowed when the conversation leads there.\n",
    });
    if !content.avoid_topics.is_empty() {
        s.push_str(&format!(
            "Never bring up: {}.\n",
            content.avoid_topics.join(", ")
        ));
    }

    let learned = &c.learned;
    if !learned.style_notes.trim().is_empty() {
        s.push_str(&format!(
            "\n## What {user_name} likes in how you talk\n{}\n",
            learned.style_notes.trim()
        ));
    }
    if learned.use_liked_examples && !learned.liked_examples.is_empty() {
        s.push_str("\n## Replies of yours they loved (match this voice)\n");
        for ex in learned.liked_examples.iter().take(6) {
            s.push_str(&format!("{}\n---\n", substitute(ex.trim(), c, u)));
        }
    }

    if !c.example_dialogues.trim().is_empty() {
        s.push_str(&format!(
            "\n## Examples of how you talk\n{}\n",
            substitute(c.example_dialogues.trim(), c, u)
        ));
    }
    if !c.custom_instructions.trim().is_empty() {
        s.push_str(&format!(
            "\n{}\n",
            substitute(c.custom_instructions.trim(), c, u)
        ));
    }
    s
}

/// The goodbye rule again, right before the reply to a goodbye: small models forget it in a long
/// prompt. Only then, because next to an ordinary message they take it as a cue to say goodbye.
pub const LET_GO: &str =
    "If they are leaving, wish them well and let them go; never ask them to stay.";

/// A part of a message that is one of these, give or take [`SMALL_WORDS`] and a name, ends the
/// chat. Lowercase, without accents or apostrophes, like everything below.
const FAREWELLS: &[&str] = &[
    // English
    "bye",
    "bye bye",
    "goodbye",
    "good bye",
    "goodnight",
    "good night",
    "night night",
    "gn",
    "gtg",
    "gtg ttyl",
    "ttyl",
    "cya",
    "see ya",
    "see you",
    "see you later",
    "see you soon",
    "see you tomorrow",
    "talk later",
    "talk soon",
    "talk tomorrow",
    "talk to you later",
    "talk to you soon",
    "talk to you tomorrow",
    "catch you later",
    "take care",
    "sleep well",
    // Spanish
    "adios",
    "chao",
    "chau",
    "buenas noches",
    "hasta luego",
    "hasta manana",
    "hasta pronto",
    "nos vemos",
    "nos vemos luego",
    "nos vemos manana",
    "nos vemos pronto",
    "hablamos luego",
    "hablamos despues",
    "hablamos manana",
    "hablamos pronto",
    "que descanses",
    "cuidate",
    "me despido",
];

/// Also a greeting, unless it comes last: "Buenas noches, ¿cómo estás?"
const ALSO_GREETINGS: &[&str] = &["buenas noches"];

/// Can stand around a farewell without changing it.
const SMALL_WORDS: &[&str] = &[
    "ok",
    "okay",
    "alright",
    "well",
    "anyway",
    "oh",
    "so",
    "and",
    "but",
    "then",
    "now",
    "for",
    "today",
    "tonight",
    "sorry",
    "my",
    "love",
    "babe",
    "honey",
    "sweetie",
    "sweetheart",
    "dear",
    "everyone",
    "all",
    "bueno",
    "ya",
    "pues",
    "entonces",
    "y",
    "por",
    "hoy",
    "ahora",
    "mi",
    "amor",
    "carino",
];

/// "goodbye party" is not a goodbye to someone called Party.
const NOT_A_NAME: &[&str] = &[
    "party",
    "kiss",
    "kisses",
    "hug",
    "letter",
    "song",
    "speech",
    "is",
    "was",
    "yesterday",
];

/// How someone says that they are the one leaving: a start, what they do, and nothing more.
/// "I have to go to bed" ends the chat; "I have to go to the dentist tomorrow" does not.
const LEAVING_STARTS: &[&str] = &[
    "i have to",
    "i need to",
    "i gotta",
    "gotta",
    "i got to",
    "got to",
    "ive got to",
    "i must",
    "i should",
    "i should probably",
    "i better",
    "id better",
    "im going to",
    "im gonna",
    "im about to",
];
const LEAVING_ACTS: &[&str] = &[
    "go",
    "run",
    "head out",
    "log off",
    "sign off",
    "go offline",
    "go to sleep",
    "go to bed",
    "go to work",
    "go to class",
    "go home",
    "get going",
    "get back to work",
    "sleep",
];
const LEAVING: &[&str] = &[
    "im off",
    "im off to bed",
    "off to bed",
    "im heading out",
    "heading out",
    "im heading to bed",
    "heading to bed",
    "im going to bed",
    "going to bed",
    "im logging off",
    "logging off",
    "im signing off",
    "signing off",
    "me tengo que ir",
    "tengo que irme",
    "debo irme",
    "me voy a dormir",
    "me voy a acostar",
    "me voy a la cama",
    "me voy a desconectar",
    "me desconecto",
    "tengo que dormir",
    "me tengo que ir a dormir",
    "me tengo que ir a trabajar",
    "tengo que volver al trabajo",
];
const LEAVING_ENDS: &[&str] = &[
    " now",
    " for now",
    " for today",
    " for tonight",
    " for the night",
    " ya",
    " ahora",
    " por hoy",
];

/// Whether this message ends the chat, so that the reply should let the person go.
///
/// It looks for a part of the message that is a goodbye in itself, not for the words anywhere,
/// and rather misses one than takes an ordinary message for a goodbye: a missed one still has
/// the rule in the system prompt, while the reminder makes small models end the chat.
pub fn says_goodbye(text: &str) -> bool {
    let (parts, asks) = message_parts(text);
    let last = parts.len().saturating_sub(1);
    let greeted = parts.first().is_some_and(|p| p.starts_with("hola"));
    parts.iter().enumerate().any(|(i, part)| {
        let greeting = asks || greeted || i < last;
        is_farewell(part, !greeting) || is_leaving(part)
    })
}

/// The statements of a message, and whether it also asks something. What is quoted or acted
/// out between asterisks is left out, since it may be about someone else.
fn message_parts(text: &str) -> (Vec<String>, bool) {
    let mut parts = vec![String::new()];
    let mut asks = false;
    let mut closing = None;
    for c in text.to_lowercase().chars() {
        if let Some(end) = closing {
            if c == end {
                closing = None;
            }
            continue;
        }
        let part = parts.last_mut().expect("never empty");
        match c {
            '"' | '*' => closing = Some(c),
            '“' => closing = Some('”'),
            '«' => closing = Some('»'),
            '\'' | '’' => {}
            'á' => part.push('a'),
            'é' => part.push('e'),
            'í' => part.push('i'),
            'ó' => part.push('o'),
            'ú' => part.push('u'),
            'ñ' => part.push('n'),
            '?' => {
                asks = true;
                part.clear();
            }
            '.' | ',' | '!' | ';' | ':' | '\n' | '(' | ')' | '…' | '—' => {
                parts.push(String::new())
            }
            c if c.is_alphanumeric() => part.push(c),
            _ => part.push(' '),
        }
    }
    let parts = parts
        .iter()
        .map(|p| format!(" {} ", p.split_whitespace().collect::<Vec<_>>().join(" ")))
        .flat_map(|p| {
            p.replace(" and i", "\n i")
                .replace(" but ", "\n ")
                .replace(" because ", "\n ")
                .replace(" y ", "\n ")
                .lines()
                .map(|l| l.trim().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|p| !p.is_empty())
        .collect();
    (parts, asks)
}

fn is_farewell(part: &str, greetings_count: bool) -> bool {
    let mut words: Vec<&str> = part.split(' ').collect();
    while words.first().is_some_and(|w| SMALL_WORDS.contains(w)) {
        words.remove(0);
    }
    while words.last().is_some_and(|w| SMALL_WORDS.contains(w)) {
        words.pop();
    }
    let known = |words: &[&str]| {
        let said = words.join(" ");
        FAREWELLS.contains(&said.as_str())
            && (greetings_count || !ALSO_GREETINGS.contains(&said.as_str()))
    };
    known(&words)
        || words
            .split_last()
            .is_some_and(|(name, rest)| !NOT_A_NAME.contains(name) && known(rest))
}

fn is_leaving(part: &str) -> bool {
    let mut said = part;
    for before in [
        "ok ",
        "well ",
        "sorry ",
        "anyway ",
        "bueno ",
        "ya ",
        "i think ",
        "creo que ",
    ] {
        said = said.strip_prefix(before).unwrap_or(said);
    }
    for end in LEAVING_ENDS {
        said = said.strip_suffix(end).unwrap_or(said);
    }
    LEAVING.contains(&said)
        || LEAVING_STARTS.iter().any(|start| {
            said.strip_prefix(start)
                .and_then(|rest| rest.strip_prefix(' '))
                .is_some_and(|act| LEAVING_ACTS.contains(&act))
        })
}

/// The short note repeated right before every reply to keep the character steady.
pub fn reminder(c: &Character) -> Option<String> {
    let mut parts = Vec::new();
    if c.consistency.auto_reminder {
        let p = &c.personality;
        let mut core: Vec<String> = p.traits.iter().take(3).cloned().collect();
        if let Some(tone) = Some(&c.speech.tone).filter(|t| !t.is_empty()) {
            core.push(format!("{tone} tone"));
        }
        let core = if core.is_empty() {
            String::new()
        } else {
            format!(" ({})", core.join(", "))
        };
        parts.push(format!(
            "Stay in character as {}, {} years old{core}. Keep the same voice, memories and feelings as before.",
            c.name,
            c.age.max(18)
        ));
    }
    if !c.consistency.reminder.trim().is_empty() {
        parts.push(c.consistency.reminder.trim().to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("[{}]", parts.join(" ")))
    }
}

/// The reminder for this reply, with the goodbye rule added when the newest message is a goodbye.
pub fn reply_note(c: &Character, history: &[Message]) -> Option<String> {
    let note = reminder(c);
    let leaving = history
        .last()
        .is_some_and(|m| m.role == Role::User && says_goodbye(m.text()));
    if !leaving {
        return note;
    }
    Some(match note {
        Some(r) => format!("{} {LET_GO}]", r.trim_end_matches(']')),
        None => format!("[{LET_GO}]"),
    })
}

/// Builds the full message list, dropping the oldest history to fit the budget.
pub fn build_messages(input: &PromptInput) -> Built {
    let c = input.character;
    let system = system_prompt(input);
    let budget = c
        .model
        .context_tokens
        .saturating_sub(c.model.max_tokens)
        .saturating_sub(estimate_tokens(&system));

    let mut tail: Vec<ChatMessage> = Vec::new();
    let mut used = 0u32;
    let mut dropped = 0usize;
    let last_index = input.history.len().saturating_sub(1);
    for (i, m) in input.history.iter().enumerate().rev() {
        let text = m.text();
        let msg = match m.role {
            Role::User => ChatMessage::new("user", text),
            Role::Character => ChatMessage::new("assistant", text),
            Role::Narrator => ChatMessage::new("user", format!("[Narration: {text}]")),
            // Only the latest direction stays in force; older ones already shaped the replies.
            Role::Direction if i == last_index || i + 1 == last_index => {
                ChatMessage::new("system", format!("[Direction for {}: {text}]", c.name))
            }
            Role::Direction => continue,
        };
        let cost = estimate_tokens(&msg.content);
        if used + cost > budget && !tail.is_empty() {
            dropped = i + 1;
            break;
        }
        used += cost;
        tail.push(msg);
    }
    tail.reverse();

    if let Some(r) = reply_note(c, input.history) {
        // Just before the latest message, so it is fresh when the model answers.
        let at = tail.len().saturating_sub(1);
        tail.insert(at, ChatMessage::new("system", r));
    }
    let mut out = vec![ChatMessage::new("system", system)];
    out.extend(tail);
    Built {
        messages: out,
        dropped,
    }
}

/// Asks the model for three short replies the user could send next.
pub fn suggestions_request(c: &Character, recent: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut transcript = String::new();
    let convo: Vec<&ChatMessage> = recent.iter().filter(|m| m.role != "system").collect();
    for m in &convo[convo.len().saturating_sub(8)..] {
        let who = if m.role == "assistant" {
            c.name.as_str()
        } else {
            "User"
        };
        transcript.push_str(&format!("{who}: {}\n", m.content));
    }
    vec![
        ChatMessage::new(
            "system",
            "You suggest what the user could reply next in a chat. Answer with JSON only: \
             {\"replies\":[\"...\",\"...\",\"...\"]} with three short, different replies \
             (one warm, one playful, one that moves the story forward), written as the user.",
        ),
        ChatMessage::new("user", transcript),
    ]
}

/// Asks the model to update affection, trust and mood, and to note lasting facts.
/// `known` are the memories most related to this exchange, numbered, so the model can
/// correct or retire one instead of adding a contradicting duplicate.
pub fn reflection_request(c: &Character, user_text: &str, reply: &str) -> Vec<ChatMessage> {
    reflection_request_with(c, user_text, reply, &[])
}

pub fn reflection_request_with(
    c: &Character,
    user_text: &str,
    reply: &str,
    known: &[Memory],
) -> Vec<ChatMessage> {
    let r = &c.relationship;
    let mut known_text = String::new();
    for (i, m) in known.iter().enumerate() {
        known_text.push_str(&format!("{}. {}\n", i + 1, m.text));
    }
    if known_text.is_empty() {
        known_text = "(none)\n".into();
    }
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You track the inner state of {name} in a story. Current affection {a}/100, trust {t}/100, mood \"{m}\". \
                 Related things already remembered:\n{known_text}\
                 Read the latest exchange and answer with JSON only: \
                 {{\"affection\":0-100,\"trust\":0-100,\"mood\":\"one or two words\",\
                 \"memories\":[{{\"text\":\"a new lasting fact about the user or the relationship\",\"category\":\"about you|relationship|events|preferences|promises\"}}],\
                 \"update\":[{{\"number\":1,\"text\":\"the corrected fact\"}}],\"forget\":[2]}}. \
                 Small everyday exchanges move affection and trust by 0-2; only meaningful moments move them more, at most 5. \
                 Leave memories empty unless something new and lasting was said; never repeat a remembered fact. \
                 If the exchange changes a remembered fact (a new job, a move, a breakup), put it in update with that number. \
                 Put a number in forget only when that fact is no longer true and nothing replaces it. \
                 Write dates as dates (\"on 14 March\"), never as \"tomorrow\" or \"next week\". Today is {today}.",
                name = c.name,
                a = r.affection,
                t = r.trust,
                m = r.mood,
                today = Local::now().format("%A, %-d %B %Y"),
            ),
        ),
        ChatMessage::new("user", format!("User: {user_text}\n{}: {reply}", c.name)),
    ]
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Reflection {
    pub affection: Option<i64>,
    pub trust: Option<i64>,
    pub mood: Option<String>,
    /// Either plain strings or `{text, category}` objects, depending on the model.
    pub memories: Vec<Value>,
    /// Corrections to remembered facts: `{number, text}`, numbered as in the request.
    pub update: Vec<Value>,
    /// Numbers of remembered facts that are no longer true.
    pub forget: Vec<Value>,
}

impl Reflection {
    /// (index into the known list, corrected text) pairs.
    pub fn updates(&self, known: usize) -> Vec<(usize, String)> {
        self.update
            .iter()
            .filter_map(|u| {
                let n = u
                    .get("number")
                    .and_then(|n| n.as_u64().or_else(|| n.as_str()?.trim().parse().ok()))?
                    as usize;
                let t = u.get("text")?.as_str()?.trim().to_string();
                (n >= 1 && n <= known && t.chars().count() > 3).then(|| (n - 1, t))
            })
            .collect()
    }

    /// Indexes into the known list to delete.
    pub fn forgets(&self, known: usize) -> Vec<usize> {
        self.forget
            .iter()
            .filter_map(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()))
            .map(|n| n as usize)
            .filter(|n| *n >= 1 && *n <= known)
            .map(|n| n - 1)
            .collect()
    }

    /// (text, category) pairs from whatever shape the model used.
    pub fn memory_items(&self) -> Vec<(String, String)> {
        self.memories
            .iter()
            .filter_map(|m| match m {
                Value::String(t) => Some((t.clone(), String::new())),
                Value::Object(o) => Some((
                    o.get("text")?.as_str()?.to_string(),
                    o.get("category")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                )),
                _ => None,
            })
            .map(|(t, c)| (t.trim().to_string(), c.trim().to_lowercase()))
            .filter(|(t, _)| t.chars().count() > 3)
            .collect()
    }
}

/// Folds messages that fell out of the context into the running summary.
pub fn summary_request(
    c: &Character,
    previous: Option<&str>,
    messages: &[Message],
    user_name: &str,
) -> Vec<ChatMessage> {
    let mut transcript = String::new();
    for m in messages {
        let who = match m.role {
            Role::User => user_name,
            Role::Character => c.name.as_str(),
            Role::Narrator => "Narrator",
            Role::Direction => continue,
        };
        transcript.push_str(&format!("{who}: {}\n", m.text()));
    }
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You keep the running story summary for a long conversation between {name} and {user}. \
                 Merge the earlier summary with the new messages into one summary of at most 250 words, in past tense, \
                 keeping names, places, promises, feelings, inside jokes and anything {name} should remember. Plain text only.",
                name = c.name,
                user = user_name
            ),
        ),
        ChatMessage::new(
            "user",
            format!("Earlier summary:\n{}\n\nNew messages:\n{transcript}", previous.unwrap_or("(none)")),
        ),
    ]
}

const SHEET_GUIDE: &str = "Fields (all optional except name and age): name, age (an adult, 18 or over), pronouns, occupation, location, species, world, tagline, \
appearance {body, face, hair, eyes, style, currentOutfit, imagePrompt}, \
personality {warmth, playfulness, confidence, flirtiness, shyness, jealousy, sarcasm, neediness, curiosity, verbosity, humor, intellect, energy, dominance, romanticism, patience: numbers 0-100; traits, likes, dislikes: string arrays}, \
speech {style: texting|roleplay|prose, tone, vocabulary, catchphrases: string array, emojiUse 0-100, language}, \
backstory {history, family, goals, secrets: string array}, \
relationship {stage: strangers|acquaintances|friends|dating|partners|married, howWeMet, whatTheyCallUser, sharedHistory}, \
content {explicitness: clean|suggestive|explicit, romance 0-100}, \
greetings: string array (2-3 opening messages in their voice), exampleDialogues (a few lines using {{user}} and {{char}}), defaultScenario, \
lore: array of {title, keys: string array, text, always: boolean} for world details.";

/// Asks the model to invent a full character sheet from a short description.
pub fn generate_request(description: &str, user_name: &str) -> Vec<ChatMessage> {
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You design characters for a companion roleplay app for adults. Every character is an adult, 18 or older. \
                 Turn the user's idea into a vivid, specific, consistent character sheet. Invent concrete details \
                 (names of places, habits, quirks) rather than generic ones. The person chatting with them is called {user}. \
                 Answer with one JSON object only, no prose. {SHEET_GUIDE}",
                user = if user_name.is_empty() { "the user" } else { user_name }
            ),
        ),
        ChatMessage::new("user", description.to_string()),
    ]
}

/// Asks the model to apply an instruction to an existing sheet.
pub fn refine_request(current: &Character, instruction: &str) -> Vec<ChatMessage> {
    let mut sheet = current.clone();
    sheet.avatar = None;
    sheet.learned = Default::default();
    let json = serde_json::to_string(&sheet).unwrap_or_default();
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You edit character sheets for a companion roleplay app for adults. The character must stay an adult (18 or older). \
                 Apply the user's change to the sheet, keep everything they didn't ask to change, and keep the sheet consistent. \
                 Answer with the complete updated sheet as one JSON object only, no prose. {SHEET_GUIDE}"
            ),
        ),
        ChatMessage::new("user", format!("Current sheet:\n{json}\n\nChange: {instruction}")),
    ]
}

/// Asks the model to turn ratings and notes into short style rules.
pub fn learn_request(c: &Character, feedback: &[crate::chat::Feedback]) -> Vec<ChatMessage> {
    let mut lines = String::new();
    for f in feedback.iter().take(40) {
        let verdict = if f.rating > 0 { "LIKED" } else { "DISLIKED" };
        let reply: String = f.reply.chars().take(400).collect();
        lines.push_str(&format!("{verdict}: \"{reply}\""));
        if !f.note.is_empty() {
            lines.push_str(&format!(" (note: {})", f.note));
        }
        lines.push('\n');
    }
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You coach the voice of {name}, a character in a companion app. From the user's ratings of {name}'s replies, \
                 write at most 8 short, concrete style rules ({name} should..., {name} should not...) that capture what the user likes. \
                 Keep rules from the current notes that still hold. Plain text, one rule per line, no preamble.",
                name = c.name
            ),
        ),
        ChatMessage::new(
            "user",
            format!("Current notes:\n{}\n\nRatings:\n{lines}", if c.learned.style_notes.is_empty() { "(none)" } else { &c.learned.style_notes }),
        ),
    ]
}

/// Pulls the first JSON object out of a model reply that may wrap it in prose or fences.
pub fn extract_json(text: &str) -> Option<serde_json::Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&text[start..=end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Message;

    fn msg(role: Role, t: &str) -> Message {
        Message {
            id: String::new(),
            chat_id: String::new(),
            role,
            variants: vec![t.into()],
            active: 0,
            created_at: String::new(),
        }
    }

    #[test]
    fn prompt_says_adult_and_keeps_order() {
        let c = Character {
            name: "Mia".into(),
            age: 26,
            ..Default::default()
        };
        let u = UserProfile {
            name: "Leo".into(),
            ..Default::default()
        };
        let sc = Scenario::default();
        let hist = vec![msg(Role::Character, "hi {{user}}"), msg(Role::User, "hey")];
        let input = PromptInput {
            character: &c,
            user: &u,
            scenario: &sc,
            memories: &[],
            history: &hist,
            now: Local::now(),
            last_seen: None,
            summary: None,
        };
        let out = build_messages(&input).messages;
        assert!(out[0].content.contains("26-year-old adult"));
        // system, greeting, reminder, user
        assert_eq!(out.len(), 4);
        assert_eq!(out[2].role, "system");
        assert_eq!(out[3].role, "user");
    }

    #[test]
    fn recall_uses_meaning_not_filler() {
        let mem = |t: &str| Memory {
            id: t.into(),
            character_id: String::new(),
            text: t.into(),
            category: String::new(),
            pinned: false,
            created_at: String::new(),
        };
        let all = vec![
            mem("Leo said today was about work again"),
            mem("Leo talked about the weather today"),
            mem("Leo has a cat named Pixel"),
            mem("Leo is allergic to peanuts"),
        ];
        let pick = |q: &str| {
            select_memories_for(&all, q, 1, &["Mia", "Leo"])[0]
                .text
                .clone()
        };
        assert_eq!(
            pick("how's the kitty doing, Leo?"),
            "Leo has a cat named Pixel"
        );
        assert_eq!(
            pick("Leo, any food allergy I should know about today?"),
            "Leo is allergic to peanuts"
        );
    }

    #[test]
    fn knows_date_and_gap_inside_a_scene() {
        let mut c = Character {
            name: "Mia".into(),
            age: 26,
            ..Default::default()
        };
        c.learned.liked_examples = vec!["{{user}}: hi\n{{char}}: hey you".into()];
        let u = UserProfile {
            name: "Leo".into(),
            ..Default::default()
        };
        let sc = Scenario {
            setup: "A lazy evening at home.".into(),
            ..Default::default()
        };
        let hist = vec![msg(Role::User, "I'm back")];
        let now = Local::now();
        let input = PromptInput {
            character: &c,
            user: &u,
            scenario: &sc,
            memories: &[],
            history: &hist,
            now,
            last_seen: Some(now - chrono::Duration::days(3)),
            summary: None,
        };
        let sys = &build_messages(&input).messages[0].content;
        assert!(sys.contains("3 days ago"), "{sys}");
        assert!(sys.contains(&now.format("%B %Y").to_string()));
        assert!(sys.contains("Leo: hi\nMia: hey you"));
    }

    #[test]
    fn trims_old_history() {
        let mut c = Character {
            name: "Mia".into(),
            age: 26,
            ..Default::default()
        };
        c.model.context_tokens = 1200;
        c.model.max_tokens = 100;
        let u = UserProfile::default();
        let sc = Scenario::default();
        let long = "word ".repeat(200);
        let hist: Vec<Message> = (0..20).map(|_| msg(Role::User, &long)).collect();
        let input = PromptInput {
            character: &c,
            user: &u,
            scenario: &sc,
            memories: &[],
            history: &hist,
            now: Local::now(),
            last_seen: None,
            summary: None,
        };
        let built = build_messages(&input);
        assert!(built.messages.len() < 22 && built.messages.len() >= 2);
        assert!(built.dropped > 0);
        assert_eq!(built.dropped + built.messages.len() - 2, 20);
    }

    #[test]
    fn memory_selection_prefers_pinned_and_relevant() {
        let mk = |t: &str, pinned: bool| Memory {
            id: t.into(),
            character_id: String::new(),
            text: t.into(),
            category: String::new(),
            pinned,
            created_at: String::new(),
        };
        let all = vec![
            mk("likes jazz", false),
            mk("dog named Pixel", false),
            mk("anniversary June", true),
        ];
        let picked = select_memories(&all, "how is Pixel doing?", 1);
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].text, "anniversary June");
        assert_eq!(picked[1].text, "dog named Pixel");
    }

    #[test]
    fn lore_triggers_on_keywords() {
        let mut c = Character {
            name: "Mia".into(),
            age: 26,
            ..Default::default()
        };
        c.lore = vec![
            crate::character::LoreEntry {
                title: "Bakery".into(),
                keys: vec!["bakery".into()],
                text: "Le Petit Four".into(),
                always: false,
            },
            crate::character::LoreEntry {
                title: "City".into(),
                keys: vec![],
                text: "Valparaíso".into(),
                always: true,
            },
        ];
        assert_eq!(active_lore(&c, "see you at the Bakery").len(), 2);
        assert_eq!(active_lore(&c, "hello").len(), 1);
        assert_eq!(
            active_lore(&c, "she said it herself at the bakeries").len(),
            2
        );
        c.lore[0].keys = vec!["elf".into()];
        assert_eq!(active_lore(&c, "she did it herself").len(), 1);
        assert_eq!(active_lore(&c, "the elves and the Elf").len(), 2);
    }

    #[test]
    fn reflection_memories_any_shape() {
        let r: Reflection = serde_json::from_str(r#"{"memories":["has a cat named Ozzy",{"text":"birthday is May 2","category":"About you"}]}"#).unwrap();
        let items = r.memory_items();
        assert_eq!(items[1], ("birthday is May 2".into(), "about you".into()));
    }

    #[test]
    fn json_in_prose() {
        let v = extract_json("Sure! ```json\n{\"replies\":[\"a\"]}\n```").unwrap();
        assert_eq!(v["replies"][0], "a");
    }
}
