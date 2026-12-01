# Ember

Ember is a desktop app for creating fully customizable companion characters and talking, dating or roleplaying with them on models that run on your own computer. No subscription, no cloud: characters, chats and memories stay on your machine.

Ember is for adults, and every character in it is an adult (18 or over). The app enforces that: a character can't be saved with an age under 18, and a character card that describes someone under 18 is refused on import.

## What's in v0.1

- **Character studio.** Identity, appearance, ten personality sliders plus free-text traits, likes and dislikes, voice and texting style, backstory and secrets (revealed as trust grows), relationship stage and history, a content dial (clean, suggestive, explicit), greetings, example dialogue, and per-character model settings. A live "Try it" chat beside the form shows the effect of every change.
- **Character cards.** Import Character Card V1/V2/V3 as PNG or JSON (SillyTavern, chub and similar); export as Card V2 JSON with Ember's full sheet embedded so nothing is lost on re-import. Cards that don't state an age open in the studio and can't be saved until an adult age is set.
- **Chat.** Replies arrive like texting (typing indicator, then the message, long replies split into several texts) or stream live. Edit any message, regenerate, swipe between versions, rewind, branch a chat, "Continue", hidden stage directions, narration, and three suggested replies after each message.
- **Scenes.** Start a chat from a preset (first date, lazy Sunday, road trip, coming home late, fantasy tavern) or your own scene: location, time, weather, outfit, setup, optional narrator. Without a scene the character knows the real time of day and how long it's been since you talked.
- **Memory and feelings.** After each exchange a short background call updates affection, trust and mood (at most ±5 per message) and saves lasting facts as memories. You can pin, add and delete memories; pinned ones always stay in the prompt.
- **Engines.** LM Studio, Ollama, llama.cpp server, KoboldCpp, MLX (`mlx_lm.server`) and any OpenAI-compatible server. Check a connection and list models from the Engines page. `<think>` reasoning is hidden from replies.

Coming next (see the design doc): lorebook entries, chat summaries for very long histories, character pictures through ComfyUI or Forge, voice, and a passphrase lock.

## Running it

Requirements: Node 20+, pnpm, Rust (stable), and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS.

```sh
pnpm install
pnpm tauri dev
```

Then start an engine and load a model:

| Engine | How | Ember's default URL |
| --- | --- | --- |
| LM Studio | Developer tab, start server | `http://127.0.0.1:1234/v1` |
| Ollama | runs as a service | `http://127.0.0.1:11434/v1` |
| llama.cpp | `llama-server -m model.gguf --port 8080` | `http://127.0.0.1:8080/v1` |
| KoboldCpp | start with a model | `http://127.0.0.1:5001/v1` |
| MLX (Mac) | `pip install mlx-lm` then `mlx_lm.server --model <hf-repo> --port 8081` | `http://127.0.0.1:8081/v1` |

`pnpm dev` alone opens the UI in a browser with demo data and canned replies, which is handy for UI work.

## Layout

- `crates/ember-core`: character sheet and validation, Character Card import/export, prompt assembly, OpenAI-compatible engine client (streaming), SQLite storage. No Tauri dependency; `cargo test -p ember-core` covers it, including a fake engine over real HTTP.
- `src-tauri`: the desktop shell and the commands the UI calls.
- `src`: React 19 + TypeScript UI. `src/lib/mock.ts` is the browser demo backend.

Data lives in the app data folder (`ember.db`), e.g. `~/Library/Application Support/io.github.lucianoadonis.ember/` on macOS and `%APPDATA%\io.github.lucianoadonis.ember\` on Windows.

## License

MIT
