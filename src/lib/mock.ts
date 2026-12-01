// A small in-memory backend so the UI runs in a plain browser (`pnpm dev`)
// without Tauri or an engine. Replies are canned; nothing is saved.

import type {
  AppSettings,
  Character,
  Chat,
  EngineConfig,
  Memory,
  Message,
  Role,
  StreamEvent,
} from "./types";
import { blankCharacter } from "./defaults";

let n = 0;
const id = () => `demo-${++n}`;
const now = () => new Date().toISOString();

const engines: EngineConfig[] = [
  { id: "lmstudio", name: "LM Studio", kind: "lmStudio", baseUrl: "http://127.0.0.1:1234/v1", apiKey: "", defaultModel: "" },
  { id: "ollama", name: "Ollama", kind: "ollama", baseUrl: "http://127.0.0.1:11434/v1", apiKey: "", defaultModel: "" },
  { id: "llamacpp", name: "llama.cpp server", kind: "llamaCpp", baseUrl: "http://127.0.0.1:8080/v1", apiKey: "", defaultModel: "" },
  { id: "koboldcpp", name: "KoboldCpp", kind: "koboldCpp", baseUrl: "http://127.0.0.1:5001/v1", apiKey: "", defaultModel: "" },
  { id: "mlx", name: "MLX (mlx_lm.server)", kind: "mlx", baseUrl: "http://127.0.0.1:8081/v1", apiKey: "", defaultModel: "" },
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

const characters: Character[] = [demo];
const chats: Chat[] = [];
const messages: Message[] = [];
const memories: Memory[] = [
  { id: id(), characterId: demo.id, text: "Leo's dog is called Pixel", pinned: true, createdAt: now() },
  { id: id(), characterId: demo.id, text: "They first met at the bakery counter", pinned: false, createdAt: now() },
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

type Args = Record<string, any>;

export async function mockInvoke<T>(cmd: string, a: Args = {}): Promise<T> {
  const r = (v: unknown) => v as T;
  switch (cmd) {
    case "get_settings": return r({ ...settings });
    case "save_settings": settings = a.value; return r(undefined);
    case "get_profile": return r({ ...profile });
    case "save_profile": profile = a.value; return r(undefined);
    case "list_engines": case "engine_presets": return r(engines.map((e) => ({ ...e })));
    case "save_engines": return r(undefined);
    case "engine_models": throw `Demo mode: can't reach ${a.value.baseUrl} from the browser preview.`;
    case "list_characters": return r(characters.map((c) => structuredClone(c)));
    case "get_character": return r(structuredClone(characters.find((c) => c.id === a.id)));
    case "new_character": return r(blankCharacter());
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
    case "delete_chat": chats.splice(chats.findIndex((c) => c.id === a.id), 1); return r(undefined);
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
    case "preview_reply": {
      const text = `Hi, I'm ${a.character.name || "nameless"}. ${canned[0]}`;
      await stream(a.channel, text);
      return r(text);
    }
    case "stop_generation": return r(undefined);
    case "suggest_replies": return r(["I came for you, obviously.", "Croissants. Definitely the croissants.", "Want to close early and go to the beach?"]);
    case "list_memories": return r(memories.filter((m) => m.characterId === a.characterId));
    case "add_memory": { const m = { id: id(), characterId: a.characterId, text: a.text, pinned: a.pinned, createdAt: now() }; memories.unshift(m); return r(m); }
    case "update_memory": { const m = memories.find((x) => x.id === a.id); if (m) { m.text = a.text; m.pinned = a.pinned; } return r(undefined); }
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
