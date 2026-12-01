import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import type {
  AppSettings,
  Character,
  Chat,
  EngineConfig,
  Memory,
  Message,
  Role,
  Scenario,
  StreamEvent,
  UserProfile,
} from "./types";
import { mockInvoke, mockListen } from "./mock";

/** True inside the Tauri app; false in a plain browser, where a demo backend is used. */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type StreamCb = (e: StreamEvent) => void;

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? tauriInvoke<T>(cmd, args) : mockInvoke<T>(cmd, args);
}

function channel(cb: StreamCb): Channel<StreamEvent> | StreamCb {
  if (!inTauri) return cb;
  const ch = new Channel<StreamEvent>();
  ch.onmessage = cb;
  return ch;
}

export function onCharacterUpdated(cb: (id: string) => void): Promise<() => void> {
  if (!inTauri) return mockListen("character-updated", cb);
  return tauriListen<string>("character-updated", (e) => cb(e.payload));
}

export const api = {
  getSettings: () => call<AppSettings>("get_settings"),
  saveSettings: (value: AppSettings) => call<void>("save_settings", { value }),
  getProfile: () => call<UserProfile>("get_profile"),
  saveProfile: (value: UserProfile) => call<void>("save_profile", { value }),

  listEngines: () => call<EngineConfig[]>("list_engines"),
  saveEngines: (value: EngineConfig[]) => call<void>("save_engines", { value }),
  enginePresets: () => call<EngineConfig[]>("engine_presets"),
  engineModels: (value: EngineConfig) => call<string[]>("engine_models", { value }),

  listCharacters: () => call<Character[]>("list_characters"),
  getCharacter: (id: string) => call<Character>("get_character", { id }),
  newCharacter: () => call<Character>("new_character"),
  saveCharacter: (value: Character) => call<Character>("save_character", { value }),
  deleteCharacter: (id: string) => call<void>("delete_character", { id }),
  importCard: (bytes: number[], avatar: string | null) =>
    call<{ character: Character; needsAge: boolean }>("import_card", { bytes, avatar }),
  exportCard: (id: string) => call<string>("export_card", { id }),

  listChats: (characterId: string) => call<Chat[]>("list_chats", { characterId }),
  createChat: (characterId: string, title: string, scenario: Scenario, greeting: number | null) =>
    call<Chat>("create_chat", { characterId, title, scenario, greeting }),
  updateChat: (id: string, title: string, scenario: Scenario) =>
    call<void>("update_chat", { id, title, scenario }),
  deleteChat: (id: string) => call<void>("delete_chat", { id }),

  listMessages: (chatId: string) => call<Message[]>("list_messages", { chatId }),
  editMessage: (id: string, text: string) => call<Message>("edit_message", { id, text }),
  deleteMessage: (id: string) => call<void>("delete_message", { id }),
  rewindTo: (id: string) => call<void>("rewind_to", { id }),
  branchChat: (messageId: string) => call<Chat>("branch_chat", { messageId }),
  setActiveVariant: (id: string, active: number) =>
    call<Message>("set_active_variant", { id, active }),

  sendMessage: (chatId: string, text: string, role: Role, cb: StreamCb) =>
    call<Message>("send_message", { chatId, text, role, channel: channel(cb) }),
  regenerate: (messageId: string, cb: StreamCb) =>
    call<Message>("regenerate", { messageId, channel: channel(cb) }),
  previewReply: (character: Character, history: Message[], cb: StreamCb) =>
    call<string>("preview_reply", { character, history, channel: channel(cb) }),
  stopGeneration: () => call<void>("stop_generation"),
  suggestReplies: (chatId: string) => call<string[]>("suggest_replies", { chatId }),

  listMemories: (characterId: string) => call<Memory[]>("list_memories", { characterId }),
  addMemory: (characterId: string, text: string, pinned: boolean) =>
    call<Memory>("add_memory", { characterId, text, pinned }),
  updateMemory: (id: string, text: string, pinned: boolean) =>
    call<void>("update_memory", { id, text, pinned }),
  deleteMemory: (id: string) => call<void>("delete_memory", { id }),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}
