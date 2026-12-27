//! Ember core: characters, prompt assembly, local engine clients and storage.
//! Kept free of Tauri so it can be tested on its own.

pub mod adult;
pub mod archetypes;
pub mod card;
pub mod character;
pub mod chat;
pub mod context;
pub mod engine;
pub mod error;
pub mod place;
pub mod prompt;
pub mod recall;
pub mod sheet;
pub mod store;
pub mod vault;

pub use character::Character;
pub use error::{Error, Result};
