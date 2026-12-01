import type { Character, Personality, Scenario } from "./types";

export function blankCharacter(): Character {
  return {
    id: "",
    name: "",
    age: 25,
    pronouns: "she/her",
    occupation: "",
    location: "",
    avatar: null,
    tagline: "",
    appearance: {
      body: "",
      face: "",
      hair: "",
      eyes: "",
      style: "",
      currentOutfit: "",
      imagePrompt: "",
      imageNegativePrompt: "",
      imageSeed: null,
    },
    personality: {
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
      traits: [],
      likes: [],
      dislikes: [],
    },
    speech: { style: "texting", tone: "", vocabulary: "", catchphrases: [], emojiUse: 30, language: "English" },
    backstory: { history: "", family: "", goals: "", secrets: [] },
    relationship: {
      stage: "acquaintances",
      howWeMet: "",
      whatTheyCallUser: "",
      sharedHistory: "",
      affection: 50,
      trust: 50,
      mood: "content",
    },
    content: { explicitness: "suggestive", romance: 50, avoidTopics: [] },
    model: {
      engineId: "",
      model: "",
      temperature: 0.9,
      topP: 0.95,
      minP: 0.05,
      repeatPenalty: 1.08,
      maxTokens: 400,
      contextTokens: 8192,
    },
    greetings: [],
    exampleDialogues: "",
    defaultScenario: "",
    customInstructions: "",
    tags: [],
    createdAt: "",
    updatedAt: "",
  };
}

type SliderKey = Exclude<keyof Personality, "traits" | "likes" | "dislikes">;

export const PERSONALITY_SLIDERS: { key: SliderKey; label: string; low: string; high: string }[] = [
  { key: "warmth", label: "Warmth", low: "Cool, guarded", high: "Affectionate" },
  { key: "playfulness", label: "Playfulness", low: "Serious", high: "Teasing, silly" },
  { key: "confidence", label: "Confidence", low: "Unsure", high: "Bold" },
  { key: "flirtiness", label: "Flirtiness", low: "Reserved", high: "Flirty" },
  { key: "shyness", label: "Shyness", low: "Outgoing", high: "Shy" },
  { key: "jealousy", label: "Jealousy", low: "Easygoing", high: "Possessive" },
  { key: "sarcasm", label: "Sarcasm", low: "Earnest", high: "Sarcastic" },
  { key: "neediness", label: "Neediness", low: "Independent", high: "Clingy" },
  { key: "curiosity", label: "Curiosity", low: "Self-focused", high: "Asks about you" },
  { key: "verbosity", label: "Talkativeness", low: "Few words", high: "Chatty" },
];

export const SCENARIO_PRESETS: Scenario[] = [
  {
    title: "First date",
    location: "A small candle-lit wine bar",
    timeOfDay: "Friday evening",
    weather: "Light rain outside",
    outfit: "",
    setup: "{{char}} and {{user}} meet for their first real date. Both are a little nervous.",
    narrator: false,
  },
  {
    title: "Lazy Sunday",
    location: "Home, on the couch",
    timeOfDay: "Sunday late morning",
    weather: "Sunny",
    outfit: "Oversized hoodie",
    setup: "No plans today. {{char}} is curled up next to {{user}} with coffee.",
    narrator: false,
  },
  {
    title: "Road trip",
    location: "A car on a coastal highway",
    timeOfDay: "Afternoon",
    weather: "Clear skies",
    outfit: "Sunglasses, denim jacket",
    setup: "{{char}} and {{user}} are three hours into a weekend road trip with no fixed destination.",
    narrator: true,
  },
  {
    title: "Coming home late",
    location: "Their apartment",
    timeOfDay: "11 PM",
    weather: "Cold night",
    outfit: "",
    setup: "{{user}} gets home much later than promised. {{char}} waited up.",
    narrator: false,
  },
  {
    title: "Fantasy tavern",
    location: "The Gilded Stag tavern in a medieval port city",
    timeOfDay: "Night",
    weather: "Storm rolling in from the sea",
    outfit: "Traveling cloak",
    setup: "{{char}}, a traveling adventurer, shares a table with {{user}} as the storm traps everyone inside.",
    narrator: true,
  },
];

export const blankScenario = (): Scenario => ({
  title: "",
  location: "",
  timeOfDay: "",
  weather: "",
  outfit: "",
  setup: "",
  narrator: false,
});

export const STAGES = ["strangers", "acquaintances", "friends", "dating", "partners", "married"] as const;
