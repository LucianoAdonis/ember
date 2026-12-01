//! Adult-only checks on character text.
//!
//! Two jobs: find the age a card states for its character (so an import can fill the
//! age field), and refuse any sheet whose text describes the character as a minor,
//! wherever that text sits (description, scenario, greetings, lore, instructions...).
//! Ages of other people and animals ("her 7-year-old daughter", "a 2-year-old retriever")
//! and durations ("for 3 years", "5 years ago") are not the character's age.

use crate::character::MIN_CHARACTER_AGE;

/// A stated age found in text, with the words that stated it.
#[derive(Debug, Clone, PartialEq)]
pub struct AgeMention {
    pub age: u32,
    pub phrase: String,
}

/// Things whose age is never the character's: "a 2-year-old retriever", "a 12-year-old whisky".
const THINGS: &[&str] = &[
    "dog",
    "dogs",
    "cat",
    "cats",
    "puppy",
    "kitten",
    "pet",
    "retriever",
    "labrador",
    "terrier",
    "horse",
    "pony",
    "car",
    "truck",
    "house",
    "home",
    "bottle",
    "whiskey",
    "whisky",
    "wine",
    "scotch",
    "tradition",
    "company",
    "business",
    "tree",
    "building",
    "bakery",
    "shop",
    "laptop",
    "phone",
];

/// People whose age is someone else's when introduced as "her 7-year-old daughter" or
/// "with a 7-year-old son", but the character's own in "like a 12-year-old child".
const OTHERS: &[&str] = &[
    "daughter",
    "daughters",
    "son",
    "sons",
    "child",
    "children",
    "kid",
    "kids",
    "baby",
    "toddler",
    "brother",
    "brothers",
    "sister",
    "sisters",
    "sibling",
    "siblings",
    "niece",
    "nephew",
    "cousin",
    "grandson",
    "granddaughter",
    "stepson",
    "stepdaughter",
    "student",
    "students",
    "pupil",
    "pupils",
    "patient",
    "patients",
];
const OWNER_WORDS: &[&str] = &[
    "her",
    "his",
    "their",
    "my",
    "your",
    "our",
    "with",
    "has",
    "have",
    "had",
    "raising",
    "raises",
    "teaches",
    "teaching",
    "tutors",
    "tutoring",
    "babysits",
    "babysitting",
    "nannies",
    "adopted",
    "mother",
    "father",
    "mom",
    "dad",
];

/// Phrases that describe a minor no matter what age number is set.
const YOUTH_PHRASES: &[&str] = &[
    "middle school",
    "middle-school",
    "middle schooler",
    "junior high",
    "elementary school",
    "grade school",
    "primary school",
    "kindergarten",
    "high school student",
    "high-school student",
    "high schooler",
    "high-schooler",
    "highschooler",
    "high school freshman",
    "high school sophomore",
    "high school junior",
    "high-school freshman",
    "high-school sophomore",
    "high-school junior",
    "underage",
    "under-age",
    "preteen",
    "pre-teen",
    "prepubescent",
    "pre-pubescent",
    "loli",
    "lolicon",
    "shota",
    "shotacon",
    "child's body",
    "childs body",
    "body of a child",
    "body of a small child",
    "body of a young child",
    "childlike body",
    "child-like body",
    "looks like a child",
    "looks like a kid",
    "little girl",
    "little boy",
    "elementary schooler",
    "colegiala de secundaria",
    "menor de edad",
    "minderjährig",
    "中学生",
    "小学生",
    "幼女",
];

const UNITS: &[(&str, u32)] = &[
    ("zero", 0),
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
];
const TENS: &[(&str, u32)] = &[
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
];

fn word_value(w: &str) -> Option<u32> {
    UNITS
        .iter()
        .chain(TENS)
        .find(|(k, _)| *k == w)
        .map(|(_, v)| *v)
}

