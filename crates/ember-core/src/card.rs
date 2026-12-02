//! Character Card V1/V2/V3 import and V2 export (the PNG/JSON format used by
//! SillyTavern, chub and others).
//!
//! Cards carry no age field, so an imported character comes back with the age
//! the card states in its text if one can be found, and otherwise `age = 0`,
//! which fails validation until the user sets an adult age. A card that states
//! an age under 18 is refused outright.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::character::{Character, LoreEntry, TextingStyle, MIN_CHARACTER_AGE};
use crate::error::{Error, Result};

const PNG_SIG: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

#[derive(Debug, Clone)]
pub struct Imported {
    pub character: Character,
    /// True when no age was found and the user must set one before saving.
    pub needs_age: bool,
}

/// Imports a card from raw file bytes (PNG with embedded data, or JSON).
pub fn import_bytes(bytes: &[u8]) -> Result<Imported> {
    let json = if bytes.starts_with(PNG_SIG) {
        png_card_json(bytes)?
    } else {
        String::from_utf8(bytes.to_vec()).map_err(|_| Error::Invalid("Not a card file.".into()))?
    };
    let v: Value = serde_json::from_str(&json)?;
    import_value(&v)
}

fn png_card_json(bytes: &[u8]) -> Result<String> {
    let mut pos = PNG_SIG.len();
    let mut v2: Option<String> = None;
    let mut v3: Option<String> = None;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start + len;
        if data_end + 4 > bytes.len() {
            break;
        }
        if kind == b"tEXt" {
            let data = &bytes[data_start..data_end];
            if let Some(nul) = data.iter().position(|b| *b == 0) {
                let key = &data[..nul];
                let text = &data[nul + 1..];
                let decoded = base64::engine::general_purpose::STANDARD
                    .decode(text)
                    .ok()
                    .and_then(|d| String::from_utf8(d).ok());
                match key {
                    b"ccv3" => v3 = decoded,
                    b"chara" => v2 = decoded,
                    _ => {}
                }
            }
        }
        if kind == b"IEND" {
            break;
        }
        pos = data_end + 4;
    }
    v3.or(v2)
        .ok_or_else(|| Error::Invalid("This PNG has no character card inside.".into()))
}

fn s(v: &Value, key: &str) -> String {
    clean_macros(v.get(key).and_then(Value::as_str).unwrap_or(""))
        .trim()
        .to_string()
}

