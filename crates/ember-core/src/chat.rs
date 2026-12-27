//! Chats, messages and memories.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    User,
    Character,
    /// Narration or a scene description.
    Narrator,
    /// A hidden stage direction from the user to the model; never shown as dialogue.
    Direction,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Character => "character",
            Role::Narrator => "narrator",
            Role::Direction => "direction",
        }
    }

    pub fn parse(s: &str) -> Role {
        match s {
            "user" => Role::User,
            "narrator" => Role::Narrator,
            "direction" => Role::Direction,
            _ => Role::Character,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Scenario {
    pub title: String,
    pub location: String,
    pub time_of_day: String,
    pub weather: String,
    pub outfit: String,
    /// What is going on and how the scene starts.
    pub setup: String,
    /// When true the model also narrates the surroundings.
    pub narrator: bool,
}

impl Scenario {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty()
            && self.location.is_empty()
            && self.time_of_day.is_empty()
            && self.weather.is_empty()
            && self.outfit.is_empty()
            && self.setup.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    pub character_id: String,
    pub title: String,
    pub scenario: Scenario,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub role: Role,
    /// Every generated version of this message; `active` picks the one shown.
    pub variants: Vec<String>,
    pub active: usize,
    pub created_at: String,
}

impl Message {
    pub fn text(&self) -> &str {
        self.variants
            .get(self.active)
            .map(String::as_str)
            .unwrap_or("")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Memory {
    pub id: String,
    pub character_id: String,
    pub text: String,
    /// "about you", "relationship", "events", "preferences", or anything the user types.
    pub category: String,
    /// Pinned memories are in every prompt, and only the user changes them.
    pub pinned: bool,
    pub created_at: String,
    /// The user message it was learned from; empty when the user wrote or edited it.
    pub source_message_id: Option<String>,
    /// Set when it stopped being true. Past memories stay out of prompts but can be restored.
    pub retired_at: Option<String>,
}

pub const MEMORY_CATEGORIES: &[&str] = &[
    "about you",
    "relationship",
    "events",
    "preferences",
    "promises",
];

/// A thumbs up or down on a character's reply, with an optional note.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Feedback {
    pub id: String,
    pub character_id: String,
    pub message_id: String,
    /// +1 or -1.
    pub rating: i8,
    pub note: String,
    /// The rated reply's text at the time of rating.
    pub reply: String,
    pub created_at: String,
}

/// Who the user is, as the character knows them.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UserProfile {
    pub name: String,
    pub pronouns: String,
    pub about: String,
}
