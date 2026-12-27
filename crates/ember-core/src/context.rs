//! Decides what goes into a model's limited context for one reply.
//!
//! The context is one budget shared by five things, in this order in the prompt:
//!
//! 1. who the character is, with pinned memories (stable),
//! 2. the story so far, a summary of messages that no longer fit (changes now and then),
//! 3. recent messages, word for word (grows at the end),
//! 4. a background note with the time, feelings, and the facts and past moments that relate
//!    to what is being said (new for every reply),
//! 5. the newest message.
//!
//! The order matters for speed. Local engines keep their work on the previous prompt and redo
//! only what follows the first difference, so whatever changes every time goes near the end.
//! For the same reason old messages leave in batches: dropping one per reply would move the
//! start of the chat, and make the engine read all of it again, every single time.

use std::collections::HashSet;

use serde::Serialize;

use crate::character::ModelSettings;
use crate::chat::{Memory, Message, Role};
use crate::prompt::{
    active_lore, background_note, estimate_tokens, lore_line, memory_line, reply_note, short_date,
    substitute, system_prompt, ChatMessage, Detail, PromptInput,
};
use crate::recall::{self, Query};

/// When recent messages outgrow their budget, the oldest go until this share is left.
const KEEP_AFTER_TRIM: f64 = 0.7;
/// The character sheet gives up optional examples when it takes more than this share.
const MAX_SHEET_SHARE: f64 = 0.55;
/// Pinned memories may take up to this share; the rest of them compete like any other memory.
const MAX_PINNED_SHARE: f64 = 0.15;
/// Recent messages keep at least this share, even when the sheet is huge.
const MIN_RECENT_SHARE: f64 = 0.25;
/// Beyond this, more recalled text distracts more than it helps, however large the context.
const MAX_RECALL_TOKENS: u32 = 3000;
/// Longest quote from a past message, in characters.
const QUOTE_CHARS: usize = 280;
/// With fewer related memories than this, the newest ones fill in, so the character isn't
/// blank when the user only says "good morning".
const MIN_FACTS: usize = 4;

/// The messages to send, and what went into them.
pub struct Built {
    pub messages: Vec<ChatMessage>,
    /// How many messages from the start of the chat were left out.
    pub dropped: usize,
    pub report: ContextReport,
}

/// Where the context went for one reply, in estimated tokens. Shown to the user.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContextReport {
    /// The whole context, and the part of it held back for the reply.
    pub window: u32,
    pub reply: u32,
    pub sheet: u32,
    pub pinned: u32,
    pub summary: u32,
    pub background: u32,
    pub recent: u32,
    pub recent_messages: usize,
    pub older_messages: usize,
    /// The character sheet was too long for this context, so its examples were left out.
    pub sheet_trimmed: bool,
    /// Ids of the memories in this prompt, pinned ones included.
    pub memory_ids: Vec<String>,
    pub moments: Vec<Moment>,
}

/// A piece of the chat from before the messages the model can see, brought back.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    pub message_id: String,
    pub date: Option<String>,
    pub text: String,
}

/// Tokens usable for the prompt: the context without the reply, and without a margin because
/// token counts are estimates.
pub fn prompt_room(m: &ModelSettings) -> u32 {
    let reply = reply_reserve(m);
    m.context_tokens
        .saturating_sub(reply)
        .saturating_sub(m.context_tokens / 25 + 32)
}

fn reply_reserve(m: &ModelSettings) -> u32 {
    m.max_tokens.min(m.context_tokens / 2)
}

fn share(of: u32, part: f64) -> u32 {
    (of as f64 * part) as u32
}

fn as_chat_message(m: &Message, name: &str, latest: bool) -> Option<ChatMessage> {
    let text = m.text();
    Some(match m.role {
        Role::User => ChatMessage::new("user", text),
        Role::Character => ChatMessage::new("assistant", text),
        Role::Narrator => ChatMessage::new("user", format!("[Narration: {text}]")),
        // Only the latest direction stays in force; older ones already shaped the replies.
        Role::Direction if latest => {
            ChatMessage::new("system", format!("[Direction for {name}: {text}]"))
        }
        Role::Direction => return None,
    })
}