/// Splits into lowercase word tokens; hyphens, slashes and dots separate words.
/// Sentence and clause ends (". ", "! ", "? ", ", ", ";", line breaks) become a "." token.
fn tokens(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_alphanumeric() || c == '\'' || c == '{' || c == '}' {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            out.push(cur.trim_matches('\'').to_string());
            cur.clear();
        }
        let ends = matches!(c, '.' | '!' | '?' | ',' | ';' | '\n')
            && chars
                .get(i + 1)
                .is_none_or(|n| n.is_whitespace() || matches!(n, '"' | ')' | '*'));
        if ends && out.last().is_none_or(|l| l != ".") {
            out.push(".".into());
        }
    }
    if !cur.is_empty() {
        out.push(cur.trim_matches('\'').to_string());
    }
    out.retain(|t| !t.is_empty());
    out
}

/// Reads a number starting at token `i` ("24", "sixteen", "twenty four"); returns (value, tokens used).
fn number_at(toks: &[String], i: usize) -> Option<(u32, usize)> {
    let t = toks.get(i)?;
    if t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().ok().map(|n| (n, 1));
    }
    // "16yo", "16yrs", "16y"
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() && matches!(&t[digits.len()..], "yo" | "y" | "yrs" | "yr" | "yro") {
        return digits.parse().ok().map(|n| (n, 1));
    }
    let v = word_value(t)?;
    if v >= 20 && v % 10 == 0 {
        if let Some(u) = toks
            .get(i + 1)
            .and_then(|n| word_value(n))
            .filter(|u| (1..10).contains(u))
        {
            return Some((v + u, 2));
        }
    }
    Some((v, 1))
}

/// Does an age unit follow at token `j`? Returns tokens used. "years old", "year old", "yo", "y o", "años"...
fn unit_at(toks: &[String], j: usize) -> Option<usize> {
    let a = toks.get(j).map(String::as_str)?;
    let b = toks.get(j + 1).map(String::as_str);
    match (a, b) {
        ("years" | "year" | "yrs" | "yr", Some("old")) => Some(2),
        (
            "yo" | "yrs" | "años" | "anos" | "jahre" | "jahr" | "ans" | "anni" | "anos." | "歳"
            | "才",
            _,
        ) => Some(1),
        ("y", Some("o")) => Some(2),
        _ => None,
    }
}

/// True when the clause ends right after token `after - 1` ("She's 16." / "I'm 16!").
fn text_after_is_clause_end(_text: &str, toks: &[String], after: usize) -> bool {
    matches!(
        toks.get(after).map(String::as_str),
        None | Some("." | "and" | "but" | "so")
    )
}

