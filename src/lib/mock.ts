// A small in-memory backend so the UI runs in a plain browser (`pnpm dev`)
// without Tauri or an engine. Replies are canned; nothing is saved.

import type {
  AppSettings,
  Archetype,
  Character,
  Chat,
  ChatContext,
  Destination,
  EngineConfig,
  Feedback,
  Memory,
  Message,
  Role,
  StreamEvent,
} from "./types";
import { CLOUD_KINDS } from "./types";
import { blankCharacter } from "./defaults";
import archetypes from "../../crates/ember-core/src/archetypes.json";

let n = 0;
const id = () => `demo-${++n}`;
const now = () => new Date().toISOString();

const engines: EngineConfig[] = [
  { id: "lmstudio", name: "LM Studio", kind: "lmStudio", baseUrl: "http://127.0.0.1:1234/v1", apiKey: "", defaultModel: "", region: "" },
  { id: "ollama", name: "Ollama", kind: "ollama", baseUrl: "http://127.0.0.1:11434/v1", apiKey: "", defaultModel: "", region: "" },
  { id: "llamacpp", name: "llama.cpp server", kind: "llamaCpp", baseUrl: "http://127.0.0.1:8080/v1", apiKey: "", defaultModel: "", region: "" },
  { id: "koboldcpp", name: "KoboldCpp", kind: "koboldCpp", baseUrl: "http://127.0.0.1:5001/v1", apiKey: "", defaultModel: "", region: "" },
  { id: "mlx", name: "MLX (mlx_lm.server)", kind: "mlx", baseUrl: "http://127.0.0.1:8081/v1", apiKey: "", defaultModel: "", region: "" },
];

let settings: AppSettings = {
  adultConfirmed: false,
  defaultEngineId: "lmstudio",
  delivery: "delayed",
  typingCps: 28,
  autoReflect: true,
  autoSuggest: true,
  theme: "dark",
};
let profile = { name: "Leo", pronouns: "he/him", about: "Works in software, loves hiking." };

const demo: Character = {
  ...blankCharacter(),
  id: "demo-mia",
  name: "Mia Laurent",
  age: 27,
  occupation: "Pastry chef at a small bakery",
  location: "Valparaíso",
  tagline: "Flour on her cheek, sarcasm on her tongue.",
  greetings: ["You're up early. Did you come for the croissants or for me? 😏"],
  createdAt: now(),
  updatedAt: now(),
};
demo.personality.traits = ["bakes when stressed", "competitive at board games"];
demo.personality.likes = ["rainy mornings", "jazz", "old films"];
demo.relationship.stage = "dating";
demo.relationship.affection = 68;
demo.relationship.trust = 55;
demo.relationship.mood = "playful";
demo.appearance.hair = "Shoulder-length dark curls";
demo.appearance.eyes = "Hazel eyes";

demo.lore = [{ title: "The bakery", keys: ["bakery", "Petit"], text: "Le Petit Four, a tiny bakery on Cerro Alegre with a blue door.", always: false }];
demo.learned.styleNotes = "Mia should tease gently, then turn sincere.\nMia should not lecture or use formal language.";

const characters: Character[] = [demo];
const feedback: Feedback[] = [];
/** Which chat each rated message was in, still known after the message is deleted. */
const ratedIn: Record<string, string> = {};
let vault = { enabled: false, unlocked: true, pass: "" };
let defaults: Character | null = null;
const summaries: Record<string, string> = {};
const chats: Chat[] = [];
const messages: Message[] = [];
const memories: Memory[] = [
  { id: id(), characterId: demo.id, text: "Leo's dog is called Pixel", category: "about you", pinned: true, createdAt: now(), sourceMessageId: null, retiredAt: null },
  { id: id(), characterId: demo.id, text: "They first met at the bakery counter", category: "relationship", pinned: false, createdAt: now(), sourceMessageId: null, retiredAt: null },
  { id: id(), characterId: demo.id, text: "Promised to take her to the jazz bar on Friday", category: "promises", pinned: false, createdAt: now(), sourceMessageId: null, retiredAt: null },
  { id: id(), characterId: demo.id, text: "Leo works at a bank", category: "about you", pinned: false, createdAt: now(), sourceMessageId: null, retiredAt: now() },
];
const listeners: Record<string, ((p: string) => void)[]> = {};

const canned = [
  "Mm, I was hoping you'd say that. Come sit, I saved you the last pain au chocolat.",
  "You always know how to make me laugh. Tell me about your day first though.",
  "Careful, flattery gets you extra frosting around here. 😌",
];

function msg(chatId: string, role: Role, text: string): Message {
  const m = { id: id(), chatId, role, variants: [text], active: 0, createdAt: now() };
  messages.push(m);
  return m;
}

