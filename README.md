# Ember

Ember is a desktop app for creating fully customizable companion characters and talking, dating or roleplaying with them on models that run on your own computer. No subscription, no account: characters, chats and memories are kept on your machine, and messages leave it only if you connect an engine that runs elsewhere.

Ember is for adults, and every character in it is an adult (18 or over). The app enforces that: a character can't be saved with an age under 18, and a character card that describes someone under 18 is refused on import.

## What's in it

- **Create with AI.** Describe a companion in a few sentences and the model writes the whole sheet: sliders, backstory, voice, greetings, example dialogue and lore. Then refine any part in plain words ("make her more playful and a little jealous") from the bar at the top of the studio, with undo.
- **Ready-made characters.** Twelve archetypes, from the sweetheart to the loyal knight. Change the name, pronouns, relationship and a few sliders and start chatting, or open the full sheet in the studio.
- **Character studio.** Identity, species and world, appearance, 16 personality sliders plus your own custom sliders, traits, likes and dislikes, voice and texting style, backstory and secrets (revealed as trust grows), relationship stage and history, a content dial (clean, suggestive, explicit), greetings, example dialogue, lore and per-character model settings. A live "Try it" chat beside the form shows the effect of every change. "Use as defaults" makes any character the starting point for new ones.
- **Consistency and memory.** After each exchange a short background call updates affection, trust and mood (at most ±4 per message) and saves lasting facts as categorized memories. Each reply gets the pinned memories plus the ones related to what you're talking about, and quotes from earlier in the chat that the model can no longer see. Old messages that don't fit are folded into a running "story so far" summary, readable and editable in the chat. A fact that changes is kept under "No longer true" and can be restored; rewinding a chat also undoes what was learned from it. "What … had in mind" beside the chat shows what went into the latest reply and where the context went. Ember asks LM Studio, Ollama, llama.cpp and KoboldCpp how much context the model was really loaded with and never plans for more. Lore entries are pulled in by keyword. A reminder of who the character is (plus your own note) is repeated right before every reply, which keeps small models in character.
- **Training.** Rate replies 👍 or 👎 with a note. "Learn from ratings" turns that into style rules the character follows, and liked replies become voice examples. "Export training data" writes liked conversations as a JSONL chat dataset for LoRA fine-tuning with mlx-lm, Unsloth or Axolotl.
- **Vault.** Optional passphrase. Characters, chats, memories, summaries, ratings, your profile and engine API keys are encrypted on disk (Argon2id key derivation, XChaCha20-Poly1305); Ember asks for the passphrase on every start and can be locked from the sidebar. There is no recovery if it's forgotten.
- **Character cards.** Import Character Card V1/V2/V3 as PNG or JSON (SillyTavern, chub and similar); export as Card V2 JSON with Ember's full sheet embedded (without your private training data). Cards that don't state an age open in the studio and can't be saved until an adult age is set.
- **Chat.** Replies arrive like texting (typing indicator, then the message, long replies split into several texts) or stream live. Edit any message, regenerate, swipe between versions, rewind, branch, "Continue", hidden stage directions, narration, and three suggested replies after each message. Scene presets or your own scene; without one the character knows the real time of day and how long it's been.
- **Engines.** Local: LM Studio, Ollama, llama.cpp server, KoboldCpp, MLX (`mlx_lm.server`) and any OpenAI-compatible server. Cloud, with your own key: Claude API (default Claude Opus 5.5), Claude in Amazon Bedrock (Bedrock API key), and any hosted OpenAI-compatible API such as OpenRouter or OpenAI. Each character can use a different engine and model. Cloud engines send that character's conversation to the provider and follow its usage rules.

Coming next: character pictures through ComfyUI or Forge, voice, auto-lock after idle.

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

On Windows, `pnpm build:test-windows` builds an installer for "Ember Test", which installs next to Ember with its own data.

`pnpm dev` alone opens the UI in a browser with demo data and canned replies, which is handy for UI work.

## Layout

- `crates/ember-core`: character sheet and validation, Character Card import/export, prompt assembly, context budget (`context.rs`), recall (`recall.rs`), OpenAI-compatible engine client (streaming), SQLite storage. No Tauri dependency; `cargo test -p ember-core` covers it, including a fake engine over real HTTP. `examples/memory_eval.rs` measures recall and prompt reuse on the LoCoMo benchmark.
- `src-tauri`: the desktop shell and the commands the UI calls.
- `src`: React 19 + TypeScript UI. `src/lib/mock.ts` is the browser demo backend.

Data lives in the app data folder (`ember.db`), e.g. `~/Library/Application Support/io.github.lucianoadonis.ember/` on macOS and `%APPDATA%\io.github.lucianoadonis.ember\` on Windows.

## License

MIT

## Updates and releases

Installed copies update themselves from GitHub releases (Settings → Updates). See [docs/RELEASING.md](docs/RELEASING.md)
for how a release is made.
