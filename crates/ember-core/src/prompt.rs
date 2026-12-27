//! Turns a character sheet, scenario, memories and history into chat messages.

use chrono::{DateTime, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::character::{Character, Explicitness, LoreEntry, TextingStyle};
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
    /// Everything the character remembers; what this reply gets is chosen in [`crate::context`].
    pub memories: &'a [Memory],
    /// The whole chat, oldest first.
    pub history: &'a [Message],
    pub now: DateTime<Local>,
    /// When the user last wrote before this message, if ever.
    pub last_seen: Option<DateTime<Local>>,
    /// Rolling summary of the start of the chat, and how many messages it covers.
    pub summary: Option<(usize, &'a str)>,
}

/// How much of the optional voice material goes into the prompt. A sheet that would fill a
/// small context on its own gives these up first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detail {
    pub liked_examples: usize,
    pub example_dialogues: bool,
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
pub fn active_lore<'a>(c: &'a Character, recent: &str) -> Vec<&'a LoreEntry> {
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

/// Rough token estimate; good enough to keep under the context budget. English runs about four
/// characters per token, accented and Cyrillic text about two, and Chinese, Japanese, Korean
/// and emoji about one or worse.
pub fn estimate_tokens(text: &str) -> u32 {
    let quarters: u32 = text
        .chars()
        .map(|c| match c as u32 {
            0..=0x7F => 1,
            0x80..=0x2E7F => 2,
            0x2E80..=0xFFFF => 4,
            _ => 8,
        })
        .sum();
    quarters.div_ceil(4) + 4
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

pub(crate) fn substitute(text: &str, c: &Character, u: &UserProfile) -> String {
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

/// The part of the prompt that stays the same from one reply to the next: who the character
/// is, how they write, the scene, pinned memories. Anything that changes between replies
/// belongs in [`background_note`]; engines reuse their work on a prompt only up to the first
/// character that differs, and this comes first.
pub fn system_prompt(
    input: &PromptInput,
    detail: Detail,
    pinned: &[&Memory],
    summary: Option<&str>,
) -> String {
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
    if !u.about.is_empty() {
        s.push_str(&format!("About {user_name}: {}\n", u.about));
    }

    let always: Vec<&LoreEntry> = c.lore.iter().filter(|e| e.always).collect();
    if !always.is_empty() {
        s.push_str("\n## World and lore\n");
        for e in always {
            s.push_str(&lore_line(e, c, u));
        }
    }

    if !pinned.is_empty() {
        s.push_str("\n## Things you always remember\n");
        for m in pinned {
            s.push_str(&memory_line(m, c, u));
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
    if learned.use_liked_examples && detail.liked_examples > 0 && !learned.liked_examples.is_empty()
    {
        s.push_str("\n## Replies of yours they loved (match this voice)\n");
        for ex in learned.liked_examples.iter().take(detail.liked_examples) {
            s.push_str(&format!("{}\n---\n", substitute(ex.trim(), c, u)));
        }
    }

    if detail.example_dialogues && !c.example_dialogues.trim().is_empty() {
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
    // Last, because it is the one part here that grows as the chat goes on.
    if let Some(summary) = summary.filter(|t| !t.trim().is_empty()) {
        s.push_str(&format!("\n## Story so far\n{}\n", summary.trim()));
    }
    s
}

pub(crate) fn lore_line(e: &LoreEntry, c: &Character, u: &UserProfile) -> String {
    let title = if e.title.is_empty() {
        String::new()
    } else {
        format!("{}: ", e.title)
    };
    format!("- {title}{}\n", substitute(e.text.trim(), c, u))
}

/// "3 May 2026", from a stored timestamp.
pub(crate) fn short_date(rfc3339: &str) -> Option<String> {
    let t = DateTime::parse_from_rfc3339(rfc3339).ok()?;
    Some(t.with_timezone(&Local).format("%-d %b %Y").to_string())
}

/// The date a fact was noted keeps "tomorrow" or "this week" anchored in time.
pub(crate) fn memory_line(m: &Memory, c: &Character, u: &UserProfile) -> String {
    let text = substitute(&m.text, c, u);
    match short_date(&m.created_at) {
        Some(d) => format!("- ({d}) {text}\n"),
        None => format!("- {text}\n"),
    }
}

/// What is true for this one reply: the time, how the character feels, and what was brought
/// back from memory. It goes right before the newest message, where models pay it the most
/// attention and where changing it doesn't disturb the text before it.
pub(crate) fn background_note(
    input: &PromptInput,
    lore: &str,
    facts: &str,
    moments: &str,
) -> String {
    let c = input.character;
    let user = if input.user.name.is_empty() {
        "the user"
    } else {
        input.user.name.as_str()
    };
    let mut s = format!("[Background for {}, not something {user} said.\n", c.name);
    // The real date and time, even inside a scene (unless the scene sets its own time), so
    // birthdays, anniversaries and "good morning" land.
    if input.scenario.time_of_day.is_empty() {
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
    let r = &c.relationship;
    s.push_str(&format!(
        "Right now your affection for {user} is {}/100, your trust is {}/100, and your mood is {}.\n",
        r.affection, r.trust, r.mood
    ));
    if !lore.is_empty() {
        s.push_str(&format!("About your world:\n{lore}"));
    }
    if !facts.is_empty() {
        s.push_str(&format!("Things you remember:\n{facts}"));
    }
    if !moments.is_empty() {
        s.push_str(&format!("From earlier in this chat:\n{moments}"));
    }
    if !facts.is_empty() || !moments.is_empty() {
        s.push_str(
            "Use a memory only where it fits what is being said now, and don't list them. Newer ones win over older ones. \
             If you're asked about something that isn't here, say you don't remember instead of making it up.\n",
        );
    }
    s.truncate(s.trim_end().len());
    s.push(']');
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

/// One exchange as the reflection sees it. The worked examples and the real one share this
/// layout, so the model only has to continue the pattern.
struct Exchange<'a> {
    known: &'a str,
    affection: u8,
    trust: u8,
    mood: &'a str,
    today: NaiveDate,
    said: &'a str,
    reply: &'a str,
}

impl Exchange<'_> {
    fn render(&self, user: &str, name: &str) -> String {
        let day = |d: NaiveDate| d.format("%A, %-d %B %Y").to_string();
        let tomorrow = self.today.succ_opt().unwrap_or(self.today);
        // Without the note on the reply, small models file the character's tastes under the user.
        format!(
            "Known facts:\n{}{name}: affection {}, trust {}, mood {}. Today is {}; tomorrow is {}.\n\n\
             {user} said: {}\n{name} replied (about {name}, not {user}): {}",
            self.known,
            self.affection,
            self.trust,
            self.mood,
            day(self.today),
            day(tomorrow),
            self.said,
            self.reply,
        )
    }
}

/// Asks the model to update affection, trust and mood, and to note lasting facts.
/// `known` are the memories most related to this exchange, numbered, so the model can
/// correct or retire one instead of adding a contradicting duplicate.
///
/// The examples are earlier turns, not part of the instructions: a 4B model shown an empty
/// shape answers with the empty shape, and one shown a filled shape copies its numbers.
/// `examples/reflection_eval.rs` checks the wording against a real model.
pub fn reflection_request(
    c: &Character,
    user_name: &str,
    user_text: &str,
    reply: &str,
    known: &[Memory],
) -> Vec<ChatMessage> {
    let name = c.name.as_str();
    let user = match user_name.trim() {
        "" => "The user",
        n => n,
    };
    let mut known_text = String::new();
    for (i, m) in known.iter().enumerate() {
        known_text.push_str(&format!("{}. {}\n", i + 1, m.text));
    }
    if known_text.is_empty() {
        known_text = "(none)\n".into();
    }
    let example = |known: &str, mood: &str, said: &str, reply: &str, answer: Value| {
        let exchange = Exchange {
            known,
            affection: 50,
            trust: 50,
            mood,
            today: NaiveDate::from_ymd_opt(2026, 3, 3).unwrap_or_default(),
            said,
            reply,
        };
        [
            ChatMessage::new("user", exchange.render(user, name)),
            ChatMessage::new("assistant", answer.to_string()),
        ]
    };
    let mut out = vec![ChatMessage::new(
        "system",
        format!(
            "After each exchange in a story, you note what {user} revealed about themself and how \
             {name}, the character, feels now. Answer with JSON only.\n\
             \"memories\": new lasting facts from {user}'s own words: their life, people, plans, tastes, \
             health, dates, promises. Each has \"text\" and \"category\" (about you, relationship, events, \
             preferences or promises). Usually there are none: small talk, jokes, questions, and whatever \
             {name} says about themself are not facts about {user}.\n\
             \"update\": known facts that changed, each with its \"number\" and the new \"text\". \
             \"forget\": numbers of known facts that are over. Never list a known fact again in \"memories\".\n\
             \"affection\" and \"trust\" (0-100) move by 0-2 in everyday exchanges and by at most 4 in \
             meaningful ones. \"mood\" is one or two words for how {name} feels.\n\
             Every fact makes sense on its own: use names, not \"he\" or \"it\", and real dates, not \
             \"tomorrow\". Write facts in the language {user} writes in.",
        ),
    )];
    out.extend(example(
        &format!("1. {user} drives an old van\n2. {user} rents a room from Olga\n"),
        "calm",
        "I sold the van, I ride a bike now. And I left Olga's place! My cousin Ivo carried everything.",
        "Look at you, starting fresh!",
        json!({
            "memories": [{"text": format!("{user} has a cousin named Ivo"), "category": "about you"}],
            "update": [{"number": 1, "text": format!("{user} sold the van and rides a bike")}],
            "forget": [2], "affection": 51, "trust": 51, "mood": "proud",
        }),
    ));
    out.extend(example(
        &format!("1. {user} rides a bike\n"),
        "proud",
        "lol ok. what music do you like? should I learn to dance?",
        "Yes! I love old boleros, my aunt Vera used to sing them.",
        json!({
            "memories": [], "update": [], "forget": [],
            "affection": 51, "trust": 50, "mood": "wistful",
        }),
    ));
    out.extend(example(
        "(none)\n",
        "wistful",
        "El viernes empiezo un curso de cocina",
        "¡Qué rico!",
        json!({
            "memories": [{
                "text": format!("{user} empieza un curso de cocina el 6 de marzo de 2026"),
                "category": "events",
            }],
            "update": [], "forget": [], "affection": 51, "trust": 50, "mood": "happy",
        }),
    ));
    out.push(ChatMessage::new(
        "user",
        Exchange {
            known: &known_text,
            affection: c.relationship.affection,
            trust: c.relationship.trust,
            mood: &c.relationship.mood,
            today: Local::now().date_naive(),
            said: user_text,
            reply,
        }
        .render(user, name),
    ));
    out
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

    /// Drops noted facts that are only about the character ("Mia likes sad films"). Small models
    /// note those however plainly they're told not to. Her words stay in the chat, where recall
    /// finds them. What she promised, and anything that names the user, is kept.
    pub fn drop_facts_about(&mut self, character: &str, user: &str) {
        let user = user.trim().to_lowercase();
        let full = character.trim().to_lowercase();
        let first = full.split_whitespace().next().unwrap_or("").to_string();
        let starts_with = |text: &str, name: &str| {
            !name.is_empty()
                && text
                    .strip_prefix(name)
                    .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
        };
        self.memories.retain(|m| {
            let text = m.get("text").unwrap_or(m).as_str().unwrap_or("");
            let text = text.trim().to_lowercase();
            let category = m.get("category").and_then(Value::as_str).unwrap_or("");
            let promise = category.trim().eq_ignore_ascii_case("promises");
            let names_user = (!user.is_empty() && text.contains(&user)) || text.contains("user");
            promise || names_user || !(starts_with(&text, &full) || starts_with(&text, &first))
        });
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
    max_words: u32,
) -> Vec<ChatMessage> {
    let mut transcript = String::new();
    let mut day: Option<String> = None;
    for m in messages {
        let who = match m.role {
            Role::User => user_name,
            Role::Character => c.name.as_str(),
            Role::Narrator => "Narrator",
            Role::Direction => continue,
        };
        let when = short_date(&m.created_at);
        if when.is_some() && when != day {
            transcript.push_str(&format!("({})\n", when.as_deref().unwrap_or_default()));
            day = when;
        }
        transcript.push_str(&format!("{who}: {}\n", m.text()));
    }
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You keep the running story summary for a long conversation between {name} and {user}. \
                 Merge the earlier summary with the new messages into one summary of at most {max_words} words, in past tense, \
                 keeping names, places, dates, promises, feelings, inside jokes and anything {name} should remember. \
                 Keep what the earlier summary says unless the new messages change it, and shorten small talk first. \
                 Write in the language of the conversation. Plain text only.",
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
    fn reflection_request_follows_its_examples() {
        let mut c = Character {
            name: "Mia".into(),
            age: 26,
            ..Default::default()
        };
        c.relationship.affection = 73;
        let known = [Memory {
            text: "Leo has a cat".into(),
            ..Default::default()
        }];
        let r = reflection_request(&c, "Leo", "hi", "hello", &known);
        // Strict chat templates need the roles to take turns after the system message.
        assert_eq!(r[0].role, "system");
        for (i, m) in r[1..].iter().enumerate() {
            assert_eq!(m.role, if i % 2 == 0 { "user" } else { "assistant" });
        }
        let last = r.last().unwrap();
        assert_eq!(last.role, "user");
        assert!(last.content.contains("1. Leo has a cat\n"));
        assert!(last.content.contains("affection 73"));
        assert!(last
            .content
            .contains("Leo said: hi\nMia replied (about Mia, not Leo): hello"));
        // The example answers are ones Ember itself can read.
        for m in r.iter().filter(|m| m.role == "assistant") {
            let v = extract_json(&m.content).unwrap();
            let a: Reflection = serde_json::from_value(v).unwrap();
            assert!(a.memory_items().len() <= 1 && a.updates(2).len() <= 1);
        }
        // A profile without a name still reads as a sentence.
        let r = reflection_request(&c, " ", "hi", "hello", &[]);
        assert!(r.last().unwrap().content.contains("The user said: hi"));
        assert!(r
            .last()
            .unwrap()
            .content
            .starts_with("Known facts:\n(none)\n"));
    }

    #[test]
    fn facts_about_the_character_are_dropped() {
        let mut r: Reflection = serde_json::from_str(
            r#"{"memories":[
                {"text":"Mia has two brothers","category":"relationship"},
                "Mia's favourite season is autumn",
                {"text":"Mia promised to bake a cake","category":"promises"},
                {"text":"Mia and Leo met in Porto","category":"events"},
                {"text":"Miami is where the office is","category":"events"},
                {"text":"Leo has two brothers","category":"about you"},
                {"category":"about you"}]}"#,
        )
        .unwrap();
        r.drop_facts_about("Mia Rossi", "Leo");
        let left: Vec<String> = r.memory_items().into_iter().map(|(t, _)| t).collect();
        assert_eq!(
            left,
            [
                "Mia promised to bake a cake",
                "Mia and Leo met in Porto",
                "Miami is where the office is",
                "Leo has two brothers"
            ]
        );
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
