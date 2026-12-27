//! Finds what is worth bringing back into a conversation: remembered facts and moments from
//! earlier in the chat that no longer fit the context.
//!
//! Ranking is BM25 over word stems. It needs no embedding model, runs in well under a
//! millisecond on a normal chat, and on conversation benchmarks it stays close to dense
//! retrieval, which most people's local setup doesn't have loaded.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::chat::{Memory, Message, Role};

/// Words too common to say anything about what a text is about.
const STOPWORDS: &str = "\
    the and for are but not you your yours all any can had her hers him his she they \
    them their was were one our out who how what when where why will with would could \
    should this that these those there then than from have has been being into about \
    just like really very much more most some also only even still here today tonight \
    yesterday tomorrow now did does doing done get got gets going gonna want wants know \
    think feel feels felt said says say tell told make made let lets too yes yeah okay \
    well its it's i'm you're don't didn't can't that's she's he's user char time thing \
    things something anything everything always never maybe little lot bit good great \
    nice day way back over after before again because while which each other own same i \
    am an as at be by do go he if in is it me my no of ok on or so to up us we don didn \
    isn wasn won remember";

/// The same for Spanish, Portuguese, French, German and Italian, without accents. Words that mean
/// something in English ("son", "sin", "come") are left out.
const STOPWORDS_OTHER: &str = "\
    que los las una uno unos unas del con por para pero como mas muy este esta esto ese \
    esa eso sus mis tus les nos hay fue ser soy eres estoy estas estan tengo tiene \
    tienes hace hacer cuando donde quien porque tambien ahora hoy ayer manana siempre \
    nunca bien algo nada todo toda todos todas solo sobre desde hasta entre ella ellos \
    nao uma uns umas voce meu minha seu sua isso isto aqui muito tambem quando onde quem \
    tenho tem foi sou estou hoje ontem amanha sempre des une est pas vous nous elle ils \
    avec pour dans sur mais tres mon mes ton tes ses suis avez etait aujourd hier demain \
    toujours jamais der das und ist nicht ich sie wir ihr ein eine einen mit von auf fur \
    auch aber sehr mein meine dein deine bin bist haben habe heute gestern morgen immer \
    che non sono sei piu molto questo questa quello mio tuo tua anche oggi ieri domani";

/// Everyday synonyms, so "kitty" finds the memory about the cat, also across a few languages.
#[rustfmt::skip]
const SYNONYMS: &[(&str, &str)] = &[
    ("kitty", "cat"), ("kitten", "cat"), ("puppy", "dog"), ("doggo", "dog"),
    ("pup", "dog"), ("mom", "mother"), ("mum", "mother"), ("mama", "mother"),
    ("dad", "father"), ("papa", "father"), ("job", "work"), ("office", "work"),
    ("boss", "work"), ("shift", "work"), ("career", "work"), ("bday", "birthday"),
    ("anniv", "anniversary"), ("doc", "doctor"), ("gf", "girlfriend"), ("bf", "boyfriend"),
    ("sis", "sister"), ("bro", "brother"), ("madre", "mother"), ("mamma", "mother"),
    ("mutter", "mother"), ("padre", "father"), ("pai", "father"), ("vater", "father"),
    ("perro", "dog"), ("perrito", "dog"), ("cachorro", "dog"), ("gato", "cat"),
    ("gata", "cat"), ("gatito", "cat"), ("trabajo", "work"), ("trabalho", "work"),
    ("cumple", "birthday"), ("cumpleanos", "birthday"), ("aniversario", "anniversary"), ("hermana", "sister"),
    ("hermano", "brother"), ("novia", "girlfriend"), ("novio", "boyfriend"),
];

fn stopwords() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        STOPWORDS
            .split_whitespace()
            .chain(STOPWORDS_OTHER.split_whitespace())
            .collect()
    })
}

/// Lowercase without the accents people skip when typing fast ("mamá" and "mama" are one word).
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            '’' | '‘' => '\'',
            c => c,
        })
        .collect()
}

