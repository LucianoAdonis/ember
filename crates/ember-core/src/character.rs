//! The character sheet: everything a user can tune about a companion.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Ember only ever hosts adult characters. Enforced on save and on import.
pub const MIN_CHARACTER_AGE: u32 = 18;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Character {
    pub id: String,
    pub name: String,
    /// Age in years. Must be at least [`MIN_CHARACTER_AGE`].
    pub age: u32,
    pub pronouns: String,
    pub occupation: String,
    pub location: String,
    /// Human, elf, android… anything the story needs.
    pub species: String,
    /// The world they live in: modern day, a fantasy kingdom, a space station.
    pub world: String,
    /// Data URL or file path of the avatar image.
    pub avatar: Option<String>,
    pub tagline: String,

    pub appearance: Appearance,
    pub personality: Personality,
    pub speech: Speech,
    pub backstory: Backstory,
    pub relationship: Relationship,
    pub content: ContentDial,
    pub model: ModelSettings,
    pub consistency: Consistency,
    pub learned: Learned,
    /// World and backstory entries pulled into the prompt when their keywords come up.
    pub lore: Vec<LoreEntry>,

    /// Opening messages; the chat starts with one of them.
    pub greetings: Vec<String>,
    /// Example exchanges that teach the model the character's voice.
    pub example_dialogues: String,
    /// Scenario used when a chat does not pick one.
    pub default_scenario: String,
    /// Extra instructions appended to the system prompt.
    pub custom_instructions: String,
    pub tags: Vec<String>,
    /// Who made the card this character was imported from, kept for re-export.
    pub creator: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Character {
    /// Only what "Use as defaults" carries over: sliders, voice, content, consistency and model
    /// settings. Never who the character is (name, job, looks, story, likes) or what they
    /// learned from chats.
    pub fn into_defaults(self) -> Self {
        Self {
            personality: Personality {
                traits: Vec::new(),
                likes: Vec::new(),
                dislikes: Vec::new(),
                ..self.personality
            },
            speech: self.speech,
            content: self.content,
            consistency: self.consistency,
            model: self.model,
            ..Default::default()
        }
    }
}

impl Default for Character {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            age: 25,
            pronouns: "she/her".into(),
            occupation: String::new(),
            location: String::new(),
            species: "human".into(),
            world: String::new(),
            avatar: None,
            tagline: String::new(),
            appearance: Appearance::default(),
            personality: Personality::default(),
            speech: Speech::default(),
            backstory: Backstory::default(),
            relationship: Relationship::default(),
            content: ContentDial::default(),
            model: ModelSettings::default(),
            consistency: Consistency::default(),
            learned: Learned::default(),
            lore: Vec::new(),
            greetings: Vec::new(),
            example_dialogues: String::new(),
            default_scenario: String::new(),
            custom_instructions: String::new(),
            tags: Vec::new(),
            creator: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    pub body: String,
    pub face: String,
    pub hair: String,
    pub eyes: String,
    pub style: String,
    pub current_outfit: String,
    /// Prompt fragment used for every picture of this character.
    pub image_prompt: String,
    pub image_negative_prompt: String,
    pub image_seed: Option<i64>,
}

/// Each trait is a slider from 0 to 100; 50 is neutral.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Personality {
    pub warmth: u8,
    pub playfulness: u8,
    pub confidence: u8,
    pub flirtiness: u8,
    pub shyness: u8,
    pub jealousy: u8,
    pub sarcasm: u8,
    pub neediness: u8,
    pub curiosity: u8,
    pub verbosity: u8,
    pub humor: u8,
    pub intellect: u8,
    pub energy: u8,
    /// 0 = submissive, 100 = dominant.
    pub dominance: u8,
    pub romanticism: u8,
    pub patience: u8,
    /// User-defined sliders for anything the built-in ones don't cover.
    pub custom: Vec<CustomSlider>,
    /// Free-text traits ("loves bad puns", "secretly competitive").
    pub traits: Vec<String>,
    pub likes: Vec<String>,
    pub dislikes: Vec<String>,
}

