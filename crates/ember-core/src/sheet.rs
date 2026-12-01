//! Turning a model's reply into a character sheet, for "Create with AI" and "Ask AI to change".
//!
//! Local models rarely return clean JSON: code fences, `<think>` blocks, trailing commas,
//! cut-off replies, numbers as strings, 0-10 sliders, snake_case keys, or only the fields
//! they changed. The reply is read leniently and merged onto the sheet being edited, so a
//! field the model leaves out keeps its value instead of resetting to a default.

use serde_json::{Map, Value};

use crate::character::{Character, LoreEntry, MIN_CHARACTER_AGE};
use crate::error::{Error, Result};

const SLIDERS: &[&str] = &[
    "warmth",
    "playfulness",
    "confidence",
    "flirtiness",
    "shyness",
    "jealousy",
    "sarcasm",
    "neediness",
    "curiosity",
    "verbosity",
    "humor",
    "intellect",
    "energy",
    "dominance",
    "romanticism",
    "patience",
];

/// Reads a sheet from `text` and merges it onto `base`.
///
/// `require_age`: a newly generated character must state its age; a refine may leave it out.
/// The explicitness setting is never taken from the model: it is the user's choice alone.
pub fn sheet_from_reply(text: &str, base: &Character, require_age: bool) -> Result<Character> {
    let mut patch = lenient_extract(text).ok_or_else(|| {
        Error::Invalid(
            "The model didn't return a character sheet. Try again or use a bigger model.".into(),
        )
    })?;
    if require_age && patch.get("age").is_none_or(Value::is_null) {
        return Err(Error::Invalid("The model didn't give the character an age. Try again, or mention her age in the description.".into()));
    }
    if let Some(p) = patch.get_mut("personality").and_then(Value::as_object_mut) {
        // A model answering on a 0-10 scale: scale every built-in slider up.
        let nums: Vec<f64> = SLIDERS
            .iter()
            .filter_map(|k| p.get(*k).and_then(as_f64))
            .collect();
        if nums.len() >= 3 && nums.iter().all(|n| *n <= 10.0) {
            for k in SLIDERS {
                if let Some(n) = p.get(*k).and_then(as_f64) {
                    p.insert((*k).into(), Value::from(n * 10.0));
                }
            }
        }
    }
    let base_v = serde_json::to_value(base)?;
    let merged = coerce_merge(&base_v, &patch, "");
    let mut c: Character = serde_json::from_value(merged)
        .map_err(|e| Error::Invalid(format!("The model's sheet didn't fit: {e}")))?;
    c.id = base.id.clone();
    c.avatar = base.avatar.clone();
    c.created_at = base.created_at.clone();
    c.learned = base.learned.clone();
    c.model = base.model.clone();
    c.content.explicitness = base.content.explicitness.clone();
    if c.age < MIN_CHARACTER_AGE {
        return Err(Error::Invalid(
            "The model made a character under 18. Ember only creates adults; adjust the description and try again.".into(),
        ));
    }
    c.check_text_is_adult()?;
    Ok(c)
}

fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str()
            .and_then(|s| s.trim().trim_end_matches('%').parse().ok())
    })
}

/// Finds the sheet object in a reply: skips `<think>` blocks, tries each `{`, repairs a cut-off
/// object (closes strings and brackets) and trailing commas, and unwraps `{"character": {...}}`.
pub fn lenient_extract(text: &str) -> Option<Value> {
    let mut t = text.to_string();
    for (open, close) in [("<think>", "</think>"), ("<thinking>", "</thinking>")] {
        while let (Some(a), Some(b)) = (t.find(open), t.find(close)) {
            if b < a {
                break;
            }
            t.replace_range(a..b + close.len(), "");
        }
    }
    let chars: Vec<char> = t.chars().collect();
    let mut best: Option<Value> = None;
    for (i, ch) in chars.iter().enumerate() {
        if *ch != '{' {
            continue;
        }
        let (mut stack, mut in_s, mut esc, mut done) = (Vec::<char>::new(), false, false, false);
        let mut out = String::new();
        for &c in &chars[i..] {
            out.push(c);
            if in_s {
                if esc {
                    esc = false
                } else if c == '\\' {
                    esc = true
                } else if c == '"' {
                    in_s = false
                }
                continue;
            }
            match c {
                '"' => in_s = true,
                '{' => stack.push('}'),
                '[' => stack.push(']'),
                '}' | ']' => {
                    stack.pop();
                    if stack.is_empty() {
                        done = true;
                        break;
                    }
                }
                _ => {}
            }
        }
        if !done {
            // A cut-off reply: close the open string, drop a dangling key, close brackets.
            if in_s {
                out.push('"');
            }
            out = out.trim_end().trim_end_matches(',').to_string();
            if out.ends_with(':') {
                if let Some(p) = out.rfind([',', '{']) {
                    out.truncate(if out.as_bytes()[p] == b'{' { p + 1 } else { p });
                }
            }
            while let Some(c) = stack.pop() {
                out.push(c);
            }
        }
        if let Ok(v @ Value::Object(_)) =
            serde_json::from_str::<Value>(&strip_trailing_commas(&out))
        {
            let sheet_like = ["name", "character", "personality", "age", "appearance"]
                .iter()
                .any(|k| v.get(*k).is_some());
            if sheet_like && done {
                return Some(unwrap_character(v));
            }
            if sheet_like && best.is_none() {
                best = Some(unwrap_character(v));
            }
        }
    }
    best
}

