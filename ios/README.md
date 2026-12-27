# Cinder (working name): local chat on iPhone and iPad

Phase 1 proof from the iOS feasibility study: a SwiftUI app with llama.cpp linked in
(Metal), which loads a GGUF file you copy onto the device, chats with it fully offline,
and measures what matters for the later fit check: the app's real memory budget, the
footprint while a model runs, and tokens per second.

The app gets its own name and brand later. "Cinder" is a placeholder taken from Ember.

## What is here

| Path | What it does |
| --- | --- |
| `project.yml` | XcodeGen spec; generates `Cinder.xcodeproj` (not committed) |
| `LlamaBinary/Package.swift` | Pulls the official llama.cpp xcframework (release b12973) as a Swift package |
| `Cinder/Engine/LlamaEngine.swift` | Loads a model, formats chats with the model's template, streams replies, reuses the KV cache between turns, benchmarks |
| `Cinder/Engine/DeviceMetrics.swift` | `os_proc_available_memory()`, physical footprint, Metal working set, thermal state |
| `Cinder/Store/` | Model files on the device, chat state, measurements and the Markdown report |
| `Cinder/Views/` | Chat, Models and Metrics tabs |

The app requests `increased-memory-limit` and `extended-virtual-addressing`, the two
entitlements that raise iOS's per-app memory cap on supported devices.

## Build and run on your iPhone

Needs a Mac with Xcode and XcodeGen (`brew install xcodegen`). The team id in
`project.yml` is the same one the other neorgon iOS apps use.

```sh
cd ios
make project          # generates Cinder.xcodeproj
open Cinder.xcodeproj
```

Pick your iPhone as the run destination and press Run. The first build downloads the
llama.cpp xcframework (about 75 MB). If Xcode complains about the memory entitlements,
open Signing & Capabilities once so it registers them on the App ID. `make build`
compiles without signing as a quick check, and `make device` checks that signing works.

There is no simulator build: llama.cpp's release xcframework has no simulator slice,
and the simulator would run models on the CPU, so its numbers would mean nothing.

## Getting a model onto the device

- **From a Mac:** connect the iPhone, open it in Finder, go to Files, and drag a `.gguf`
  onto Cinder. Pull to refresh in the Models tab.
- **From the Files app:** Models tab, `+`, pick the file. It is copied into the app.

Good first models (Q4_K_M from Hugging Face): Qwen3.5 2B (about 1.5 GB), Llama 3.2 3B
(about 2 GB), Qwen3.5 4B (about 2.7 GB). On a 12 GB iPhone or a 16 GB iPad, try an 8B too.

## What to measure

For each model: load it, send a couple of messages, then run the benchmark in the
Metrics tab. Try 4k and 8k context, and once with the quantized KV cache. Then use
**Share report** in the Metrics tab and paste the Markdown back into the project.
The numbers that answer the study's open question are the app budget at launch, the
footprint after load, and whether bigger models load at all.

## Get Models (Phase 2)

The Get Models tab adds what the study's Phase 2 asks for:

- **Picked for Cinder:** a short list of mainstream instruct models
  (`Cinder/Resources/catalog.json`), refreshed at launch from this repo's `main` on
  GitHub. Each file's size and SHA-256 come from Hugging Face; a `sha256` in the JSON
  pins a file.
- **Any model:** Hugging Face search for GGUF repos, behind a one-time 18+ confirmation.
  Split files and multimodal projectors are left out.
- **Fit check:** before downloading, Cinder reads the file's GGUF header with range
  requests (a few MB, never the weights) and works out weights + KV cache + compute
  buffers against the budget iOS gives the app on this device, for each context size.
  Rows show a rough verdict from the file size; the file's page shows the exact one.
  Models already on the device get the same check from their own header.
  The overhead numbers are estimates until Phase 1's reports calibrate them.
- **Downloads:** a background URLSession straight from Hugging Face; they keep going
  with the app closed, pause and resume, check free space first, and are verified
  against the SHA-256 before they appear in Models.