/// Normalizes SillyTavern macros: `{{Char}}` → `{{char}}`, `{{random:a,b}}` → `a`,
/// drops `{{original}}`, `{{// comments}}` and `<START>` separators.
pub fn clean_macros(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find("}}") else {
            out.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let inner = &rest[i + 2..i + j];
        let lower = inner.trim().to_lowercase();
        match lower.as_str() {
            "char" | "bot" => out.push_str("{{char}}"),
            "user" | "persona" => out.push_str("{{user}}"),
            "original" | "trim" | "newline" => {}
            _ if lower.starts_with("random:")
                || lower.starts_with("random::")
                || lower.starts_with("pick:") =>
            {
                let opts = inner
                    .splitn(2, ':')
                    .nth(1)
                    .unwrap_or("")
                    .trim_start_matches(':');
                let sep = if opts.contains("::") { "::" } else { "," };
                out.push_str(opts.split(sep).next().unwrap_or("").trim());
            }
            _ if lower.starts_with("//") => {}
            _ => out.push_str(&rest[i..i + j + 2]),
        }
        rest = &rest[i + j + 2..];
    }
    out.push_str(rest);
    out.lines()
        .filter(|l| !l.trim().eq_ignore_ascii_case("<start>"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// "he/him" or "she/her" from how the card refers to its character, else "they/them".
fn guess_pronouns(text: &str) -> &'static str {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .map(str::to_string)
        .collect();
    let count = |set: &[&str]| words.iter().filter(|w| set.contains(&w.as_str())).count();
    let he = count(&["he", "him", "his", "himself"]);
    let she = count(&["she", "her", "hers", "herself"]);
    if he > she * 2 && he >= 2 {
        "he/him"
    } else if she > he * 2 && she >= 2 {
        "she/her"
    } else if he == 0 && she == 0 {
        "they/them"
    } else if he > she {
        "he/him"
    } else {
        "she/her"
    }
}

/// Lorebook entries from a V2/V3 `character_book`.
fn lorebook(d: &Value) -> Vec<LoreEntry> {
    let Some(entries) = d
        .pointer("/character_book/entries")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| e.get("enabled").and_then(Value::as_bool) != Some(false))
        .filter_map(|e| {
            let text = clean_macros(e.get("content").and_then(Value::as_str).unwrap_or(""))
                .trim()
                .to_string();
            if text.is_empty() {
                return None;
            }
            let keys: Vec<String> = e
                .get("keys")
                .and_then(Value::as_array)
                .map(|k| {
                    k.iter()
                        .filter_map(Value::as_str)
                        .map(|k| k.trim().to_string())
                        .filter(|k| !k.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let title = ["name", "comment"]
                .iter()
                .find_map(|k| {
                    e.get(*k)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                })
                .map(str::to_string)
                .or_else(|| keys.first().cloned())
                .unwrap_or_else(|| "Entry".into());
            let always =
                e.get("constant").and_then(Value::as_bool).unwrap_or(false) || keys.is_empty();
            Some(LoreEntry {
                title,
                keys,
                text,
                always,
            })
        })
        .collect()
}

/// Finds the age card text states for its character: "24-year-old", "age: 24", "Mia, 24,".
/// Kept for callers; see [`crate::adult`] for the rules.
pub fn find_age(text: &str) -> Option<u32> {
    crate::adult::stated_age(text)
}

/// Every string in a card's data, so youth checks see fields Ember doesn't map.
fn card_text(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| card_text(x, out)),
        Value::Object(o) => o
            .iter()
            .filter(|(k, _)| k.as_str() != "avatar")
            .for_each(|(_, x)| card_text(x, out)),
        _ => {}
    }
}

pub fn import_value(v: &Value) -> Result<Imported> {
    // V2/V3 nest everything under `data`; V1 is flat.
    let d = if v.get("spec").is_some() {
        v.get("data").unwrap_or(v)
    } else {
        v
    };
    let name = s(d, "name");
    if name.is_empty() {
        return Err(Error::Invalid("The card has no name.".into()));
    }
    let description = s(d, "description");
    let personality = s(d, "personality");
    let scenario = s(d, "scenario");

    let mut c = Character {
        name: name.clone(),
        ..Default::default()
    };
    c.backstory.history = description.clone();
    if !personality.is_empty() {
        c.personality.traits = vec![personality.clone()];
    }
    c.default_scenario = scenario;
    c.example_dialogues = s(d, "mes_example");
    let mut greetings = vec![s(d, "first_mes")];
    if let Some(alts) = d.get("alternate_greetings").and_then(Value::as_array) {
        greetings.extend(
            alts.iter()
                .filter_map(Value::as_str)
                .map(|g| g.trim().to_string()),
        );
    }
    c.greetings = greetings.into_iter().filter(|g| !g.is_empty()).collect();
    let depth = d
        .pointer("/extensions/depth_prompt/prompt")
        .and_then(Value::as_str)
        .map(clean_macros)
        .unwrap_or_default();
    let instructions: Vec<String> = [s(d, "system_prompt"), depth.trim().to_string()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    c.custom_instructions = instructions.join("\n\n");
    // Post-history instructions belong right before the reply, which is the reminder's place.
    c.consistency.reminder = s(d, "post_history_instructions");
    c.lore = lorebook(d);
    // The card's own text describes the personality; Ember's default sliders would add
    // traits it never asked for ("warm, a little shy" on a stoic card). Neutral = silent.
    let p = &mut c.personality;
    for v in [
        &mut p.warmth,
        &mut p.playfulness,
        &mut p.confidence,
        &mut p.flirtiness,
        &mut p.shyness,
        &mut p.jealousy,
        &mut p.sarcasm,
        &mut p.neediness,
        &mut p.curiosity,
        &mut p.verbosity,
        &mut p.humor,
        &mut p.intellect,
        &mut p.energy,
        &mut p.dominance,
        &mut p.romanticism,
        &mut p.patience,
    ] {
        *v = 50;
    }
    // Cards are written for roleplay: actions in *asterisks* and longer replies.
    c.speech.style = TextingStyle::Roleplay;
    c.speech.emoji_use = 0;
    c.species = String::new();
    c.pronouns = guess_pronouns(&format!(
        "{description}\n{personality}\n{}",
        c.greetings.first().cloned().unwrap_or_default()
    ))
    .into();
    c.creator = s(d, "creator");
    if let Some(tags) = d.get("tags").and_then(Value::as_array) {
        c.tags = tags
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    c.tagline = s(d, "creator_notes")
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(140)
        .collect();

    // Ember's own extension round-trips the full sheet.
    if let Some(sheet) = d.pointer("/extensions/ember/character") {
        if let Ok(full) = serde_json::from_value::<Character>(sheet.clone()) {
            c = full;
        }
    }
    // An import is always a new character (re-importing an export must not overwrite the
    // original), and explicit content is only ever switched on by the user.
    c.id = String::new();
    c.content.explicitness = Default::default();

    // Refuse a card that describes a minor anywhere: description, scenario, greetings,
    // examples, instructions, lorebook, creator notes, or Ember's own sheet.
    let mut raw = String::new();
    card_text(d, &mut raw);
    let refuse = |why: String| {
        Error::Invalid(format!(
            "This card describes a character under 18 ({why}). Ember only hosts adult characters."
        ))
    };
    if let Some(why) = crate::adult::youth_reason(&raw) {
        return Err(refuse(why));
    }
    let named = crate::adult::name_comma_age(&raw, &name);
    if let Some(a) = named.filter(|a| *a > 0 && *a < MIN_CHARACTER_AGE) {
        return Err(refuse(format!("\"{name}, {a}\"")));
    }

    let has_sheet_age = d
        .pointer("/extensions/ember/character/age")
        .and_then(Value::as_u64)
        .is_some();
    let stated = if has_sheet_age && c.age >= MIN_CHARACTER_AGE {
        Some(c.age)
    } else {
        named
            .or_else(|| find_age(&format!("{description}\n{personality}")))
            .or_else(|| find_age(&raw))
    };
    match stated {
        Some(age) if age < MIN_CHARACTER_AGE => Err(refuse(format!("age {age}"))),
        Some(age) => {
            c.age = age;
            Ok(Imported {
                character: c,
                needs_age: false,
            })
        }
        None => {
            c.age = 0;
            Ok(Imported {
                character: c,
                needs_age: true,
            })
        }
    }
}

/// Exports a character as a Character Card V2 JSON value, with Ember's full
/// sheet under `extensions.ember` so nothing is lost on re-import.
pub fn export_v2(c: &Character) -> Value {
    let mut desc = format!("{} is a {}-year-old adult", c.name, c.age);
    if !c.occupation.is_empty() {
        desc.push_str(&format!(", {}", c.occupation));
    }
    desc.push_str(".\n");
    for v in [
        &c.appearance.body,
        &c.appearance.face,
        &c.appearance.hair,
        &c.appearance.style,
    ] {
        if !v.is_empty() {
            desc.push_str(v);
            desc.push('\n');
        }
    }
    if !c.backstory.history.is_empty() {
        desc.push_str(&c.backstory.history);
    }
    let mut c_clean = c.clone();
    c_clean.avatar = None;
    // Learned examples quote private chats; they stay home.
    c_clean.learned = Default::default();
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": c.name,
            "description": desc.trim(),
            "personality": c.personality.traits.join(", "),
            "scenario": c.default_scenario,
            "first_mes": c.greetings.first().cloned().unwrap_or_default(),
            "mes_example": c.example_dialogues,
            "creator_notes": c.tagline,
            "system_prompt": c.custom_instructions,
            "post_history_instructions": c.consistency.reminder,
            "alternate_greetings": c.greetings.iter().skip(1).collect::<Vec<_>>(),
            "tags": c.tags,
            "creator": c.creator,
            "character_version": "",
            "character_book": {
                "entries": c.lore.iter().enumerate().map(|(i, l)| json!({
                    "id": i,
                    "keys": l.keys,
                    "content": l.text,
                    "name": l.title,
                    "comment": l.title,
                    "constant": l.always,
                    "enabled": true,
                    "insertion_order": i,
                })).collect::<Vec<_>>()
            },
            "extensions": { "ember": { "character": c_clean } }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_json_with_age() {
        let v = json!({"spec":"chara_card_v2","data":{"name":"Rin","description":"Rin is a 29-year-old barista.","first_mes":"Hi!","alternate_greetings":["Hey"]}});
        let i = import_value(&v).unwrap();
        assert_eq!(i.character.age, 29);
        assert!(!i.needs_age);
        assert_eq!(i.character.greetings.len(), 2);
    }

    #[test]
    fn missing_age_needs_one() {
        let i = import_value(&json!({"name":"Kai","description":"A pilot."})).unwrap();
        assert!(i.needs_age);
        assert!(i.character.validate().is_err());
    }

    #[test]
    fn minor_is_refused() {
        let v = json!({"name":"X","description":"She is 16 years old."});
        assert!(import_value(&v).is_err());
        let v = json!({"name":"X","personality":"age: 15"});
        assert!(import_value(&v).is_err());
        let v = json!({"name":"X","description":"A 22-year-old student.","scenario":"{{char}} is 15 years old."});
        assert!(import_value(&v).is_err());
        let v = json!({"name":"Mia","description":"Mia, 16, works at a cafe."});
        assert!(import_value(&v).is_err());
        let v = json!({"spec":"chara_card_v2","data":{"name":"X","description":"x","extensions":{"ember":{"character":{"name":"X","age":30,"backstory":{"history":"She is 15 years old."}}}}}});
        assert!(import_value(&v).is_err());
    }

    #[test]
    fn card_details_survive_import() {
        let v = json!({"spec":"chara_card_v2","data":{
        "name":"Kai","description":"Kai is a 34-year-old bodyguard. He is stoic and he guards {{User}}.",
        "personality":"stoic, cold to strangers",
        "first_mes":"*He nods.* {{random:Morning,Evening}}, {{user}}.\n<START>",
        "post_history_instructions":"Write 2-4 paragraphs.",
        "extensions":{"depth_prompt":{"prompt":"Kai never smiles.","depth":4}},
        "character_book":{"entries":[
            {"keys":["estate","manor"],"content":"The estate sits on a cliff.","enabled":true,"comment":"Estate"},
            {"keys":[],"content":"Kai served in the army.","constant":true},
            {"keys":["off"],"content":"disabled","enabled":false}
        ]}}});
        let c = import_value(&v).unwrap().character;
        assert_eq!(c.lore.len(), 2);
        assert_eq!(c.lore[0].title, "Estate");
        assert!(c.lore[1].always);
        assert_eq!(c.greetings[0], "*He nods.* Morning, {{user}}.");
        assert!(c.backstory.history.contains("{{user}}"));
        assert_eq!(c.pronouns, "he/him");
        assert_eq!(c.consistency.reminder, "Write 2-4 paragraphs.");
        assert!(c.custom_instructions.contains("never smiles"));
        assert_eq!(c.personality.warmth, 50);
        let back = import_value(&export_v2(&c)).unwrap().character;
        assert_eq!(back.lore.len(), 2);
    }

    #[test]
    fn adult_cards_with_durations_import() {
        let v = json!({"name":"Kai","description":"Kai is a 34-year-old bodyguard. He has protected the family for 10 years and keeps a 2-year-old golden retriever."});
        let i = import_value(&v).unwrap();
        assert_eq!(i.character.age, 34);
        let v = json!({"name":"Rin","description":"Rin moved to the city 5 years ago."});
        assert!(import_value(&v).unwrap().needs_age);
    }

    #[test]
    fn round_trip() {
        let c = Character {
            name: "Mia".into(),
            age: 31,
            occupation: "nurse".into(),
            ..Default::default()
        };
        let i = import_value(&export_v2(&c)).unwrap();
        assert_eq!(i.character.age, 31);
        assert_eq!(i.character.occupation, "nurse");
    }

    #[test]
    fn png_text_chunk() {
        let payload = base64::engine::general_purpose::STANDARD.encode(
            r#"{"spec":"chara_card_v2","data":{"name":"Ivy","description":"a 40 year old chef"}}"#,
        );
        let mut png = PNG_SIG.to_vec();
        let mut data = b"chara\0".to_vec();
        data.extend(payload.as_bytes());
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(b"tEXt");
        png.extend(&data);
        png.extend([0, 0, 0, 0]);
        png.extend([0, 0, 0, 0]);
        png.extend(b"IEND");
        png.extend([0, 0, 0, 0]);
        let i = import_bytes(&png).unwrap();
        assert_eq!(i.character.name, "Ivy");
        assert_eq!(i.character.age, 40);
    }
}
