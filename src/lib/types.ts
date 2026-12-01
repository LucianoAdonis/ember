// Mirrors the Rust types in crates/ember-core (camelCase over the wire).

export type TextingStyle = "texting" | "roleplay" | "prose";
export type RelationshipStage =
  | "strangers"
  | "acquaintances"
  | "friends"
  | "dating"
  | "partners"
  | "married";
export type Explicitness = "clean" | "suggestive" | "explicit";
export type Role = "user" | "character" | "narrator" | "direction";
export type EngineKind = "lmStudio" | "ollama" | "llamaCpp" | "koboldCpp" | "mlx" | "custom";

export interface Appearance {
  body: string;
  face: string;
  hair: string;
  eyes: string;
  style: string;
  currentOutfit: string;
  imagePrompt: string;
  imageNegativePrompt: string;
  imageSeed: number | null;
}

export interface Personality {
  warmth: number;
  playfulness: number;
  confidence: number;
  flirtiness: number;
  shyness: number;
  jealousy: number;
  sarcasm: number;
  neediness: number;
  curiosity: number;
  verbosity: number;
  traits: string[];
  likes: string[];
  dislikes: string[];
}

export interface Speech {
  style: TextingStyle;
  tone: string;
  vocabulary: string;
  catchphrases: string[];
  emojiUse: number;
  language: string;
}

export interface Backstory {
  history: string;
  family: string;
  goals: string;
  secrets: string[];
}

export interface Relationship {
  stage: RelationshipStage;
  howWeMet: string;
  whatTheyCallUser: string;
  sharedHistory: string;
  affection: number;
  trust: number;
  mood: string;
}

export interface ContentDial {
  explicitness: Explicitness;
  romance: number;
  avoidTopics: string[];
}

export interface ModelSettings {
  engineId: string;
  model: string;
  temperature: number;
  topP: number;
  minP: number;
  repeatPenalty: number;
  maxTokens: number;
  contextTokens: number;
}

export interface Character {
  id: string;
  name: string;
  age: number;
  pronouns: string;
  occupation: string;
  location: string;
  avatar: string | null;
  tagline: string;
  appearance: Appearance;
  personality: Personality;
  speech: Speech;
  backstory: Backstory;
  relationship: Relationship;
  content: ContentDial;
  model: ModelSettings;
  greetings: string[];
  exampleDialogues: string;
  defaultScenario: string;
  customInstructions: string;
  tags: string[];
  createdAt: string;
  updatedAt: string;
}

export interface Scenario {
  title: string;
  location: string;
  timeOfDay: string;
  weather: string;
  outfit: string;
  setup: string;
  narrator: boolean;
}

export interface Chat {
  id: string;
  characterId: string;
  title: string;
  scenario: Scenario;
  createdAt: string;
  updatedAt: string;
}

export interface Message {
  id: string;
  chatId: string;
  role: Role;
  variants: string[];
  active: number;
  createdAt: string;
}

export interface Memory {
  id: string;
  characterId: string;
  text: string;
  pinned: boolean;
  createdAt: string;
}

export interface UserProfile {
  name: string;
  pronouns: string;
  about: string;
}

export interface EngineConfig {
  id: string;
  name: string;
  kind: EngineKind;
  baseUrl: string;
  apiKey: string;
  defaultModel: string;
}

export interface AppSettings {
  adultConfirmed: boolean;
  defaultEngineId: string;
  delivery: "stream" | "delayed";
  typingCps: number;
  autoReflect: boolean;
  autoSuggest: boolean;
  theme: "dark" | "light";
}

export type StreamEvent =
  | { kind: "token"; text: string }
  | { kind: "done"; message: Message }
  | { kind: "error"; message: string };

export const MIN_AGE = 18;
