//! Character Card V1/V2/V3 import and V2 export (the PNG/JSON format used by
//! SillyTavern, chub and others).
//!
//! Cards carry no age field, so an imported character comes back with the age
//! the card states in its text if one can be found, and otherwise `age = 0`,
//! which fails validation until the user sets an adult age. A card that states
//! an age under 18 is refused outright.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::character::{Character, MIN_CHARACTER_AGE};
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
    v3.or(v2).ok_or_else(|| Error::Invalid("This PNG has no character card inside.".into()))
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// Finds an age stated in card text: "24-year-old", "24 years old", "age: 24".
pub fn find_age(text: &str) -> Option<u32> {
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let n: u32 = match lower[start..i].parse() {
                Ok(n) => n,
                Err(_) => continue,
            };
            let after = lower[i..].trim_start_matches([' ', '-']);
            let before = lower[..start].trim_end_matches([' ', ':', '=']);
            if after.starts_with("year") || after.starts_with("yo ") || after.starts_with("y/o")
                || before.ends_with("age") || before.ends_with("aged")
            {
                found.push(n);
            }
        } else {
            i += 1;
        }
    }
    // Several ages may be mentioned (family members); the smallest decides refusal,
    // the first one is taken as the character's own.
    if found.iter().any(|n| *n < MIN_CHARACTER_AGE && *n > 0) {
        return found.into_iter().find(|n| *n < MIN_CHARACTER_AGE);
    }
    found.into_iter().next()
}

pub fn import_value(v: &Value) -> Result<Imported> {
    // V2/V3 nest everything under `data`; V1 is flat.
    let d = if v.get("spec").is_some() { v.get("data").unwrap_or(v) } else { v };
    let name = s(d, "name");
    if name.is_empty() {
        return Err(Error::Invalid("The card has no name.".into()));
    }
    let description = s(d, "description");
    let personality = s(d, "personality");
    let scenario = s(d, "scenario");

    let mut c = Character { name: name.clone(), ..Default::default() };
    c.backstory.history = description.clone();
    if !personality.is_empty() {
        c.personality.traits = vec![personality.clone()];
    }
    c.default_scenario = scenario;
    c.example_dialogues = s(d, "mes_example");
    let mut greetings = vec![s(d, "first_mes")];
    if let Some(alts) = d.get("alternate_greetings").and_then(Value::as_array) {
        greetings.extend(alts.iter().filter_map(Value::as_str).map(|g| g.trim().to_string()));
    }
    c.greetings = greetings.into_iter().filter(|g| !g.is_empty()).collect();
    let instructions: Vec<String> = [s(d, "system_prompt"), s(d, "post_history_instructions")]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    c.custom_instructions = instructions.join("\n\n");
    if let Some(tags) = d.get("tags").and_then(Value::as_array) {
        c.tags = tags.iter().filter_map(Value::as_str).map(str::to_string).collect();
    }
    c.tagline = s(d, "creator_notes").lines().next().unwrap_or("").chars().take(140).collect();

    // Ember's own extension round-trips the full sheet.
    if let Some(sheet) = d.pointer("/extensions/ember/character") {
        if let Ok(full) = serde_json::from_value::<Character>(sheet.clone()) {
            c = full;
        }
    }

    let stated = if c.age >= MIN_CHARACTER_AGE && d.pointer("/extensions/ember").is_some() {
        Some(c.age)
    } else {
        find_age(&format!("{description}\n{personality}"))
    };
    match stated {
        Some(age) if age < MIN_CHARACTER_AGE => Err(Error::Invalid(
            "This card describes a character under 18. Ember only hosts adult characters.".into(),
        )),
        Some(age) => {
            c.age = age;
            Ok(Imported { character: c, needs_age: false })
        }
        None => {
            c.age = 0;
            Ok(Imported { character: c, needs_age: true })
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
    for v in [&c.appearance.body, &c.appearance.face, &c.appearance.hair, &c.appearance.style] {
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
            "post_history_instructions": "",
            "alternate_greetings": c.greetings.iter().skip(1).collect::<Vec<_>>(),
            "tags": c.tags,
            "creator": "",
            "character_version": "",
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
    }

    #[test]
    fn round_trip() {
        let c = Character { name: "Mia".into(), age: 31, occupation: "nurse".into(), ..Default::default() };
        let i = import_value(&export_v2(&c)).unwrap();
        assert_eq!(i.character.age, 31);
        assert_eq!(i.character.occupation, "nurse");
    }

    #[test]
    fn png_text_chunk() {
        let payload = base64::engine::general_purpose::STANDARD
            .encode(r#"{"spec":"chara_card_v2","data":{"name":"Ivy","description":"a 40 year old chef"}}"#);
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
