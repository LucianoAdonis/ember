//! Every character is told to let people leave, however clingy they are.
use chrono::Local;
use ember_core::character::Character;
use ember_core::chat::{Message, Role, Scenario, UserProfile};
use ember_core::context::build;
use ember_core::prompt::{says_goodbye, PromptInput, LET_GO};

/// The system prompt, and whether the reminder before the reply repeats the rule.
fn prompt_for(said: &str) -> (String, bool) {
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
    let history = [Message {
        id: String::new(),
        chat_id: String::new(),
        role: Role::User,
        variants: vec![said.into()],
        active: 0,
        created_at: String::new(),
    }];
    let messages = build(&PromptInput {
        character: &character,
        user: &user,
        scenario: &Scenario::default(),
        memories: &[],
        history: &history,
        now: Local::now(),
        last_seen: None,
        summary: None,
    })
    .messages;
    let repeated = messages[1..].iter().any(|m| m.content.contains(LET_GO));
    (messages[0].content.clone(), repeated)
}

#[test]
fn even_a_clingy_character_is_told_to_let_go() {
    let (system, repeated) = prompt_for("ok, gotta go!");
    assert!(system.contains("When Leo says goodbye"), "{system}");
    assert!(repeated);
    // Next to an ordinary message, small models take the reminder as a cue to say goodbye.
    let (system, repeated) = prompt_for("I just got home, what a day");
    assert!(system.contains("When Leo says goodbye"), "{system}");
    assert!(!repeated);
}

#[test]
fn knows_genuine_goodbyes() {
    for text in [
        "I have to go to sleep now, goodnight!",
        "ok I'm heading out, bye",
        "I need to get back to work. Talk later!",
        "I think I'm going to log off for today",
        "my friends are here, gotta go",
        "goodnight Mia",
        "Good night, sweetheart",
        "bye!!",
        "ok bye bye",
        "gtg ttyl",
        "I should go to bed",
        "I have to go",
        "sorry, I've got to go now",
        "it's late and I have to go to bed",
        "I have to go because my mom is calling",
        "I'm off to bed, sleep well",
        "well, see you tomorrow",
        "*yawns* I'm going to sleep",
        "gotta run, talk tomorrow?",
        "I'm logging off for the night",
        "alright, take care",
        "catch you later",
        "heading to bed now, night night",
        "I must go but this was fun",
        "Buenas noches, hablamos mañana",
        "Me tengo que ir, ¡adiós!",
        "bueno, me voy a dormir",
        "chao, que descanses",
        "ya me voy a la cama",
        "estoy cansado, buenas noches",
        "nos vemos!",
        "hasta mañana mi amor",
        "tengo que irme, me llaman",
        "me despido por hoy",
        "Goodnight, Mia",
        "I'm going to head out, thanks for listening",
        "bye for now",
        "I need to sleep, it's 2am",
        "time for bed, goodnight",
        "it was nice talking, bye Mia",
        "I'm leaving now, see you later",
        "brb dinner, bye",
        "goodnight! I loved today",
        "I gotta go to work now",
        "me voy, chao",
        "ya me tengo que ir a trabajar",
        "bueno, hablamos luego",
        "buenas noches amor",
        "me voy a la cama, hasta mañana",
        "adiós Mia",
        "tengo sueño, me voy a dormir ya",
    ] {
        assert!(says_goodbye(text), "{text}");
    }
}

/// The reminder makes small models end the chat, so none of these may get it.
#[test]
fn ordinary_messages_with_goodbye_words_are_not_goodbyes() {
    for text in [
        "",
        "I just got home, what a day",
        "do you want to watch a movie tonight?",
        "my sister left for Spain this morning and I feel a bit lost",
        "*grabs my coat* You lied to me. I'm leaving you, it's over.",
        "she stood by the window",
        "Hoy fue un buen día",
        "I have to go to the dentist tomorrow, any tips?",
        "do I need to go to the shop or do we have milk?",
        "we had such a good night yesterday",
        "what time should I be going to bed?",
        "my grandma never got to say goodbye to him",
        "I need to go shopping this weekend",
        "I have to go to work tomorrow, ugh",
        "should I log off and on again to fix this?",
        "I need to log off and on again to fix the wifi",
        "she said \"goodbye\" and closed the door",
        "don't say goodbye yet",
        "I don't have to go yet",
        "do you believe in love at first sight or should I walk by again?",
        "Bye Bye Birdie is my favorite musical",
        "the goodbye party is on Friday",
        "how do you say goodnight in French?",
        "I'm heading out to the shops with my sister, want anything?",
        "I'm going to sleep at my sister's on Saturday",
        "it was a good night for a walk",
        "when I see you tomorrow I'll bring cake",
        "we should talk later about the trip",
        "is it bad that I need to get back to work on Sundays?",
        "I got to go backstage after the show!",
        "Tengo que irme de viaje el lunes, ¿qué llevo?",
        "Buenas noches, ¿cómo estás?",
        "Hola, buenas noches",
        "fue una de esas buenas noches de verano",
        "no me tengo que ir todavía",
        "¿a qué hora me voy a dormir hoy?",
        "me voy a dormir a la casa de mi hermana el sábado",
        "nunca pude decirle adiós a mi abuelo",
        "¿nos vemos mañana en el café?",
        "hablamos mañana del proyecto con mi jefe",
        "mi perro se llama Chao",
        "I need to go over my notes before the exam",
        "we have to go to that new ramen place",
        "I have to go see my doctor on Monday",
        "gotta go shopping for a gift, ideas?",
        "I should sleep more, I feel awful lately",
        "I'm off work tomorrow!",
        "going to bed late is ruining my skin",
        "my flight is heading out at six",
        "he told me to take care of the cat",
        "see you in my dreams, that song is lovely",
        "later we can watch a film",
        "I finally said bye to my old job",
        "good night vision goggles are expensive",
        "I have to go through so much paperwork",
        "what a good night",
        "I must run a marathon one day",
        "I'm going to work on my novel tonight",
        "is bye bye miss american pie a good song",
        "que descanses es algo que siempre dice mi mamá",
        "debo irme temprano mañana, ¿me despiertas?",
        "tengo que irme a comprar pan, ¿quieres algo?",
        "me voy a dormir tarde siempre",
        "buenas noches Mia, qué tal tu día",
        "hasta mañana no sé el resultado",
        "me voy a acostar en la playa todo el verano",
    ] {
        assert!(!says_goodbye(text), "{text}");
        assert!(!prompt_for(text).1, "{text}");
    }
}

/// Goodbyes it is known to miss. They still have the rule in the system prompt.
#[test]
fn known_missed_goodbyes() {
    for text in [
        "I'll talk to you tomorrow",
        "buenas noches, descansa",
        "have a good night",
        "night!",
        "okay I gotta sleep",
    ] {
        assert!(!says_goodbye(text), "{text}");
        assert!(prompt_for(text).0.contains("When Leo says goodbye"));
    }
}