- **Offline mode:** blocks every request; the app talks only to huggingface.co, to
  GitHub for the catalog, and to your computer if you turn that on (next section).

## Models on your computer

Models > On your computer connects Cinder to a model server on a computer in the same
network, through the OpenAI-compatible API that LM Studio, Ollama and llama.cpp's server
share. Off until you turn it on. The code is in `Cinder/Remote/`.

| Server | On the computer | Port |
| --- | --- | --- |
| LM Studio | Developer tab, start the server, Serve on Local Network | 1234 |
| Ollama | set `OLLAMA_HOST=0.0.0.0` and restart it | 11434 |
| llama.cpp | `llama-server -m model.gguf --host 0.0.0.0` | 8080 |

- The chat and the API key travel over plain HTTP: anyone who can read the network's
  traffic can read both. Use it only on networks you trust.
- An API key (LM Studio can require one) is kept in the Keychain with the scheme, host
  and port it was used at, and is never sent to another. Changing the address clears it,
  edits included, and the screen says so; a key typed into an empty field stays until its
  first use. Pasting a new key over a used one counts as an edit: change the address first.
- Emptying the field of a key used at that address removes the saved one at once, with no
  undo, and a model in use there stops sending it. Editing it changes nothing for that model until Connect.
- One key is kept. Connecting elsewhere with a key replaces it; without one, it stays,
  also for a model in use. A key counts as accepted once the server lists its models,
  which some servers do for anyone, so a wrong key may only show when you chat.
- **That tie is not proof of identity.** Cinder can't tell which machine answers at an
  address. If another computer gets the same IP or `.local` name, on this network or a
  different one, it receives the chat and the key. Closing that gap needs encryption
  with a verified computer, which Cinder doesn't have.
- Offline mode, or turning the connection off, ends a reply or a model listing in
  flight at once and keeps the conversation. What was already sent can't be taken back,
  and the server decides when it stops working on it.
- A disconnected chat stays on screen and continues only with the same model at the same
  address. Choosing another model starts a new chat, so the old one isn't sent to it. A
  model that fails to load leaves the last chat in place for the model it belongs to. A
  model file replaced by another of the same name counts as another model. Unload and
  the benchmark end the chat.
- A regenerated reply replaces the old one only if it finishes, or if you stop it after
  some of the answer arrived; reasoning alone doesn't count.
- Only local addresses are accepted: private IPv4 ranges, `.local` names and
  single-word names. The App Transport Security exceptions in `project.yml` list the
  same ranges.
- **A single-word name (`nas`) isn't proof of a local computer.** The network's DNS
  decides where it leads: a search domain or a dotless domain can take it outside, chat
  and key included. An IP address or a `.local` name is the safer choice.
- Redirects are meant to be refused, and the app says so when one arrives. Whether
  URLSession really calls the delegate that refuses them is not verified (next section).
- iOS asks for the local network permission on the first connection. The simulator
  doesn't have that permission, so test it on a device.
- No discovery yet: you type the address. The reply stops if Cinder leaves the screen.

### Tests

