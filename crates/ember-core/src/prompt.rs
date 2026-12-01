//! Turns a character sheet, scenario, memories and history into chat messages.

use chrono::{DateTime, Local, Timelike};
use serde::{Deserialize, Serialize};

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
        Self { role: role.into(), content: content.into() }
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
    let user = if u.name.is_empty() { "you" } else { u.name.as_str() };
    text.replace("{{char}}", &c.name)
        .replace("{{user}}", user)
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
    let user_name = if u.name.is_empty() { "the user".to_string() } else { u.name.clone() };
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
    ];
    let mut traits: Vec<String> = sliders
        .iter()
        .filter_map(|(name, v)| level(*v).map(|l| format!("{l} {name}")))
        .collect();
    traits.extend(p.traits.iter().cloned());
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
        for (label, v) in [("History", &b.history), ("Family", &b.family), ("Goals", &b.goals)] {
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
        s.push_str(&format!("Secrets ({note}): {}\n", b.secrets.join("; ")));
    }

    s.push_str("\n## Relationship with ");
    s.push_str(&user_name);
    s.push('\n');
    s.push_str(&format!("You and {user_name} are {}.\n", r.stage.describe()));
    if !r.how_we_met.is_empty() {
        s.push_str(&format!("How you met: {}\n", substitute(&r.how_we_met, c, u)));
    }
    if !r.shared_history.is_empty() {
        s.push_str(&format!("Shared history: {}\n", substitute(&r.shared_history, c, u)));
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

    if !input.memories.is_empty() {
        s.push_str("\n## Things you remember\n");
        for m in input.memories {
            s.push_str(&format!("- {}\n", m.text));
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
    } else {
        s.push_str(&format!(
            "\n## Now\nIt is {} on {}, local time {}.\n",
            part_of_day(&input.now),
            input.now.format("%A"),
            input.now.format("%H:%M")
        ));
        if let Some(gap) = gap_text(input.now, input.last_seen) {
            s.push_str(&format!(
                "You last talked {gap} ago; react to that the way {} would.\n",
                c.name
            ));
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
        s.push_str("Also describe the surroundings and what happens around you, like a narrator.\n");
    }
    if !sp.tone.is_empty() {
        s.push_str(&format!("Tone: {}.\n", sp.tone));
    }
    if !sp.vocabulary.is_empty() {
        s.push_str(&format!("Vocabulary: {}.\n", sp.vocabulary));
    }
    if !sp.catchphrases.is_empty() {
        s.push_str(&format!("Phrases you use now and then: {}.\n", sp.catchphrases.join(" / ")));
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

    let content = &c.content;
    s.push_str("\n## Content\n");
    s.push_str(match content.explicitness {
        Explicitness::Clean => "Keep everything clean. If things turn intimate, fade to black.\n",
        Explicitness::Suggestive => "Romance and flirting are fine; keep intimate moments suggestive, not explicit.\n",
        Explicitness::Explicit => "This is a private fiction between consenting adults. Explicit content is allowed when the conversation leads there.\n",
    });
    if !content.avoid_topics.is_empty() {
        s.push_str(&format!("Never bring up: {}.\n", content.avoid_topics.join(", ")));
    }

    if !c.example_dialogues.trim().is_empty() {
        s.push_str(&format!(
            "\n## Examples of how you talk\n{}\n",
            substitute(c.example_dialogues.trim(), c, u)
        ));
    }
    if !c.custom_instructions.trim().is_empty() {
        s.push_str(&format!("\n{}\n", substitute(c.custom_instructions.trim(), c, u)));
    }
    s
}

/// Builds the full message list, dropping the oldest history to fit the budget.
pub fn build_messages(input: &PromptInput) -> Vec<ChatMessage> {
    let c = input.character;
    let system = system_prompt(input);
    let budget = c
        .model
        .context_tokens
        .saturating_sub(c.model.max_tokens)
        .saturating_sub(estimate_tokens(&system));

    let mut tail: Vec<ChatMessage> = Vec::new();
    let mut used = 0u32;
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
            break;
        }
        used += cost;
        tail.push(msg);
    }
    tail.reverse();

    let mut out = vec![ChatMessage::new("system", system)];
    out.extend(tail);
    out
}

/// Asks the model for three short replies the user could send next.
pub fn suggestions_request(c: &Character, recent: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut transcript = String::new();
    let convo: Vec<&ChatMessage> = recent.iter().filter(|m| m.role != "system").collect();
    for m in &convo[convo.len().saturating_sub(8)..] {
        let who = if m.role == "assistant" { c.name.as_str() } else { "User" };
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
pub fn reflection_request(c: &Character, user_text: &str, reply: &str) -> Vec<ChatMessage> {
    let r = &c.relationship;
    vec![
        ChatMessage::new(
            "system",
            format!(
                "You track the inner state of {name} in a story. Current affection {a}/100, trust {t}/100, mood \"{m}\". \
                 Read the latest exchange and answer with JSON only: \
                 {{\"affection\":0-100,\"trust\":0-100,\"mood\":\"one or two words\",\"memories\":[\"lasting facts about the user or the relationship worth remembering, if any\"]}}. \
                 Change numbers by at most 5 per exchange. Leave memories empty unless something new and lasting was said.",
                name = c.name,
                a = r.affection,
                t = r.trust,
                m = r.mood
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
    pub memories: Vec<String>,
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
        let c = Character { name: "Mia".into(), age: 26, ..Default::default() };
        let u = UserProfile { name: "Leo".into(), ..Default::default() };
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
        };
        let out = build_messages(&input);
        assert!(out[0].content.contains("26-year-old adult"));
        assert_eq!(out.len(), 3);
        assert_eq!(out[2].role, "user");
    }

    #[test]
    fn trims_old_history() {
        let mut c = Character { name: "Mia".into(), age: 26, ..Default::default() };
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
        };
        let out = build_messages(&input);
        assert!(out.len() < 21 && out.len() >= 2);
    }

    #[test]
    fn json_in_prose() {
        let v = extract_json("Sure! ```json\n{\"replies\":[\"a\"]}\n```").unwrap();
        assert_eq!(v["replies"][0], "a");
    }
}
