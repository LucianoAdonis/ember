# Changelog

## Unreleased

- **Ready-made characters:** twelve archetypes to start from, with a short form to change the name, age, pronouns,
  relationship and main sliders before chatting. Everything stays editable in the studio.
- **Memory:** she finds the exact moment you're asking about, even hundreds of messages back, and quotes it to
  herself with its date. Memories that have nothing to do with the conversation stay out of the way.
- **Context:** the character, story, memories and recent chat each get a share, so nothing crowds out the rest.
  Prompts mostly stay the same from one reply to the next, which lets local engines answer sooner in long chats.
- **Right size:** Ember asks the engine how much context the model was loaded with, and says so when it's less than
  the studio setting. Before, the engine cut the prompt without a word.
- **See it:** a panel in the chat shows what went into the latest reply. The studio has a choice between more recent
  chat and more memories.
- **Safer:** corrected facts move to "No longer true" instead of being overwritten; pinned memories are never changed
  for you; rewinding a chat undoes what was learned from it; branches keep the story so far.
- **What she notes:** small local models keep to what you said about yourself, instead of also noting her own lines.

## 0.3.0

- **Updates:** Settings → Updates checks GitHub for a new signed release and installs it.
- **Replies:** the character no longer writes your lines; cut-off replies get a Continue button; emoji and
  errors that arrive mid-reply are handled; plain-language errors with Try again; Esc stops a reply.
- **Local models:** Qwen, Mistral and Gemma tunes with strict chat templates work; more reasoning tags are hidden.
- **Memory:** recall by meaning instead of filler words, with synonyms and other languages; memories are dated;
  she corrects old facts instead of piling up contradictions; affection and trust move more gradually.
- **Time:** she knows today's date and how long you were away, even inside a scene.
- **Cards:** lorebooks, macros, depth prompts and post-history instructions survive import; card personalities are no
  longer overridden by Ember's defaults; imports never overwrite an existing character.
- **Create and refine with AI:** reads messy model output and only changes what you asked for.
- **Adults only:** every field is checked on save, import, preview and AI creation, in several languages.
- **Vault:** changing the passphrase is crash-safe.
- **Training export:** uses the reply you liked, without your profile; saved as `train.jsonl`.
- **Chat:** fast with thousands of messages; reading history isn't interrupted by new replies; memories panel opens
  as a drawer on small windows.

## 0.2.0

- Passphrase vault, defaults for new companions, custom sliders, lore, consistency settings.
- Create a companion from a description and refine it with AI; ratings-based style learning and dataset export.
- Chat summaries and memory categories; Claude API, Amazon Bedrock and OpenAI-compatible cloud engines.

## 0.1.0

- Character studio, chat with swipes, branches and rewinds, memories, Character Card import/export, local engines.