/// The first message to send word for word. Replays the chat from `from`: each time it
/// outgrows `budget`, the oldest messages go until 70% of it is left. The answer therefore
/// stays the same for many messages in a row, then moves by a batch.
fn window_start(costs: &[u32], from: usize, budget: u32) -> usize {
    let keep = share(budget, KEEP_AFTER_TRIM);
    let mut start = from;
    let mut used: u64 = 0;
    for (i, cost) in costs.iter().enumerate().skip(from) {
        used += *cost as u64;
        if used > budget as u64 {
            while start < i && used > keep as u64 {
                used -= costs[start] as u64;
                start += 1;
            }
        }
    }
    start
}

/// Splits the context for this reply and writes the prompt.
pub fn build(input: &PromptInput) -> Built {
    let c = input.character;
    let u = input.user;
    let room = prompt_room(&c.model);
    let ignore = [c.name.as_str(), u.name.as_str()];

    // Pinned memories, up to their share. Those past it can still be recalled.
    let mut pinned: Vec<&Memory> = Vec::new();
    let mut others: Vec<&Memory> = Vec::new();
    let mut pinned_cost = 0;
    for m in input.memories.iter().filter(|m| m.retired_at.is_none()) {
        let cost = estimate_tokens(&memory_line(m, c, u));
        if m.pinned && pinned_cost + cost <= share(room, MAX_PINNED_SHARE) {
            pinned_cost += cost;
            pinned.push(m);
        } else {
            others.push(m);
        }
    }

    // A summary that covers more than this history tells what hasn't happened yet: the user
    // is regenerating an older reply.
    let summary = input
        .summary
        .filter(|(upto, t)| *upto <= input.history.len() && !t.trim().is_empty());

    // The sheet, giving up examples when it would crowd out the chat.
    let full = Detail {
        liked_examples: 6,
        example_dialogues: true,
    };
    let steps = [(6, true), (2, true), (0, true), (0, false)].map(|(l, e)| Detail {
        liked_examples: l,
        example_dialogues: e,
    });
    let sheet_with = |d: Detail| system_prompt(input, d, &pinned, None);
    let detail = steps
        .into_iter()
        .find(|d| estimate_tokens(&sheet_with(*d)) <= share(room, MAX_SHEET_SHARE))
        .unwrap_or(steps[3]);
    let sheet = sheet_with(detail);
    let sheet_trimmed = sheet != sheet_with(full);
    let sheet_cost = estimate_tokens(&sheet);
    let system = system_prompt(input, detail, &pinned, summary.map(|(_, t)| t));
    let system_cost = estimate_tokens(&system);

    // What is new for every reply, before anything is recalled.
    let note_reminder = reply_note(c, input.history);
    let fixed = estimate_tokens(&background_note(input, "", "", ""))
        + note_reminder.as_deref().map_or(0, estimate_tokens);

    let free = room.saturating_sub(system_cost).saturating_sub(fixed);
    let least_recent = share(room, MIN_RECENT_SHARE);
    let recall_budget = share(room, c.consistency.memory_share.min(60) as f64 / 100.0)
        .min(MAX_RECALL_TOKENS)
        .min(free.saturating_sub(least_recent));
    let recent_budget = free - recall_budget;

    // Recent messages, word for word.
    let last = input.history.len().saturating_sub(1);
    let turns: Vec<Option<ChatMessage>> = input
        .history
        .iter()
        .enumerate()
        .map(|(i, m)| as_chat_message(m, &c.name, i + 1 >= last))
        .collect();
    let costs: Vec<u32> = turns
        .iter()
        .map(|t| t.as_ref().map_or(0, |t| estimate_tokens(&t.content)))
        .collect();
    let total: u64 = costs.iter().map(|c| *c as u64).sum();
    let start = if total <= recent_budget as u64 {
        0
    } else {
        window_start(&costs, summary.map_or(0, |(n, _)| n), recent_budget)
    };
    let recent_cost: u32 = costs[start.min(costs.len())..].iter().sum();

    // What relates to the moment: lore, facts, then quotes from before the recent messages.
    let window = c.consistency.recall_window.max(1) as usize;
    let query = Query::from_history(input.history, window, &ignore);
    let mut left = recall_budget;
    let mut take = |text: &str, limit: u32| -> bool {
        let cost = estimate_tokens(text);
        let ok = cost <= left.min(limit);
        if ok {
            left -= cost;
        }
        ok
    };

    let mut lore = String::new();
    for e in active_lore(c, &recall::recent_text(input.history, window)) {
        if !e.always {
            let line = lore_line(e, c, u);
            if take(&line, recall_budget / 2) {
                lore.push_str(&line);
            }
        }
    }

    let visible: HashSet<&str> = input.history[start..]
        .iter()
        .map(|m| m.id.as_str())
        .filter(|id| !id.is_empty())
        .collect();
    // A fact learned from a message the model can still read adds nothing.
    others.retain(|m| {
        !m.source_message_id
            .as_deref()
            .is_some_and(|id| visible.contains(id))
    });
    let slots = c.consistency.memory_slots as usize;
    let mut facts: Vec<&Memory> = recall::related_memories(&others, &query);
    facts.truncate(slots);
    for m in &others {
        if facts.len() >= MIN_FACTS.min(slots) {
            break;
        }
        if !facts.iter().any(|f| f.id == m.id) {
            facts.push(m);
        }
    }
    let mut fact_lines = String::new();
    let mut memory_ids: Vec<String> = pinned.iter().map(|m| m.id.clone()).collect();
    let mut fact_room = recall_budget / 2;
    for m in facts {
        let line = memory_line(m, c, u);
        if take(&line, fact_room) {
            fact_room -= estimate_tokens(&line);
            fact_lines.push_str(&line);
            memory_ids.push(m.id.clone());
        }
    }

    let past = &input.history[..start];
    let mut quoted: Vec<bool> = vec![false; past.len()];
    let quote = |i: usize| -> String {
        let m = &past[i];
        let text = recall::excerpt(&substitute(m.text(), c, u), &query, QUOTE_CHARS);
        match m.role {
            Role::Character => format!("{}: {text}", c.name),
            Role::User if u.name.is_empty() => format!("User: {text}"),
            Role::User => format!("{}: {text}", u.name),
            _ => format!("({text})"),
        }
    };
    if slots > 0 {
        for i in recall::related_messages(past, &query) {
            if !quoted[i] && take(&format!("- (30 Sep 2026) {}\n", quote(i)), u32::MAX) {
                quoted[i] = true;
            }
        }
    }
    let mut moments: Vec<Moment> = Vec::new();
    let mut previous = None;
    for i in (0..past.len()).filter(|i| quoted[*i]) {
        let line = quote(i);
        match moments.last_mut() {
            // Neighbouring lines read as one exchange.
            Some(m) if previous.is_some_and(|p: usize| p + 1 == i) => {
                m.text.push_str("\n  ");
                m.text.push_str(&line);
            }
            _ => moments.push(Moment {
                message_id: past[i].id.clone(),
                date: short_date(&past[i].created_at),
                text: line,
            }),
        }
        previous = Some(i);
    }
    let moment_lines: String = moments
        .iter()
        .map(|m| match &m.date {
            Some(d) => format!("- ({d}) {}\n", m.text),
            None => format!("- {}\n", m.text),
        })
        .collect();

    let mut note = background_note(input, &lore, &fact_lines, &moment_lines);
    if let Some(r) = note_reminder {
        note.push('\n');
        note.push_str(&r);
    }
    let background = estimate_tokens(&note);

    let recent: Vec<ChatMessage> = turns.into_iter().skip(start).flatten().collect();
    let mut messages = Vec::with_capacity(recent.len() + 2);
    messages.push(ChatMessage::new("system", system));
    let recent_messages = recent.len();
    messages.extend(recent);
    // Just before the newest message, so it is fresh when the model answers.
    let at = messages.len().max(2) - 1;
    messages.insert(at, ChatMessage::new("system", note));

    Built {
        messages,
        dropped: start,
        report: ContextReport {
            window: c.model.context_tokens,
            reply: reply_reserve(&c.model),
            sheet: sheet_cost.saturating_sub(pinned_cost),
            pinned: pinned_cost,
            summary: system_cost - sheet_cost.min(system_cost),
            background,
            recent: recent_cost,
            recent_messages,
            older_messages: start,
            sheet_trimmed,
            memory_ids,
            moments,
        },
    }
}

