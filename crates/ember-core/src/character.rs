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

    /// Opening messages; the chat starts with one of them.
    pub greetings: Vec<String>,
    /// Example exchanges that teach the model the character's voice.
    pub example_dialogues: String,
    /// Scenario used when a chat does not pick one.
    pub default_scenario: String,
    /// Extra instructions appended to the system prompt.
    pub custom_instructions: String,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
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
            avatar: None,
            tagline: String::new(),
            appearance: Appearance::default(),
            personality: Personality::default(),
            speech: Speech::default(),
            backstory: Backstory::default(),
            relationship: Relationship::default(),
            content: ContentDial::default(),
            model: ModelSettings::default(),
            greetings: Vec::new(),
            example_dialogues: String::new(),
            default_scenario: String::new(),
            custom_instructions: String::new(),
            tags: Vec::new(),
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
            traits: Vec::new(),
            likes: Vec::new(),
            dislikes: Vec::new(),
        }
    }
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
            self.speech.emoji_use,
            self.relationship.affection,
            self.relationship.trust,
            self.content.romance,
        ];
        if sliders.iter().any(|v| *v > 100) {
            return Err(Error::Invalid("Sliders go from 0 to 100.".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minors_are_rejected() {
        let c = Character { name: "A".into(), age: 17, ..Default::default() };
        assert!(c.validate().is_err());
        let c = Character { name: "A".into(), age: 18, ..Default::default() };
        assert!(c.validate().is_ok());
    }

    #[test]
    fn partial_json_fills_defaults() {
        let c: Character = serde_json::from_str(r#"{"name":"Mia","age":27}"#).unwrap();
        assert_eq!(c.personality.warmth, 70);
        assert_eq!(c.speech.language, "English");
    }
}