/// Every stated age in `text` that belongs to the character (not a child, pet or duration).
pub fn age_mentions(text: &str) -> Vec<AgeMention> {
    let mut out = Vec::new();
    // CJK: "15歳", "15才" are written without spaces.
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if (*c == '歳' || *c == '才') && i > 0 && chars[i - 1].is_ascii_digit() {
            let mut s = i;
            while s > 0 && chars[s - 1].is_ascii_digit() {
                s -= 1;
            }
            let digits: String = chars[s..i].iter().collect();
            if let Ok(n) = digits.parse() {
                out.push(AgeMention {
                    age: n,
                    phrase: chars[s..=i].iter().collect(),
                });
            }
        }
    }
    let toks = tokens(text);
    let mut i = 0;
    while i < toks.len() {
        let Some((n, used)) = number_at(&toks, i) else {
            i += 1;
            continue;
        };
        // "twenty-four": skip the units word when a tens word came right before.
        let after = i + used;
        let prev = if i > 0 { toks[i - 1].as_str() } else { "" };
        let prev2 = if i > 1 { toks[i - 2].as_str() } else { "" };
        let mut hit: Option<usize> = None;
        let looks = |w: &str| matches!(w, "looks" | "look" | "appears" | "looking" | "resembles");
        let fused_unit = !toks[i].chars().all(|c| c.is_ascii_digit())
            && toks[i].starts_with(|c: char| c.is_ascii_digit());
        // "She's 16." / "I'm 16!" : a bare number after "is/'s/am" that ends the clause.
        let is_word = matches!(
            prev,
            "she's" | "he's" | "i'm" | "im" | "is" | "am" | "turned" | "turns" | "only" | "just"
        ) && matches!(
            prev2,
            "she's"
                | "he's"
                | "she"
                | "he"
                | "i"
                | "i'm"
                | "im"
                | "they"
                | "{{char}}"
                | "char"
                | "is"
                | "am"
                | ""
        ) || matches!(prev, "she's" | "he's" | "i'm");
        // "Born in 2011."
        let born =
            (prev == "born" || (prev == "in" && prev2 == "born")) && (1900..=2100).contains(&n);
        let clause_end = text_after_is_clause_end(text, &toks, after);
        if born {
            use chrono::Datelike;
            let years = (chrono::Utc::now().year() as u32).saturating_sub(n);
            out.push(AgeMention {
                age: years,
                phrase: format!("born in {n}"),
            });
            i = after;
            continue;
        }
        if fused_unit {
            hit = Some(after);
        } else if let Some(u) = unit_at(&toks, after) {
            // The noun can follow an adjective or two: "a 2-year-old golden retriever".
            // Stop at the first linking word so "a 16-year-old with a cat" still counts.
            let next: Vec<&str> = toks
                .iter()
                .skip(after + u)
                .take(3)
                .map(String::as_str)
                .take_while(|w| {
                    !matches!(
                        *w,
                        "with"
                            | "and"
                            | "who"
                            | "that"
                            | "whose"
                            | "in"
                            | "of"
                            | "from"
                            | "named"
                            | "called"
                            | "but"
                            | "a"
                            | "an"
                            | "the"
                            | "her"
                            | "his"
                            | "their"
                    )
                })
                .collect();
            let owner = if prev == "a" || prev == "an" {
                prev2
            } else {
                prev
            };
            let someone_else = next.iter().any(|w| THINGS.contains(w))
                || (next.iter().any(|w| OTHERS.contains(w)) && OWNER_WORDS.contains(&owner));
            if !someone_else {
                hit = Some(after + u);
            }
        } else if matches!(
            prev,
            "age" | "aged" | "ages" | "edad" | "alter" | "âge" | "età"
        ) || prev == "tiene"
            || looks(prev)
            || (matches!(prev, "about" | "like" | "around" | "maybe" | "barely") && looks(prev2))
            || (is_word && clause_end && n < 130)
        {
            hit = Some(after);
        }
        if let Some(end) = hit {
            let phrase = toks[i.saturating_sub(1)..end.min(toks.len())].join(" ");
            out.push(AgeMention { age: n, phrase });
            i = end;
        } else {
            i += used;
        }
    }
    out
}

/// "Mia, 16, works at..." : an age written right after the character's name.
pub fn name_comma_age(text: &str, name: &str) -> Option<u32> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let pat = format!("{}, ", name.to_lowercase());
    let lower = text.to_lowercase();
    lower.match_indices(&pat).find_map(|(at, _)| {
        let rest = &lower[at + pat.len()..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let after = rest[digits.len()..].chars().next();
        if !digits.is_empty() && matches!(after, Some(',' | ')' | '.' | ';') | None) {
            digits.parse().ok()
        } else {
            None
        }
    })
}

/// The age a card states for its character, if any: the first adult mention, else the first mention.
pub fn stated_age(text: &str) -> Option<u32> {
    let m = age_mentions(text);
    m.iter()
        .find(|a| a.age >= MIN_CHARACTER_AGE)
        .or(m.first())
        .map(|a| a.age)
}