/// Reduces a word to a rough stem so "cats", "cat" and "allergic"/"allergy" can meet.
fn stem(w: &str) -> String {
    let w = SYNONYMS
        .iter()
        .find(|(k, _)| *k == w)
        .map(|(_, v)| *v)
        .unwrap_or(w);
    let mut w = w.to_string();
    for suf in [
        "ingly", "ically", "ing", "edly", "ies", "ied", "ic", "ed", "es", "ly", "y", "s", "e",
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
    let folded = fold(text);
    let mut out = Vec::new();
    for raw in folded.split(|c: char| !(c.is_alphanumeric() || c == '\'')) {
        let raw = raw.trim_matches('\'');
        if stopwords().contains(raw) {
            continue;
        }
        let raw = raw.strip_suffix("'s").unwrap_or(raw);
        if raw.is_empty() || stopwords().contains(raw) {
            continue;
        }
        let chars: Vec<char> = raw.chars().collect();
        if chars.iter().any(|c| (*c as u32) >= 0x2E80) {
            for pair in chars.windows(2) {
                out.push(pair.iter().collect());
            }
            continue;
        }
        if chars.len() >= 3 || (chars.len() == 2 && raw.bytes().all(|b| b.is_ascii_digit())) {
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

/// What is being talked about right now: words with how much each one counts.
#[derive(Debug, Clone, Default)]
pub struct Query {
    terms: HashMap<String, f64>,
}

impl Query {
    /// The newest message counts in full and each older one, up to `window` messages, for less.
    /// `ignore` holds words that match everything, like the two names.
    pub fn from_history(history: &[Message], window: usize, ignore: &[&str]) -> Self {
        let recent = history.iter().rev().take(window.max(1)).map(Message::text);
        Self::weighted(recent, ignore)
    }

    pub fn from_text(text: &str, ignore: &[&str]) -> Self {
        Self::weighted(std::iter::once(text), ignore)
    }

    fn weighted<'a>(newest_first: impl Iterator<Item = &'a str>, ignore: &[&str]) -> Self {
        let ignored: HashSet<String> = ignore.iter().flat_map(|n| words(n)).collect();
        let mut terms: HashMap<String, f64> = HashMap::new();
        let mut weight = 1.0;
        for text in newest_first {
            for w in words(text) {
                if !ignored.contains(&w) {
                    let e = terms.entry(w).or_default();
                    *e = e.max(weight);
                }
            }
            weight *= AGE_WEIGHT;
        }
        Self { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

/// How much each step back in the conversation counts toward what to look up.
const AGE_WEIGHT: f64 = 0.25;
const K1: f64 = 1.2;
const B: f64 = 0.5;

/// BM25 scores of `docs` for `query`, in the same order.
fn bm25(docs: &[Vec<String>], query: &Query) -> Vec<f64> {
    if docs.is_empty() || query.is_empty() {
        return vec![0.0; docs.len()];
    }
    let n = docs.len() as f64;
    let mean = (docs.iter().map(Vec::len).sum::<usize>() as f64 / n).max(1.0);
    let counts: Vec<HashMap<&str, f64>> = docs
        .iter()
        .map(|d| {
            let mut c: HashMap<&str, f64> = HashMap::new();
            for w in d.iter().filter(|w| query.terms.contains_key(*w)) {
                *c.entry(w.as_str()).or_default() += 1.0;
            }
            c
        })
        .collect();
    let mut df: HashMap<&str, f64> = HashMap::new();
    for c in &counts {
        for w in c.keys() {
            *df.entry(w).or_default() += 1.0;
        }
    }
    docs.iter()
        .zip(&counts)
        .map(|(d, c)| {
            let norm = K1 * (1.0 - B + B * d.len() as f64 / mean);
            c.iter()
                .map(|(w, tf)| {
                    let df = df[w];
                    let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
                    query.terms[*w] * idf * tf * (K1 + 1.0) / (tf + norm)
                })
                .sum()
        })
        .collect()
}

/// Indexes with a score, best first, leaving out everything far weaker than the best match.
fn ranked(scores: &[f64], floor: f64) -> Vec<usize> {
    let best = scores.iter().copied().fold(0.0, f64::max);
    let mut idx: Vec<usize> = (0..scores.len())
        .filter(|i| scores[*i] > 0.0 && scores[*i] >= best * floor)
        .collect();
    // Ties keep the given order.
    idx.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    idx
}

/// Memories weaker than this share of the best match are noise that crowds out the chat.
const MEMORY_FLOOR: f64 = 0.2;

/// Memories related to the query, most related first. Unrelated ones are left out: a model
/// shown facts that have nothing to do with the moment tends to bring them up anyway.
pub fn related_memories<'a>(all: &[&'a Memory], query: &Query) -> Vec<&'a Memory> {
    let docs: Vec<Vec<String>> = all.iter().map(|m| words(&m.text)).collect();
    ranked(&bm25(&docs, query), MEMORY_FLOOR)
        .into_iter()
        .map(|i| all[i])
        .collect()
}

/// How much of a neighbour's score a message gets: the answer to "remember my exam?" is often
/// in the line right after the one that says "exam".
const NEIGHBOUR: f64 = 0.5;

/// Indexes of past messages related to the query, most related first.
pub fn related_messages(past: &[Message], query: &Query) -> Vec<usize> {
    let docs: Vec<Vec<String>> = past
        .iter()
        .map(|m| match m.role {
            Role::Direction => Vec::new(),
            _ => words(m.text()),
        })
        .collect();
    let own = bm25(&docs, query);
    let mixed: Vec<f64> = (0..own.len())
        .map(|i| {
            if docs[i].is_empty() {
                return 0.0;
            }
            let before = i.checked_sub(1).map_or(0.0, |j| own[j]);
            let after = own.get(i + 1).copied().unwrap_or(0.0);
            own[i] + NEIGHBOUR * before.max(after)
        })
        .collect();
    ranked(&mixed, 0.25)
}

/// The part of a long message that matches the query best, at most about `max` characters.
pub fn excerpt(text: &str, query: &Query, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut sentences: Vec<&str> = Vec::new();
    let mut start = 0;
    let mut chars = flat.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let ends = matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？');
        let end = i + c.len_utf8();
        if ends
            && chars
                .peek()
                .is_none_or(|(_, n)| *n == ' ' || (*n as u32) >= 0x2E80)
        {
            sentences.push(flat[start..end].trim());
            start = end;
        }
    }
    if start < flat.len() {
        sentences.push(flat[start..].trim());
    }
    let score = |s: &str| -> f64 {
        words(s)
            .iter()
            .filter_map(|w| query.terms.get(w))
            .sum::<f64>()
    };
    let best = (0..sentences.len())
        .max_by(|a, b| {
            score(sentences[*a])
                .total_cmp(&score(sentences[*b]))
                .then(b.cmp(a))
        })
        .unwrap_or(0);
    // Grow around the best sentence, forward first, while it fits.
    let (mut lo, mut hi) = (best, best + 1);
    let mut len = sentences[best].chars().count();
    loop {
        let next = sentences.get(hi).map(|s| s.chars().count() + 1);
        let prev = lo.checked_sub(1).map(|i| sentences[i].chars().count() + 1);
        if let Some(n) = next.filter(|n| len + n <= max) {
            len += n;
            hi += 1;
        } else if let Some(n) = prev.filter(|n| len + n <= max) {
            len += n;
            lo -= 1;
        } else {
            break;
        }
    }
    let mut out: String = sentences[lo..hi].join(" ");
    if out.chars().count() > max {
        out = out.chars().take(max).collect::<String>().trim_end().into();
        out.push('…');
        hi = sentences.len();
    }
    if lo > 0 {
        out.insert_str(0, "… ");
    }
    if hi < sentences.len() {
        out.push_str(" …");
    }
    out
}

/// Does `new` say nothing that `old` doesn't? Numbers and "not" must match exactly, so
/// "birthday is 2 May" and "birthday is 3 May" stay different facts.
pub fn says_the_same(new: &str, old: &str) -> bool {
    let exact = |t: &str| -> HashSet<String> {
        fold(t)
            .split(|c: char| !(c.is_alphanumeric() || c == '\''))
            .filter(|w| {
                w.bytes().any(|b| b.is_ascii_digit())
                    || w.ends_with("n't")
                    || matches!(
                        *w,
                        "not"
                            | "no"
                            | "never"
                            | "without"
                            | "stopped"
                            | "nunca"
                            | "ya"
                            | "sin"
                            | "nao"
                            | "nicht"
                            | "kein"
                            | "keine"
                            | "pas"
                            | "non"
                    )
            })
            .map(str::to_string)
            .collect()
    };
    let (n, o): (HashSet<String>, HashSet<String>) = (
        words(new).into_iter().collect(),
        words(old).into_iter().collect(),
    );
    if n.is_empty() {
        return fold(new).trim() == fold(old).trim();
    }
    n.is_subset(&o) && exact(new) == exact(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(t: &str) -> Memory {
        Memory {
            id: t.into(),
            text: t.into(),
            ..Default::default()
        }
    }

    fn msg(t: &str) -> Message {
        Message {
            id: String::new(),
            chat_id: String::new(),
            role: Role::User,
            variants: vec![t.into()],
            active: 0,
            created_at: String::new(),
        }
    }

    fn first(all: &[Memory], q: &str) -> Option<String> {
        let refs: Vec<&Memory> = all.iter().collect();
        related_memories(&refs, &Query::from_text(q, &["Mia", "Leo"]))
            .first()
            .map(|m| m.text.clone())
    }

    #[test]
    fn recall_uses_meaning_not_filler() {
        let all = vec![
            mem("Leo said today was about work again"),
            mem("Leo talked about the weather today"),
            mem("Leo has a cat named Pixel"),
            mem("Leo is allergic to peanuts"),
        ];
        assert_eq!(
            first(&all, "how's the kitty doing, Leo?").as_deref(),
            Some("Leo has a cat named Pixel")
        );
        assert_eq!(
            first(&all, "Leo, any food allergy I should know about today?").as_deref(),
            Some("Leo is allergic to peanuts")
        );
        // Nothing related means nothing recalled, not the least bad guess.
        assert_eq!(first(&all, "shall we watch a film?"), None);
    }

    #[test]
    fn recall_crosses_accents_and_languages() {
        let all = vec![
            mem("La mamá de Leo se llama Rosa"),
            mem("Leo tiene un perro"),
        ];
        assert_eq!(
            first(&all, "how is your mom?").as_deref(),
            Some("La mamá de Leo se llama Rosa")
        );
        assert_eq!(
            first(&all, "y el perrito?").as_deref(),
            Some("Leo tiene un perro")
        );
    }

    #[test]
    fn newest_message_decides() {
        let all = [
            mem("Leo plays chess on Sundays"),
            mem("Leo's sister lives in Lima"),
        ];
        let refs: Vec<&Memory> = all.iter().collect();
        let history = [
            msg("chess chess chess, I love chess"),
            msg("my sister called"),
        ];
        let q = Query::from_history(&history, 6, &["Leo"]);
        assert_eq!(
            related_memories(&refs, &q)[0].text,
            "Leo's sister lives in Lima"
        );
    }

    #[test]
    fn finds_the_line_next_to_the_match() {
        let past = [
            msg("I had the exam this morning"),
            msg("it went terribly"),
            msg("let's order pizza"),
        ];
        let hits = related_messages(&past, &Query::from_text("remember my exam?", &[]));
        assert_eq!(hits, vec![0, 1]);
    }

    #[test]
    fn excerpt_keeps_the_part_that_matters() {
        let long = format!(
            "{} My sister Ana moved to Lima. {}",
            "The weather was fine. ".repeat(20),
            "We ate well. ".repeat(20)
        );
        let e = excerpt(
            &long,
            &Query::from_text("where does your sister live", &[]),
            120,
        );
        assert!(e.contains("Ana moved to Lima"), "{e}");
        assert!(e.chars().count() <= 126, "{e}");
        assert_eq!(excerpt("short", &Query::default(), 120), "short");
        // One endless sentence is cut, never split inside a character.
        assert!(excerpt(&"ñandú ".repeat(100), &Query::default(), 50).ends_with('…'));
    }

    #[test]
    fn duplicates_but_not_corrections() {
        assert!(says_the_same("Leo has a cat", "Leo has a cat named Pixel"));
        assert!(!says_the_same(
            "Leo's birthday is 2 May",
            "Leo's birthday is 3 May"
        ));
        assert!(!says_the_same("Leo does not like jazz", "Leo likes jazz"));
        assert!(!says_the_same("Leo has a dog", "Leo has a cat"));
    }
}