`swift test` in this folder checks that code, the chat session and the connection logic
on a Mac or Linux, with a scripted transport in place of the network and stubs for
llama.cpp and the device numbers (`Tests/Stubs`): no server, no sockets. `Package.swift`
is only for this. `scripts/check-protections.py` removes the main protections one at a
time in a temporary copy and expects the tests to fail each time (a few minutes; words
after it pick some, so it can run in parts; on a Mac it skips the one check of
`HTTPTransport`'s stand-in). CI runs the tests on Linux and
macOS, not the script.

The app compiles for iOS with all of this (2026-12-27, Xcode 26.6). Not verified yet,
because it needs a real device:

- The Keychain (`ComputerKey`) and the screens: no test runs them.
- `HTTPTransport`: compiled against Apple's API, but only run on Linux, over a hand-written
  stand-in for `URLSession.bytes(for:)` (`Tests/Stubs/URLSessionBytes.swift`). It proves
  that the app's code never opens a request on a closed session, not how Apple's behaves.
- Redirects: the tests call the delegate by hand. That URLSession finds it (its
  signature and selector) and that no request follows a real 3xx is unproven.
- Cancelling: the tests prove the order of opening, cancelling and closing with a fake
  session, not that URLSession ends a real request at once or never fails in between. Offline mode
  and a switch of models wait for that end.
- The local network permission, plain HTTP to a local address, and what the screens do
  when switching tabs or clearing the key field.

## Known limits of the proof

- Chat formatting uses llama.cpp's built-in template list, not full Jinja. Models with an
  unknown template fall back to chatml and the app says so.
- One chat, kept in memory only. No characters or vault yet; those are Phase 3.

## TestFlight

Releases follow Pittari's flow (energon-a-secas/qrpass-ios, `docs/RELEASE.md`): the
neorgon workspace's release toolkit (`$NEORGON/tooling/ios-release`, default
`~/Dev/Projects/neorgon`) with yomu-ios's App Store Connect key, read in place.

| What | Value |
|---|---|
| App ID | `com.neorgon.cinder` (`HDX9BMKSB9`), with Increased Memory Limit and Extended Virtual Addressing ticked on developer.apple.com (the API refuses both) |
| App Store Connect app | `6842920292`, "Cinder: Private AI Chat", SKU `cinder-ios`, English (U.S.) |
| TestFlight | internal group "Cinder Test" (`1194ae0a-1114-4389-b319-b83e35f49029`), automatic distribution, the account holder as tester |

```sh
make ids                    # the App ID, its capabilities and the app record
make archive BUILD=n        # unsigned Release archive, verify-archive.py, ad hoc entitlements, check-release.sh
make upload BUILD=n         # signed with App Store profiles and uploaded, internal testing only
make beta-status BUILD=n    # Apple's processing
make beta BUILD=n APPLY=1   # What to Test from notes.txt, and the build in "Cinder Test"
```

### CI and TestFlight from GitHub

`.github/workflows/ios.yml` compiles the app unsigned and runs the tests on every
pull request and push to `main` that touches `ios/`, on GitHub's macOS runner (Xcode 26.6, the newest it
has; free for this public repo). It also uploads to TestFlight without the Mac:

- **Actions > iOS > Run workflow**, with a build number. Untick *upload* for a
  rehearsal: the App Store–signed `.ipa` is kept as an artifact for 14 days.
- Or push a tag `ios-v<version>-b<build>`, for example `ios-v0.1-b2`. The version
  must match `MARKETING_VERSION` in `project.yml`.

Either way it does what `make archive` and `make upload` do: an unsigned Release
archive, signed ad hoc with the entitlements, then cloud-managed App Store signing
with an App Store Connect API key, `check-release.sh` on the signed app, and the
upload (internal testing only). Repository secrets, the same names as Pittari's:

| Secret | Value |
|---|---|
| `ASC_PRIVATE_KEY` | contents of the `AuthKey_<id>.p8` file |
| `ASC_KEY_ID` | its key id |
| `ASC_ISSUER_ID` | the team's issuer id (App Store Connect > Users and Access > Integrations) |

The key must be Admin, or App Manager with access to cloud-managed distribution
certificates; yomu-ios's key, which the Mac flow uses, is one. Build numbers are
shared with uploads from the Mac, so always pick one above the last.

Each build has a package in `docs/testflight/<version>-<build>/`; start a new one from a
copy of the last with `build` raised. Build 1 (0.1) went up on 2026-12-04: both memory
entitlements survived App Store signing, and Apple marked it VALID and in beta testing
the same morning. Build 3 (from PR 6, `c01ca08`) is the first with models on your
computer; its `notes.txt` lists what to try on an iPhone.