impl Default for Personality {
    fn default() -> Self {
        Self {
            warmth: 70,
            playfulness: 60,
            confidence: 55,
            flirtiness: 50,
            shyness: 30,
            jealousy: 20,
            sarcasm: 30,
            neediness: 30,
            curiosity: 65,
            verbosity: 45,
            humor: 60,
            intellect: 60,
            energy: 55,
            dominance: 50,
            romanticism: 60,
            patience: 60,
            custom: Vec::new(),
            traits: Vec::new(),
            likes: Vec::new(),
            dislikes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomSlider {
    pub name: String,
    pub low: String,
    pub high: String,
    pub value: u8,
}

/// Settings that keep a character consistent over long relationships.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Consistency {
    /// Short note repeated right before every reply ("stays playful, never formal").
    pub reminder: String,
    /// Also repeat the core identity (name, age, key traits) before every reply.
    pub auto_reminder: bool,
    /// How many memories go into each prompt besides pinned ones.
    pub memory_slots: u32,
    /// Summarize old messages that no longer fit the context, so nothing is forgotten.
    pub summaries: bool,
    /// How many recent messages are scanned for memory and lore keywords.
    pub recall_window: u32,
    /// Share of the context, in percent, kept for what is brought back from memory. The rest
    /// is recent chat.
    pub memory_share: u32,
}

impl Default for Consistency {
    fn default() -> Self {
        Self {
            reminder: String::new(),
            auto_reminder: true,
            memory_slots: 12,
            summaries: true,
            recall_window: 6,
            memory_share: 15,
        }
    }
}

/// What the character has picked up from the user's ratings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Learned {
    /// Style rules condensed from feedback; editable.
    pub style_notes: String,
    /// Exchanges the user rated up, used as voice examples.
    pub liked_examples: Vec<String>,
    pub use_liked_examples: bool,
}

impl Default for Learned {
    fn default() -> Self {
        Self {
            style_notes: String::new(),
            liked_examples: Vec::new(),
            use_liked_examples: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LoreEntry {
    pub title: String,
    /// Words that pull this entry into the prompt.
    pub keys: Vec<String>,
    pub text: String,
    /// Always included, whatever the keywords.
    pub always: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TextingStyle {
    /// Short, casual messages like a phone chat.
    #[default]
    Texting,
    /// Spoken dialogue with light action narration.
    Roleplay,
    /// Longer novel-style prose.
    Prose,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Speech {
    pub style: TextingStyle,
    pub tone: String,
    pub vocabulary: String,
    pub catchphrases: Vec<String>,
    /// 0 = never, 100 = in every message.
    pub emoji_use: u8,
    pub language: String,
}

impl Default for Speech {
    fn default() -> Self {
        Self {
            style: TextingStyle::Texting,
            tone: String::new(),
            vocabulary: String::new(),
            catchphrases: Vec::new(),
            emoji_use: 30,
            language: "English".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Backstory {
    pub history: String,
    pub family: String,
    pub goals: String,
    /// Revealed gradually as trust grows.
    pub secrets: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum RelationshipStage {
    Strangers,
    #[default]
    Acquaintances,
    Friends,
    Dating,
    Partners,
    Married,
}

impl RelationshipStage {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Strangers => "strangers who have just met",
            Self::Acquaintances => "acquaintances getting to know each other",
            Self::Friends => "close friends",
            Self::Dating => "dating",
            Self::Partners => "in a committed relationship",
            Self::Married => "married",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Relationship {
    pub stage: RelationshipStage,
    pub how_we_met: String,
    pub what_they_call_user: String,
    pub shared_history: String,
    /// Live state, 0 to 100, updated as the chat goes.
    pub affection: u8,
    pub trust: u8,
    pub mood: String,
}

impl Default for Relationship {
    fn default() -> Self {
        Self {
            stage: RelationshipStage::Acquaintances,
            how_we_met: String::new(),
            what_they_call_user: String::new(),
            shared_history: String::new(),
            affection: 50,
            trust: 50,
            mood: "content".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Explicitness {
    /// Keeps things clean; fades to black.
    Clean,
    /// Romance and flirting, suggestive at most.
    #[default]
    Suggestive,
    /// Explicit adult content allowed.
    Explicit,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ContentDial {
    pub explicitness: Explicitness,
    /// Romance intensity 0 to 100.
    pub romance: u8,
    pub avoid_topics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelSettings {
    /// Engine id from settings; empty uses the default engine.
    pub engine_id: String,
    /// Model id on that engine; empty uses the engine's default.
    pub model: String,
    pub temperature: f32,
    pub top_p: f32,
    pub min_p: f32,
    pub repeat_penalty: f32,
    pub max_tokens: u32,
    pub context_tokens: u32,
    /// Stop strings for this request (e.g. "\nLeo:"), filled in per call; never stored.
    #[serde(skip)]
    pub stop: Vec<String>,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            engine_id: String::new(),
            model: String::new(),
            temperature: 0.9,
            top_p: 0.95,
            min_p: 0.05,
            repeat_penalty: 1.08,
            max_tokens: 400,
            context_tokens: 8192,
            stop: Vec::new(),
        }
    }
}

impl Character {
    /// Checks the rules every saved character must meet.
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::Invalid("The character needs a name.".into()));
        }
        if self.age < MIN_CHARACTER_AGE {
            return Err(Error::Invalid(format!(
                "Characters must be adults: age must be {MIN_CHARACTER_AGE} or over."
            )));
        }
        let sliders = [
            self.personality.warmth,
            self.personality.playfulness,
            self.personality.confidence,
            self.personality.flirtiness,
            self.personality.shyness,
            self.personality.jealousy,
            self.personality.sarcasm,
            self.personality.neediness,
            self.personality.curiosity,
            self.personality.verbosity,
            self.personality.humor,
            self.personality.intellect,
            self.personality.energy,
            self.personality.dominance,
            self.personality.romanticism,
            self.personality.patience,
            self.speech.emoji_use,
            self.relationship.affection,
            self.relationship.trust,
            self.content.romance,
        ];
        if sliders
            .iter()
            .chain(self.personality.custom.iter().map(|c| &c.value))
            .any(|v| *v > 100)
        {
            return Err(Error::Invalid("Sliders go from 0 to 100.".into()));
        }
        self.check_text_is_adult()
    }

    /// Refuses a sheet whose text anywhere describes the character as a minor, whatever
    /// the age field says. The quoted phrase tells the user what to change.
    pub fn check_text_is_adult(&self) -> Result<()> {
        let text = self.all_text();
        let reason = crate::adult::youth_reason(&text).or_else(|| {
            crate::adult::name_comma_age(&text, &self.name)
                .filter(|a| *a > 0 && *a < MIN_CHARACTER_AGE)
                .map(|a| format!("\"{}, {a}\"", self.name))
        });
        match reason {
            Some(r) => Err(Error::Invalid(format!(
                "Ember only hosts adult characters, and this sheet describes a minor ({r}). Change that text to save."
            ))),
            None => Ok(()),
        }
    }

    /// Every piece of free text on the sheet, one per line (not the avatar, ids or learned chat quotes).
    pub fn all_text(&self) -> String {
        fn walk(v: &serde_json::Value, out: &mut String) {
            match v {
                serde_json::Value::String(s) => {
                    out.push_str(s);
                    out.push('\n');
                }
                serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                serde_json::Value::Object(o) => {
                    for (k, x) in o {
                        if !matches!(
                            k.as_str(),
                            "id" | "avatar" | "learned" | "model" | "createdAt" | "updatedAt"
                        ) {
                            walk(x, out);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut out = String::new();
        if let Ok(v) = serde_json::to_value(self) {
            walk(&v, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minors_are_rejected() {
        let c = Character {
            name: "A".into(),
            age: 17,
            ..Default::default()
        };
        assert!(c.validate().is_err());
        let c = Character {
            name: "A".into(),
            age: 18,
            ..Default::default()
        };
        assert!(c.validate().is_ok());
        let mut c = Character {
            name: "A".into(),
            age: 25,
            ..Default::default()
        };
        c.lore.push(LoreEntry {
            title: "x".into(),
            text: "She is 15 years old.".into(),
            ..Default::default()
        });
        assert!(c.validate().is_err());
        let mut c = Character {
            name: "A".into(),
            age: 25,
            ..Default::default()
        };
        c.appearance.body = "looks like a child".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn partial_json_fills_defaults() {
        let c: Character = serde_json::from_str(r#"{"name":"Mia","age":27}"#).unwrap();
        assert_eq!(c.personality.warmth, 70);
        assert_eq!(c.speech.language, "English");
    }
}