/// How long the summary may get, in words: a quarter page for small contexts, about a page for
/// large ones.
pub fn summary_words(m: &ModelSettings) -> u32 {
    (m.context_tokens / 32).clamp(150, 600)
}

/// Splits messages into runs that each fit one summary request.
pub fn summary_batches<'a>(messages: &'a [Message], m: &ModelSettings) -> Vec<&'a [Message]> {
    // Room for the instructions, the earlier summary and the new one.
    let words = summary_words(m);
    let budget = m.context_tokens.saturating_sub(400 + words * 4).max(400);
    let mut out = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, msg) in messages.iter().enumerate() {
        let cost = estimate_tokens(msg.text()) + 8;
        if used + cost > budget && i > start {
            out.push(&messages[start..i]);
            (start, used) = (i, 0);
        }
        used += cost;
    }
    if start < messages.len() {
        out.push(&messages[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::{Character, LoreEntry};
    use crate::chat::{Scenario, UserProfile};
    use chrono::{DateTime, Local, TimeZone};

    fn msg(i: usize, role: Role, t: &str) -> Message {
        Message {
            id: format!("m{i}"),
            chat_id: String::new(),
            role,
            variants: vec![t.into()],
            active: 0,
            created_at: String::new(),
        }
    }

    fn mem(t: &str) -> Memory {
        Memory {
            id: t.into(),
            text: t.into(),
            ..Default::default()
        }
    }

    struct Case {
        c: Character,
        u: UserProfile,
        sc: Scenario,
        memories: Vec<Memory>,
        history: Vec<Message>,
        now: DateTime<Local>,
        last_seen: Option<DateTime<Local>>,
        summary: Option<(usize, String)>,
    }

    impl Case {
        fn new() -> Self {
            Self {
                c: Character {
                    name: "Mia".into(),
                    age: 26,
                    ..Default::default()
                },
                u: UserProfile {
                    name: "Leo".into(),
                    ..Default::default()
                },
                sc: Scenario::default(),
                memories: Vec::new(),
                history: Vec::new(),
                now: Local.with_ymd_and_hms(2026, 5, 3, 15, 0, 0).unwrap(),
                last_seen: None,
                summary: None,
            }
        }

        /// `n` messages about nothing in particular, taking turns.
        fn chatter(mut self, n: usize) -> Self {
            for _ in 0..n {
                let i = self.history.len();
                let role = if i % 2 == 0 {
                    Role::User
                } else {
                    Role::Character
                };
                self.history
                    .push(msg(i, role, &format!("filler {i} {}", "blah ".repeat(30))));
            }
            self
        }

        fn say(mut self, role: Role, t: &str) -> Self {
            self.history.push(msg(self.history.len(), role, t));
            self
        }

        fn ctx(mut self, tokens: u32) -> Self {
            self.c.model.context_tokens = tokens;
            self
        }

        fn build(&self) -> Built {
            build(&PromptInput {
                character: &self.c,
                user: &self.u,
                scenario: &self.sc,
                memories: &self.memories,
                history: &self.history,
                now: self.now,
                last_seen: self.last_seen,
                summary: self.summary.as_ref().map(|(n, t)| (*n, t.as_str())),
            })
        }
    }

    fn size(b: &Built) -> u32 {
        b.messages.iter().map(|m| estimate_tokens(&m.content)).sum()
    }

    fn note(b: &Built) -> &str {
        &b.messages[b.messages.len() - 2].content
    }

    #[test]
    fn says_adult_and_keeps_order() {
        let b = Case::new()
            .say(Role::Character, "hi")
            .say(Role::User, "hey")
            .build();
        assert!(b.messages[0].content.contains("26-year-old adult"));
        let roles: Vec<&str> = b.messages.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["system", "assistant", "system", "user"]);
        assert!(note(&b).contains("Stay in character as Mia, 26 years old"));
        // Nothing said yet: still a valid prompt.
        assert_eq!(Case::new().build().messages.len(), 2);
    }

    #[test]
    fn knows_date_and_gap_inside_a_scene() {
        let mut k = Case::new().say(Role::User, "I'm back");
        k.sc.setup = "A lazy evening at home.".into();
        k.last_seen = Some(k.now - chrono::Duration::days(3));
        k.c.learned.liked_examples = vec!["{{user}}: hi\n{{char}}: hey you".into()];
        let b = k.build();
        assert!(note(&b).contains("3 days ago"), "{}", note(&b));
        assert!(note(&b).contains("3 May 2026"));
        assert!(b.messages[0].content.contains("Leo: hi\nMia: hey you"));
        assert!(b.messages[0].content.contains("A lazy evening"));
    }

    #[test]
    fn always_fits_and_always_has_the_newest_message() {
        for ctx in [1024, 2048, 4096, 8192, 32768] {
            for n in [0, 5, 60, 400] {
                let mut k = Case::new()
                    .ctx(ctx)
                    .chatter(n)
                    .say(Role::User, "so, pizza?");
                k.c.example_dialogues = "Mia: words words\n".repeat(400);
                k.memories = (0..300).map(|i| mem(&format!("pizza fact {i}"))).collect();
                for m in &mut k.memories[..150] {
                    m.pinned = true;
                }
                k.summary = Some((n.min(10), "They talked. ".repeat(40)));
                let b = k.build();
                assert_eq!(b.messages.last().unwrap().content, "so, pizza?");
                if ctx >= 2048 {
                    let room = ctx - k.c.model.max_tokens;
                    assert!(size(&b) <= room, "{ctx} {n}: {} > {room}", size(&b));
                }
            }
        }
    }

    #[test]
    fn long_words_and_other_scripts_fit_too() {
        let mut k = Case::new().ctx(4096);
        for i in 0..80 {
            k.history.push(msg(
                i,
                Role::User,
                &"今日はとても楽しかったです。".repeat(6),
            ));
        }
        let b = k.build();
        assert!(b.dropped > 0);
        // One token per character is a fair count for Japanese, four characters for English.
        let all: String = b.messages.iter().map(|m| m.content.as_str()).collect();
        let japanese = all.chars().filter(|c| !c.is_ascii()).count();
        let tokens = japanese + (all.chars().count() - japanese) / 4;
        assert!(japanese > 1000 && tokens < 4096 - 400, "{tokens}");
    }

    #[test]
    fn brings_back_the_moment_that_was_dropped() {
        let k = Case::new()
            .ctx(4096)
            .say(Role::User, "My sister Ana moved to Lima.")
            .say(Role::Character, "You'll miss her!")
            .chatter(200)
            .say(Role::User, "Do you remember where my sister lives?");
        let b = k.build();
        assert!(b.dropped > 2);
        assert!(note(&b).contains("Leo: My sister Ana moved to Lima."));
        assert_eq!(b.report.moments[0].message_id, "m0");
        assert!(b.report.moments[0].text.contains("Mia: You'll miss her!"));
        // While it is still in view it isn't repeated.
        let short = Case::new()
            .say(Role::User, "My sister Ana moved to Lima.")
            .say(Role::User, "Do you remember where my sister lives?")
            .build();
        assert!(short.report.moments.is_empty());
        assert_eq!(short.dropped, 0);
    }

    #[test]
    fn facts_are_related_not_redundant() {
        let mut k = Case::new()
            .say(Role::User, "I adopted a dog, Pixel")
            .say(Role::User, "Pixel ate my shoe");
        k.memories = vec![
            Memory {
                source_message_id: Some("m0".into()),
                ..mem("Leo has a dog named Pixel")
            },
            mem("Pixel is scared of thunder"),
            Memory {
                retired_at: Some("2026-01-01T00:00:00Z".into()),
                ..mem("Pixel is a goldfish")
            },
        ];
        let b = k.build();
        assert!(note(&b).contains("scared of thunder"));
        assert!(
            !note(&b).contains("named Pixel"),
            "still visible in the chat"
        );
        assert!(!note(&b).contains("goldfish"), "no longer true");
        k.c.consistency.memory_slots = 0;
        assert!(!note(&k.build()).contains("thunder"));
    }

    #[test]
    fn pinned_come_first_and_cannot_flood() {
        let mut k = Case::new().ctx(4096).say(Role::User, "hello");
        k.memories = (0..200)
            .map(|i| Memory {
                pinned: true,
                ..mem(&format!("pinned number {i} with some words"))
            })
            .collect();
        let b = k.build();
        assert!(b.messages[0].content.contains("pinned number 0 "));
        assert!(b.report.pinned <= 4096 * 15 / 100);
        assert!(b.report.memory_ids.len() < 200);
    }

    #[test]
    fn the_start_moves_in_batches() {
        let mut k = Case::new().ctx(4096).chatter(60);
        let mut moves = 0;
        let mut before = k.build().dropped;
        for _ in 0..60 {
            k = k.chatter(1);
            let now = k.build().dropped;
            assert!(now >= before);
            moves += (now != before) as usize;
            before = now;
        }
        assert!(moves <= 8, "moved {moves} times in 60 messages");
    }

    #[test]
    fn only_the_end_changes_between_replies() {
        let mut k = Case::new().say(Role::User, "hi").chatter(5);
        k.c.lore.push(LoreEntry {
            keys: vec!["bakery".into()],
            text: "Le Petit Four".into(),
            ..Default::default()
        });
        k.memories = vec![mem("Leo works at a bakery")];
        let a = k.build();
        k.c.relationship.affection += 3;
        k.c.relationship.mood = "giddy".into();
        k = k
            .say(Role::Character, "hello")
            .say(Role::User, "the bakery was busy");
        let b = k.build();
        assert!(note(&b).contains("Le Petit Four") && note(&b).contains("works at a bakery"));
        // Everything up to the note of the previous prompt is untouched.
        let same = a.messages.len() - 2;
        assert_eq!(a.messages[..same], b.messages[..same]);
    }

    #[test]
    fn summary_marks_the_start_unless_it_tells_the_future() {
        let mut k = Case::new().ctx(4096).chatter(100);
        k.summary = Some((90, "They moved to Lima.".into()));
        let b = k.build();
        assert_eq!(b.dropped, 90);
        assert!(b.messages[0].content.contains("They moved to Lima."));
        // Regenerating message 50: the summary knows what comes after it.
        k.history.truncate(50);
        assert!(!k.build().messages[0].content.contains("Lima"));
        // The whole chat fits (say, a larger context now): nothing is left out.
        let mut small = Case::new().chatter(6);
        small.summary = Some((4, "Old summary.".into()));
        assert_eq!(small.build().dropped, 0);
    }

    #[test]
    fn a_huge_sheet_gives_up_examples_first() {
        let mut k = Case::new().ctx(4096).chatter(40);
        k.c.example_dialogues = "Mia: la la la\n".repeat(1000);
        k.c.backstory.history = "Grew up in Lima.".into();
        let b = k.build();
        assert!(b.report.sheet_trimmed);
        assert!(b.messages[0].content.contains("Grew up in Lima."));
        assert!(!b.messages[0].content.contains("la la la"));
        assert!(b.report.recent_messages > 5);
        assert!(!Case::new().build().report.sheet_trimmed);
    }

    #[test]
    fn summary_requests_fit() {
        let k = Case::new().ctx(2048).chatter(200);
        let batches = summary_batches(&k.history, &k.c.model);
        assert_eq!(batches.iter().map(|b| b.len()).sum::<usize>(), 200);
        for b in &batches {
            let req = crate::prompt::summary_request(&k.c, Some("so far"), b, "Leo", 150);
            let cost: u32 = req.iter().map(|m| estimate_tokens(&m.content)).sum();
            assert!(cost + 300 <= 2048, "{cost}");
        }
    }
}
