//! Every character is told to let people leave, however clingy they are.
use chrono::Local;
use ember_core::character::Character;
use ember_core::chat::{Scenario, UserProfile};
use ember_core::prompt::{build_messages, PromptInput, LET_GO};

#[test]
fn even_a_clingy_character_is_told_to_let_go() {
    let mut character = Character {
        name: "Mia".into(),
        age: 27,
        ..Default::default()
    };
    character.personality.neediness = 100;
    character.personality.jealousy = 100;
    let user = UserProfile {
        name: "Leo".into(),
        ..Default::default()
    };
    let input = PromptInput {
        character: &character,
        user: &user,
        scenario: &Scenario::default(),
        memories: &[],
        history: &[],
        now: Local::now(),
        last_seen: None,
        summary: None,
    };
    let messages = build_messages(&input).messages;
    let system = &messages[0].content;
    assert!(system.contains("When Leo says goodbye"), "{system}");
    // And again next to the newest message, where small models still follow it.
    assert!(messages[1..].iter().any(|m| m.content.contains(LET_GO)));
}
