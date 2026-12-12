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

## Known limits of the proof

- Chat formatting uses llama.cpp's built-in template list, not full Jinja. Models with an
  unknown template fall back to chatml and the app says so.
- One chat, kept in memory only. No characters, vault, downloads or fit check yet; those
  are phases 2 and 3.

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

`.github/workflows/ios.yml` compiles the app unsigned on every pull request and push
to `main` that touches `ios/`, on GitHub's macOS runner (Xcode 26.6, the newest it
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
the same morning.