fn unwrap_character(v: Value) -> Value {
    match v.get("character") {
        Some(c @ Value::Object(_)) if v.get("name").is_none() => c.clone(),
        _ => v,
    }
}

fn strip_trailing_commas(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let (mut out, mut in_s, mut esc) = (String::new(), false, false);
    for (i, &c) in cs.iter().enumerate() {
        if in_s {
            out.push(c);
            if esc {
                esc = false
            } else if c == '\\' {
                esc = true
            } else if c == '"' {
                in_s = false
            }
            continue;
        }
        if c == '"' {
            in_s = true;
        }
        if c == ','
            && matches!(
                cs[i + 1..].iter().find(|x| !x.is_whitespace()),
                Some('}' | ']')
            )
        {
            continue;
        }
        out.push(c);
    }
    out
}

fn snake_to_camel(k: &str) -> String {
    let mut o = String::new();
    let mut up = false;
    for c in k.chars() {
        if c == '_' {
            up = true
        } else if up {
            o.extend(c.to_uppercase());
            up = false
        } else {
            o.push(c)
        }
    }
    o
}

/// Coerces a model value toward the shape of the base value, then deep-merges.
/// Unknown keys are dropped; missing keys keep the base value.
fn coerce_merge(base: &Value, patch: &Value, key: &str) -> Value {
    match (base, patch) {
        (_, Value::Null) => base.clone(),
        (Value::Object(b), Value::Object(p)) => {
            let mut out: Map<String, Value> = b.clone();
            for (k, pv) in p {
                let k = snake_to_camel(k);
                if let Some(bv) = b.get(&k) {
                    out.insert(k.clone(), coerce_merge(bv, pv, &k));
                }
            }
            Value::Object(out)
        }
        (Value::Number(_), Value::String(_)) | (Value::Number(_), Value::Number(_)) => {
            as_f64(patch)
                .map(|n| num(n, key))
                .unwrap_or_else(|| base.clone())
        }
        (Value::String(_), Value::Array(a)) => Value::String(
            a.iter()
                .map(|x| match x {
                    Value::String(s) => s.clone(),
                    Value::Object(o) => o
                        .iter()
                        .map(|(k, v)| format!("{{{{{}}}}}: {}", k, v.as_str().unwrap_or("")))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    o => o.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (Value::String(s0), Value::String(s)) if is_enum(key) => {
            Value::String(enum_fix(key, s).unwrap_or(s0.clone()))
        }
        (Value::Array(_), Value::String(s)) => {
            Value::Array(if matches!(key, "greetings" | "secrets") {
                vec![Value::String(s.clone())]
            } else {
                s.split([',', ';'])
                    .map(|x| x.trim())
                    .filter(|x| !x.is_empty())
                    .map(|x| Value::String(x.into()))
                    .collect()
            })
        }
        (Value::Array(_), Value::Array(items)) if key == "lore" => {
            let blank = serde_json::to_value(LoreEntry::default()).unwrap_or(Value::Null);
            Value::Array(items.iter().map(|e| coerce_merge(&blank, e, "")).collect())
        }
        (Value::Bool(_), Value::String(s)) => Value::Bool(matches!(
            s.trim().to_lowercase().as_str(),
            "true" | "yes" | "1"
        )),
        _ => patch.clone(),
    }
}

fn num(n: f64, key: &str) -> Value {
    if key == "age" {
        return Value::from(n.round().max(0.0) as u64);
    }
    if key == "imageSeed" {
        return Value::from(n as i64);
    }
    Value::from(n.round().clamp(0.0, 100.0) as u64)
}

fn is_enum(k: &str) -> bool {
    matches!(k, "style" | "stage" | "explicitness")
}

fn enum_fix(k: &str, s: &str) -> Option<String> {
    let s = s.trim().to_lowercase();
    let ok: &[&str] = match k {
        "style" => &["texting", "roleplay", "prose"],
        "stage" => &[
            "strangers",
            "acquaintances",
            "friends",
            "dating",
            "partners",
            "married",
        ],
        _ => &["clean", "suggestive", "explicit"],
    };
    if ok.contains(&s.as_str()) {
        return Some(s);
    }
    let syn = match (k, s.as_str()) {
        ("stage", "lovers" | "couple" | "girlfriend" | "boyfriend" | "partner") => "partners",
        ("stage", "wife" | "husband" | "spouse" | "spouses") => "married",
        ("stage", "friend" | "best friends") => "friends",
        ("style", "casual" | "chat" | "text" | "texts") => "texting",
        ("style", "rp" | "narrative" | "role-play") => "roleplay",
        ("style", "novel" | "literary") => "prose",
        _ => return None,
    };
    Some(syn.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::{Explicitness, RelationshipStage};

    const GOOD: &str = r#"{"name":"Isla","age":29,"occupation":"pastry chef","personality":{"warmth":40,"sarcasm":80,"traits":["dry wit"]},"speech":{"style":"texting"},"greetings":["oh. it's you."]}"#;

    fn base() -> Character {
        let mut c = Character {
            name: "Isla".into(),
            age: 34,
            occupation: "nurse".into(),
            ..Default::default()
        };
        c.relationship.stage = RelationshipStage::Married;
        c.content.romance = 80;
        c.content.explicitness = Explicitness::Clean;
        c.custom_instructions = "Never use pet names.".into();
        c.greetings = vec!["Morning, love.".into()];
        c
    }

    #[test]
    fn refine_keeps_what_the_model_left_out() {
        let b = base();
        let c = sheet_from_reply(
            r#"{"personality":{"playfulness":85,"traits":["teasing"]}}"#,
            &b,
            false,
        )
        .unwrap();
        assert_eq!(c.personality.playfulness, 85);
        assert_eq!(c.age, 34);
        assert_eq!(c.occupation, "nurse");
        assert_eq!(c.relationship.stage, RelationshipStage::Married);
        assert_eq!(c.content.romance, 80);
        assert_eq!(c.custom_instructions, "Never use pet names.");
        assert_eq!(c.greetings, vec!["Morning, love.".to_string()]);
    }

    #[test]
    fn messy_replies_parse() {
        let cases = [
            format!("Here you go!\n```json\n{GOOD}\n```\nTip: greet {{{{user}}}} warmly."),
            GOOD.replace("\"dry wit\"]", "\"dry wit\",]"),
            GOOD[..GOOD.len() - 30].to_string(),
            GOOD.replace("29", "\"29\""),
            GOOD.replace("29", "29.0"),
            GOOD.replace("\"texting\"", "\"Texting\""),
            GOOD.replace("[\"oh. it's you.\"]", "\"oh. it's you.\""),
            format!("<think>fields: {{name}}, {{age}}</think>{GOOD}"),
            format!("{{\"plan\":\"x\"}}\n{GOOD}"),
            format!("{{\"character\":{GOOD}}}"),
        ];
        for t in cases {
            let c = sheet_from_reply(&t, &Character::default(), true)
                .unwrap_or_else(|e| panic!("{e}: {t}"));
            assert_eq!(c.name, "Isla", "{t}");
            assert_eq!(c.age, 29, "{t}");
        }
    }

    #[test]
    fn scales_and_clamps() {
        let t = r#"{"name":"A","age":30,"personality":{"warmth":4,"sarcasm":8,"humor":7}}"#;
        let c = sheet_from_reply(t, &Character::default(), true).unwrap();
        assert_eq!(
            (
                c.personality.warmth,
                c.personality.sarcasm,
                c.personality.humor
            ),
            (40, 80, 70)
        );
        let t = r#"{"name":"A","age":30,"speech":{"emoji_use":300}}"#;
        assert_eq!(
            sheet_from_reply(t, &Character::default(), true)
                .unwrap()
                .speech
                .emoji_use,
            100
        );
    }

    #[test]
    fn generate_needs_an_adult_age_and_keeps_explicitness() {
        assert!(sheet_from_reply(r#"{"name":"A"}"#, &Character::default(), true).is_err());
        assert!(sheet_from_reply(r#"{"name":"A","age":17}"#, &Character::default(), true).is_err());
        let t = r#"{"name":"A","age":30,"backstory":{"history":"a high school student"}}"#;
        assert!(sheet_from_reply(t, &Character::default(), true).is_err());
        let t = r#"{"name":"A","age":30,"content":{"explicitness":"explicit"}}"#;
        let c = sheet_from_reply(t, &base(), false).unwrap();
        assert_eq!(c.content.explicitness, Explicitness::Clean);
    }
}