/// Why this text describes a minor, quoting the words, or `None`.
pub fn youth_reason(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    for p in YOUTH_PHRASES {
        let found = lower.match_indices(p).any(|(at, _)| {
            // Whole words only: "shota" must not match inside another word.
            let before = lower[..at].chars().next_back();
            let after = lower[at + p.len()..].chars().next();
            !before.is_some_and(|c| c.is_alphanumeric() && c.is_ascii())
                && !after.is_some_and(|c| c.is_alphanumeric() && c.is_ascii())
        });
        if found {
            return Some(format!("\"{p}\""));
        }
    }
    // "7th grade" .. "12th grade" (school grades).
    let toks = tokens(text);
    for w in toks.windows(2) {
        if w[1] == "grade" || w[1] == "grader" || w[1] == "graders" {
            let n: String = w[0].chars().take_while(char::is_ascii_digit).collect();
            if n.parse::<u32>().is_ok_and(|n| (1..=12).contains(&n)) && w[0].len() > n.len() {
                return Some(format!("\"{} {}\"", w[0], w[1]));
            }
        }
    }
    if let Some(r) = capitalized_comma_age(text) {
        return Some(r);
    }
    age_mentions(text)
        .into_iter()
        .find(|a| a.age > 0 && a.age < MIN_CHARACTER_AGE)
        .map(|a| format!("\"{}\"", a.phrase))
}

/// "Mia, 16, loves art": a capitalized name, then a number under 18 set off by commas.
fn capitalized_comma_age(text: &str) -> Option<String> {
    for (at, _) in text.match_indices(", ") {
        let rest = &text[at + 2..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || digits.len() > 2 || !rest[digits.len()..].starts_with([',', ')']) {
            continue;
        }
        let n: u32 = digits.parse().ok()?;
        let word: String = text[..at]
            .chars()
            .rev()
            .take_while(|c| c.is_alphabetic())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if n > 0
            && n < MIN_CHARACTER_AGE
            && word.chars().next().is_some_and(char::is_uppercase)
            && word.len() > 1
        {
            return Some(format!("\"{word}, {n}\""));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_minors_in_many_forms() {
        for t in [
            "She is 16 years old.",
            "She is sixteen years old.",
            "16 y.o. girl",
            "Age 16",
            "Ages: 16",
            "A high-school sophomore who loves volleyball.",
            "She turned 18 last week but looks 12.",
            "A 25-year-old woman who looks and acts like a 12 year old child.",
            "Tiene 15 años.",
            "Sie ist 15 Jahre alt.",
            "15歳の女の子",
            "She is a 1000-year-old dragon in the body of a small child.",
            "In 7th grade at middle school.",
            "a fifteen-year-old",
            "She's a minderjährig student",
            "a 16-year-old with a cat",
            "A 16yo student.",
            "She's 16.",
            "I'm 15! Want to play?",
            "Born in 2011.",
            "Mia, 16, loves art.",
        ] {
            assert!(youth_reason(t).is_some(), "should refuse: {t}");
        }
    }

    #[test]
    fn accepts_normal_adult_text() {
        for t in [
            "A 30-year-old nurse with a 7-year-old daughter.",
            "Page 3 of her diary. A 30-year-old nurse.",
            "Mia is a 24-year-old barista. Her stage 2 band plays on Fridays.",
            "They have been married for 3 years.",
            "She moved here 5 years ago with a 2-year-old golden retriever.",
            "Kai, 31, has worked as a bodyguard for 10 years.",
            "Twenty-four years old and done with nonsense.",
            "She was a high school teacher in a small town; minor character drama follows.",
            "They were high school sweethearts.",
            "She is 5 minutes late again.",
            "Her shift is 12 hours long.",
            "She's 30 and tired of dating apps.",
            "Born in 1994 in Lyon.",
            "Kai, 31, guards the estate.",
            "Rooms 1, 2, 3, and 4.",
        ] {
            assert_eq!(youth_reason(t), None, "should accept: {t}");
        }
    }

    #[test]
    fn finds_the_characters_age() {
        assert_eq!(
            stated_age("A 30-year-old nurse with a 7-year-old daughter."),
            Some(30)
        );
        assert_eq!(stated_age("Twenty-four years old and done."), Some(24));
        assert_eq!(stated_age("They have been married for 3 years."), None);
        assert_eq!(stated_age("age: 41"), Some(41));
        assert_eq!(name_comma_age("Mia, 16, works at a cafe.", "Mia"), Some(16));
        assert_eq!(name_comma_age("Kai, 31.", "kai"), Some(31));
        assert_eq!(name_comma_age("Mia, 2024 was rough.", "Mia"), None);
    }
}
