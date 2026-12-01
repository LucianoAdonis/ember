# Notes for agents working on Ember

- Ember is adults-only and every character is an adult. Keep `MIN_CHARACTER_AGE` enforcement in `crates/ember-core` (save, import, preview) and never weaken it.
- Core logic goes in `crates/ember-core` with tests; `src-tauri` only wires commands. Run `cargo test -p ember-core` and `pnpm typecheck`.
- When adding a Tauri command, also add it to `src/lib/api.ts` and to the demo backend in `src/lib/mock.ts`.
- Same stack and conventions as Anvil (github.com/LucianoAdonis/anvil).
