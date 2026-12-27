//! Ready-made starting characters. The sheets live in `archetypes.json`, which the
//! browser demo backend reads too. They are written without gendered words and with
//! `{{char}}` for the name, so changing the name or pronouns never leaves a mismatch.

use serde::{Deserialize, Serialize};

use crate::character::Character;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Archetype {
    pub id: String,
    pub title: String,
    /// One line for the gallery.
    pub blurb: String,
    /// The personality sliders that matter most for this archetype, offered first.
    pub knobs: Vec<String>,
    /// A complete, unsaved character.
    pub character: Character,
}

/// All archetypes, on top of `base` (a blank character carrying the user's defaults):
/// the archetype decides who they are; the user's defaults keep deciding the model,
/// consistency settings, language and content limits.
pub fn archetypes(base: &Character) -> Vec<Archetype> {
    let mut all: Vec<Archetype> =
        serde_json::from_str(include_str!("archetypes.json")).expect("archetypes.json is valid");
    for a in &mut all {
        let c = &mut a.character;
        c.model = base.model.clone();
        c.consistency = base.consistency.clone();
        c.speech.language = base.speech.language.clone();
        c.content.explicitness = base.content.explicitness;
        c.content.avoid_topics = base.content.avoid_topics.clone();
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::Explicitness;
    use std::collections::HashSet;

    #[test]
    fn every_archetype_can_be_saved_as_is() {
        let all = archetypes(&Character::default());
        assert!(all.len() >= 10);
        let ids: HashSet<_> = all.iter().map(|a| &a.id).collect();
        assert_eq!(ids.len(), all.len());
        for a in &all {
            let c = &a.character;
            c.validate().unwrap_or_else(|e| panic!("{}: {e}", a.id));
            assert!(c.id.is_empty(), "{} must be unsaved", a.id);
            assert!(c.greetings.len() >= 2 && !c.example_dialogues.is_empty());
            assert!(!c.tagline.is_empty() && !a.blurb.is_empty());
        }
    }

    #[test]
    fn json_has_no_misspelled_fields() {
        // Unknown keys would be dropped silently, so compare with what the sheet knows.
        fn check(id: &str, given: &serde_json::Value, known: &serde_json::Value) {
            let (Some(given), Some(known)) = (given.as_object(), known.as_object()) else {
                return;
            };
            for (k, v) in given {
                let known = known
                    .get(k)
                    .unwrap_or_else(|| panic!("{id}: unknown field {k}"));
                check(id, v, known);
            }
        }
        let raw: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("archetypes.json")).unwrap();
        let known = serde_json::to_value(Character::default()).unwrap();
        for a in &raw {
            let id = a["id"].as_str().unwrap();
            check(id, &a["character"], &known);
            for k in a["knobs"].as_array().unwrap() {
                let k = k.as_str().unwrap();
                assert!(
                    known["personality"][k].is_number(),
                    "{id}: unknown slider {k}"
                );
            }
        }
    }

    #[test]
    fn text_fits_any_name_and_pronouns() {
        let gendered = [
            "he",
            "she",
            "him",
            "her",
            "his",
            "hers",
            "himself",
            "herself",
            "man",
            "woman",
            "girl",
            "boy",
            "girlfriend",
            "boyfriend",
        ];
        for a in archetypes(&Character::default()) {
            let mut c = a.character;
            let name = std::mem::take(&mut c.name).to_lowercase();
            c.pronouns.clear();
            let text = format!("{} {}", a.blurb, c.all_text()).to_lowercase();
            for w in text.split(|ch: char| !ch.is_alphanumeric()) {
                assert!(!gendered.contains(&w), "{}: gendered word {w:?}", a.id);
                assert!(w != name, "{}: hard-coded name", a.id);
            }
        }
    }

    #[test]
    fn user_defaults_are_kept() {
        let mut base = Character::default();
        base.model.engine_id = "ollama".into();
        base.speech.language = "Spanish".into();
        base.content.explicitness = Explicitness::Clean;
        base.content.avoid_topics = vec!["work".into()];
        base.consistency.memory_slots = 3;
        for a in archetypes(&base) {
            let c = a.character;
            assert_eq!(c.model, base.model);
            assert_eq!(c.consistency, base.consistency);
            assert_eq!(c.speech.language, "Spanish");
            assert_eq!(c.content.explicitness, Explicitness::Clean);
            assert_eq!(c.content.avoid_topics, base.content.avoid_topics);
        }
    }
}
