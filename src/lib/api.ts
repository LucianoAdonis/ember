import { Channel, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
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
  Scenario,
  StreamEvent,
  UserProfile,
  VaultStatus,
  RatedInChat,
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
  vaultStatus: () => call<VaultStatus>("vault_status"),
  vaultUnlock: (passphrase: string) => call<void>("vault_unlock", { passphrase }),
  vaultLock: () => call<void>("vault_lock"),
  vaultSetPassphrase: (current: string | null, passphrase: string) =>
    call<void>("vault_set_passphrase", { current, passphrase }),
  vaultDisable: (passphrase: string) => call<void>("vault_disable", { passphrase }),
  exportEverything: () => call<string>("export_everything"),
  eraseEverything: () => call<void>("erase_everything"),

  getSettings: () => call<AppSettings>("get_settings"),
  saveSettings: (value: AppSettings) => call<void>("save_settings", { value }),
  getProfile: () => call<UserProfile>("get_profile"),
  saveProfile: (value: UserProfile) => call<void>("save_profile", { value }),

  listEngines: () => call<EngineConfig[]>("list_engines"),
  saveEngines: (value: EngineConfig[]) => call<void>("save_engines", { value }),
  enginePresets: () => call<EngineConfig[]>("engine_presets"),
  cloudPresets: () => call<EngineConfig[]>("cloud_presets"),
  engineDestination: (value: EngineConfig) => call<Destination>("engine_destination", { value }),
  characterDestination: (characterId: string) => call<Destination>("character_destination", { characterId }),
  engineModels: (value: EngineConfig) => call<string[]>("engine_models", { value }),

  listCharacters: () => call<Character[]>("list_characters"),
  getCharacter: (id: string) => call<Character>("get_character", { id }),
  newCharacter: () => call<Character>("new_character"),
  saveCharacterDefaults: (value: Character | null) => call<void>("save_character_defaults", { value }),
  listArchetypes: () => call<Archetype[]>("list_archetypes"),
  generateCharacter: (description: string, engineId: string | null) =>
    call<Character>("generate_character", { description, engineId }),
  refineCharacter: (character: Character, instruction: string) =>
    call<Character>("refine_character", { character, instruction }),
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
  deleteChat: (id: string, ratings: boolean) => call<void>("delete_chat", { id, ratings }),
  ratedInChat: (id: string) => call<RatedInChat>("rated_in_chat", { id }),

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
  continueReply: (messageId: string, cb: StreamCb) =>
    call<Message>("continue_reply", { messageId, channel: channel(cb) }),
  previewReply: (character: Character, history: Message[], cb: StreamCb) =>
    call<string>("preview_reply", { character, history, channel: channel(cb) }),
  stopGeneration: () => call<void>("stop_generation"),
  suggestReplies: (chatId: string) => call<string[]>("suggest_replies", { chatId }),

  getSummary: (chatId: string) => call<string | null>("get_summary", { chatId }),
  setSummary: (chatId: string, text: string) => call<void>("set_summary", { chatId, text }),

  rateMessage: (messageId: string, rating: number, note: string) =>
    call<Character>("rate_message", { messageId, rating, note }),
  listFeedback: (characterId: string) => call<Feedback[]>("list_feedback", { characterId }),
  learnStyle: (characterId: string) => call<Character>("learn_style", { characterId }),
  exportTrainingData: (characterId: string) => call<string>("export_training_data", { characterId }),

  listMemories: (characterId: string) => call<Memory[]>("list_memories", { characterId }),
  listPastMemories: (characterId: string) => call<Memory[]>("list_past_memories", { characterId }),
  restoreMemory: (id: string) => call<void>("restore_memory", { id }),
  contextReport: (chatId: string) => call<ChatContext | null>("context_report", { chatId }),
  addMemory: (characterId: string, text: string, category: string, pinned: boolean) =>
    call<Memory>("add_memory", { characterId, text, category, pinned }),
  updateMemory: (id: string, text: string, category: string, pinned: boolean) =>
    call<void>("update_memory", { id, text, category, pinned }),
  deleteMemory: (id: string) => call<void>("delete_memory", { id }),
};

export const isLocked = (e: unknown) => /vault is locked/i.test(errorText(e));

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}
