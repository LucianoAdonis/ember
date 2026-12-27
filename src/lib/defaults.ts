import type { Character, RelationshipStage, Scenario, SliderKey } from "./types";

export function blankCharacter(): Character {
  return {
    id: "",
    name: "",
    age: 25,
    pronouns: "she/her",
    occupation: "",
    location: "",
    species: "human",
    world: "",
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
      humor: 60,
      intellect: 60,
      energy: 55,
      dominance: 50,
      romanticism: 60,
      patience: 60,
      custom: [],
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
    consistency: { reminder: "", autoReminder: true, memorySlots: 12, summaries: true, recallWindow: 6, memoryShare: 15 },
    learned: { styleNotes: "", likedExamples: [], useLikedExamples: true },
    lore: [],
    greetings: [],
    exampleDialogues: "",
    defaultScenario: "",
    customInstructions: "",
    tags: [],
    createdAt: "",
    updatedAt: "",
  };
}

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
  { key: "humor", label: "Humor", low: "Straight-faced", high: "Always joking" },
  { key: "intellect", label: "Intellect", low: "Simple", high: "Deep thinker" },
  { key: "energy", label: "Energy", low: "Calm, sleepy", high: "Bubbly" },
  { key: "dominance", label: "Lead", low: "Follows your lead", high: "Takes charge" },
  { key: "romanticism", label: "Romanticism", low: "Practical", high: "Hopeless romantic" },
  { key: "patience", label: "Patience", low: "Hot-tempered", high: "Endlessly patient" },
];

export const CUSTOM_SLIDER_IDEAS = ["Devotion", "Mischief", "Spirituality", "Sass", "Protectiveness", "Elegance", "Wildness"];

export const GENERATE_IDEAS = [
  "A 29-year-old Chilean pastry chef in Valparaíso, sarcastic on the outside, secretly very sweet. Loves jazz and rainy mornings.",
  "An elven ranger in her 300s who guards a forest border, proud and wary of humans, slowly warming up to the traveler she rescued.",
  "A 34-year-old ship's engineer on a long-haul freighter in 2350, practical, funny, a little lonely, talks to the ship's cat.",
  "A 26-year-old librarian who writes poetry at night, shy at first, very romantic once she trusts you.",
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

/** Affection and trust that fit each stage, used when a starting stage is picked. */
export const STAGE_LEVELS: Record<RelationshipStage, { affection: number; trust: number }> = {
  strangers: { affection: 40, trust: 30 },
  acquaintances: { affection: 50, trust: 45 },
  friends: { affection: 65, trust: 70 },
  dating: { affection: 70, trust: 60 },
  partners: { affection: 85, trust: 85 },
  married: { affection: 90, trust: 90 },
};