async function stream(cb: (e: StreamEvent) => void, text: string) {
  for (const word of text.split(/(\s+)/)) {
    await new Promise((r) => setTimeout(r, 25));
    cb({ kind: "token", text: word });
  }
}

/** Fills a partial archetype sheet from a blank one, as the Rust side does. */
function fullSheet(partial: Record<string, any>): Character {
  const c = blankCharacter() as Record<string, any>;
  for (const [k, v] of Object.entries(partial)) c[k] = v && typeof v === "object" && !Array.isArray(v) ? { ...c[k], ...v } : v;
  if (defaults) {
    c.model = defaults.model;
    c.consistency = defaults.consistency;
    c.speech.language = defaults.speech.language;
    c.content = { ...c.content, explicitness: defaults.content.explicitness, avoidTopics: defaults.content.avoidTopics };
  }
  return structuredClone(c) as Character;
}

type Args = Record<string, any>;

/** Rough stand-in for ember-core's place.rs, enough for the demo's own engines. */
const mockDestination = (e: EngineConfig): Destination => {
  const local = !CLOUD_KINDS.includes(e.kind) && /\/\/(127\.|localhost)/.test(e.baseUrl);
  return { place: local ? "thisComputer" : "internet", name: e.name, host: e.baseUrl.replace(/^\w+:\/\//, "").replace(/[:/].*$/, "") };
};

export async function mockInvoke<T>(cmd: string, a: Args = {}): Promise<T> {
  const r = (v: unknown) => v as T;
  if (vault.enabled && !vault.unlocked && !["vault_status", "vault_unlock", "get_settings"].includes(cmd)) throw "The vault is locked.";
  switch (cmd) {
    case "vault_status": return r({ enabled: vault.enabled, unlocked: vault.unlocked });
    case "vault_unlock": if (a.passphrase !== vault.pass) throw "Wrong passphrase."; vault.unlocked = true; return r(undefined);
    case "vault_lock": if (vault.enabled) vault.unlocked = false; return r(undefined);
    case "vault_set_passphrase":
      if (vault.enabled && a.current !== vault.pass) throw "Wrong passphrase.";
      if (a.passphrase.length < 4) throw "Use a passphrase of at least 4 characters.";
      vault = { enabled: true, unlocked: true, pass: a.passphrase }; return r(undefined);
    case "vault_disable": if (a.passphrase !== vault.pass) throw "Wrong passphrase."; vault = { enabled: false, unlocked: true, pass: "" }; return r(undefined);
    case "cloud_presets": return r([
      { id: "anthropic", name: "Claude API (Anthropic)", kind: "anthropic", baseUrl: "https://api.anthropic.com/v1", apiKey: "", defaultModel: "claude-opus-5-5", region: "" },
      { id: "bedrock", name: "Amazon Bedrock (Claude)", kind: "bedrock", baseUrl: "", apiKey: "", defaultModel: "anthropic.claude-opus-5-5", region: "us-east-1" },
      { id: "openrouter", name: "OpenRouter", kind: "openAiCloud", baseUrl: "https://openrouter.ai/api/v1", apiKey: "", defaultModel: "", region: "" },
    ]);
    case "export_everything": return r(JSON.stringify({ app: "Ember", format: 1, data: { characters, chats, messages, memories, feedback } }, null, 2));
    case "erase_everything":
      for (const list of [characters, chats, messages, memories, feedback]) list.length = 0;
      vault = { enabled: false, unlocked: true, pass: "" };
      settings = { ...settings, adultConfirmed: false };
      return r(undefined);
    case "engine_destination": return r(mockDestination(a.value));
    case "character_destination": {
      const c = characters.find((x) => x.id === a.characterId);
      return r(mockDestination(engines.find((e) => e.id === (c?.model.engineId || settings.defaultEngineId)) ?? engines[0]));
    }
    case "rated_in_chat": return r({ here: feedback.filter((f) => ratedIn[f.messageId] === a.id).length, unplaced: 0 });
    case "save_character_defaults": defaults = a.value; return r(undefined);
    case "list_archetypes": return r(archetypes.map((x) => ({ ...x, character: fullSheet(x.character) }) as Archetype));
    case "generate_character": {
      await new Promise((res) => setTimeout(res, 800));
      const c = { ...blankCharacter(), ...(defaults ?? {}), id: "", name: "Isla Moreno", age: 29, occupation: "Pastry chef", location: "Valparaíso", tagline: "Sarcastic outside, soft inside.", greetings: ["Oh, it's you. I may have saved you a croissant. Maybe."] };
      c.personality.traits = ["hums while baking", "terrible at hiding feelings"];
      c.backstory.history = `Generated from: ${a.description}`;
      return r(c);
    }
    case "refine_character": {
      await new Promise((res) => setTimeout(res, 600));
      const c: Character = structuredClone(a.character);
      c.customInstructions = `${c.customInstructions}\n(Demo refine: ${a.instruction})`.trim();
      return r(c);
    }
    case "rate_message": {
      const m = messages.find((x) => x.id === a.messageId)!;
      const chat = chats.find((c) => c.id === m.chatId)!;
      const i = feedback.findIndex((f) => f.messageId === a.messageId);
      if (i >= 0) feedback.splice(i, 1);
      ratedIn[m.id] = m.chatId;
      if (a.rating !== 0) feedback.unshift({ id: id(), characterId: chat.characterId, messageId: m.id, rating: a.rating, note: a.note, reply: m.variants[m.active], createdAt: now() });
      const c = characters.find((x) => x.id === chat.characterId)!;
      if (a.rating > 0) c.learned.likedExamples.unshift(`{{char}}: ${m.variants[m.active]}`);
      return r(structuredClone(c));
    }
    case "list_feedback": return r(feedback.filter((f) => f.characterId === a.characterId));
    case "learn_style": {
      const c = characters.find((x) => x.id === a.characterId)!;
      if (!feedback.some((f) => f.characterId === c.id)) throw "Rate a few replies first (thumbs up or down, with a note if you like).";
      c.learned.styleNotes = feedback.filter((f) => f.note).map((f) => `${c.name.split(" ")[0]} should ${f.rating > 0 ? "keep" : "avoid"}: ${f.note}`).join("\n") || c.learned.styleNotes;
      return r(structuredClone(c));
    }
    case "export_training_data": {
      const liked = feedback.filter((f) => f.characterId === a.characterId && f.rating > 0);
      if (!liked.length) throw "No liked replies yet. Give a thumbs up to replies you want the model to learn from.";
      return r(liked.map((f) => JSON.stringify({ messages: [{ role: "assistant", content: f.reply }] })).join("\n") + "\n");
    }
    case "get_summary": return r(summaries[a.chatId] ?? null);
    case "set_summary": summaries[a.chatId] = a.text; return r(undefined);
    case "get_settings": return r({ ...settings });
    case "save_settings": settings = a.value; return r(undefined);
    case "get_profile": return r({ ...profile });
    case "save_profile": profile = a.value; return r(undefined);
    case "list_engines": case "engine_presets": return r(engines.map((e) => ({ ...e })));
    case "save_engines": return r(undefined);
    case "engine_models": throw `Demo mode: can't reach ${a.value.baseUrl} from the browser preview.`;
    case "list_characters": return r(characters.map((c) => structuredClone(c)));
    case "get_character": return r(structuredClone(characters.find((c) => c.id === a.id)));
    case "new_character": return r({ ...blankCharacter(), ...(defaults ? { ...structuredClone(defaults), id: "", name: "", avatar: null, tagline: "", greetings: [], lore: [], learned: blankCharacter().learned, backstory: blankCharacter().backstory } : {}) });
    case "save_character": {
      const c: Character = structuredClone(a.value);
      if (!c.name.trim()) throw "The character needs a name.";
      if (c.age < 18) throw "Characters must be adults: age must be 18 or over.";
      if (!c.id) { c.id = id(); c.createdAt = now(); }
      c.updatedAt = now();
      const i = characters.findIndex((x) => x.id === c.id);
      if (i >= 0) characters[i] = c; else characters.unshift(c);
      return r(structuredClone(c));
    }
    case "delete_character": characters.splice(characters.findIndex((c) => c.id === a.id), 1); return r(undefined);
    case "import_card": throw "Card import needs the desktop app.";
    case "export_card": return r(JSON.stringify({ spec: "chara_card_v2", data: { name: "demo" } }, null, 2));
    case "list_chats": return r(chats.filter((c) => c.characterId === a.characterId));
    case "create_chat": {
      const chat: Chat = { id: id(), characterId: a.characterId, title: a.title, scenario: a.scenario, createdAt: now(), updatedAt: now() };
      chats.unshift(chat);
      const c = characters.find((x) => x.id === a.characterId);
      const g = c?.greetings[a.greeting ?? 0];
      if (g) msg(chat.id, "character", g);
      return r(chat);
    }
    case "update_chat": { const c = chats.find((x) => x.id === a.id); if (c) { c.title = a.title; c.scenario = a.scenario; } return r(undefined); }
    case "delete_chat":
      if (a.ratings) {
        for (const f of feedback.filter((x) => ratedIn[x.messageId] === a.id)) feedback.splice(feedback.indexOf(f), 1);
      }
      chats.splice(chats.findIndex((c) => c.id === a.id), 1); return r(undefined);
    case "list_messages": return r(messages.filter((m) => m.chatId === a.chatId).map((m) => structuredClone(m)));
    case "edit_message": { const m = messages.find((x) => x.id === a.id)!; m.variants[m.active] = a.text; return r(structuredClone(m)); }
    case "delete_message": messages.splice(messages.findIndex((m) => m.id === a.id), 1); return r(undefined);
    case "rewind_to": {
      const m = messages.find((x) => x.id === a.id)!;
      const inChat = messages.filter((x) => x.chatId === m.chatId);
      for (const x of inChat.slice(inChat.indexOf(m))) messages.splice(messages.indexOf(x), 1);
      return r(undefined);
    }
    case "branch_chat": {
      const m = messages.find((x) => x.id === a.messageId)!;
      const src = chats.find((c) => c.id === m.chatId)!;
      const chat: Chat = { ...src, id: id(), title: `${src.title} (branch)` };
      chats.unshift(chat);
      const inChat = messages.filter((x) => x.chatId === src.id);
      for (const x of inChat.slice(0, inChat.indexOf(m) + 1)) messages.push({ ...structuredClone(x), id: id(), chatId: chat.id });
      return r(chat);
    }
    case "set_active_variant": { const m = messages.find((x) => x.id === a.id)!; m.active = a.active; return r(structuredClone(m)); }
    case "send_message": {
      if (a.text.trim()) msg(a.chatId, a.role, a.text.trim());
      const text = canned[messages.length % canned.length];
      await stream(a.channel, text);
      const m = msg(a.chatId, "character", text);
      a.channel({ kind: "done", message: m });
      return r(m);
    }
    case "regenerate": {
      const m = messages.find((x) => x.id === a.messageId)!;
      const text = canned[(m.variants.length + 1) % canned.length];
      await stream(a.channel, text);
      m.variants.push(text);
      m.active = m.variants.length - 1;
      a.channel({ kind: "done", message: structuredClone(m) });
      return r(structuredClone(m));
    }
    case "continue_reply": {
      const m = messages.find((x) => x.id === a.messageId)!;
      const more = "…and that's the rest of what I wanted to say.";
      await stream(a.channel, more);
      m.variants[m.active] = `${m.variants[m.active]} ${more}`;
      a.channel({ kind: "done", message: structuredClone(m), truncated: false });
      return r(structuredClone(m));
    }
    case "preview_reply": {
      const text = `Hi, I'm ${a.character.name || "nameless"}. ${canned[0]}`;
      await stream(a.channel, text);
      return r(text);
    }
    case "stop_generation": return r(undefined);
    case "suggest_replies": return r(["I came for you, obviously.", "Croissants. Definitely the croissants.", "Want to close early and go to the beach?"]);
    case "list_memories": return r(memories.filter((m) => m.characterId === a.characterId && !m.retiredAt));
    case "list_past_memories": return r(memories.filter((m) => m.characterId === a.characterId && m.retiredAt));
    case "restore_memory": { const m = memories.find((x) => x.id === a.id); if (m) m.retiredAt = null; return r(undefined); }
    case "context_report": {
      const inChat = messages.filter((m) => m.chatId === a.chatId);
      if (!inChat.some((m) => m.role === "user")) return r(null);
      const report: ChatContext = {
        window: 4096, reply: 400, sheet: 720, pinned: 14, summary: 260, background: 390, recent: 1650,
        recentMessages: inChat.length, olderMessages: 212, sheetTrimmed: false,
        memoryIds: memories.filter((m) => !m.retiredAt).slice(0, 2).map((m) => m.id),
        moments: [{ messageId: "demo", date: "14 Nov 2026", text: "Leo: My sister Ana is visiting in January.\n  Mia: Then I'm making her the lemon tart." }],
        setWindow: 8192, loadedWindow: 4096, engineName: "LM Studio",
      };
      return r(report);
    }
    case "add_memory": { const m = { id: id(), characterId: a.characterId, text: a.text, category: a.category, pinned: a.pinned, createdAt: now(), sourceMessageId: null, retiredAt: null }; memories.unshift(m); return r(m); }
    case "update_memory": { const m = memories.find((x) => x.id === a.id); if (m) { m.text = a.text; m.category = a.category; m.pinned = a.pinned; } return r(undefined); }
    case "delete_memory": memories.splice(memories.findIndex((m) => m.id === a.id), 1); return r(undefined);
  }
  throw `Unknown command ${cmd}`;
}

export async function mockListen(event: string, cb: (p: string) => void): Promise<() => void> {
  (listeners[event] ??= []).push(cb);
  return () => {
    listeners[event] = listeners[event].filter((x) => x !== cb);
  };
}
