# Releasing Ember

Installed copies of Ember update themselves from GitHub releases (Settings → Updates → Check for updates).
A release is built by `.github/workflows/release.yml` whenever a tag like `v0.3.0` is pushed.

## One-time setup

1. **Updater signing key.** Installed apps only accept updates signed with the key whose public half is in
   `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). Store the private key as repo secrets:

   ```sh
   ./scripts/set-release-secrets.sh path/to/ember-updater.key
   ```

   Keep the key in a password manager. If it is lost, existing installs can't update anymore and need a manual reinstall
   from the releases page.

2. **macOS signing (optional).** With these secrets set, the macOS build is signed with the Developer ID and notarized,
   exactly like Anvil. Without them it is unsigned and macOS asks once on first open (right-click → Open).

   | Secret | Value |
   |---|---|
   | `APPLE_CERTIFICATE` | the Developer ID Application `.p12`, base64 |
   | `APPLE_CERTIFICATE_PASSWORD` | its export password |
   | `APPLE_SIGNING_IDENTITY` | `Developer ID Application: Luciano Adonis (HD6UHW644B)` |
   | `APPLE_API_ISSUER` | App Store Connect issuer id |
   | `APPLE_API_KEY` | App Store Connect key id |
   | `APPLE_API_PRIVATE_KEY` | contents of the `AuthKey_….p8` file |

   The same files Anvil uses work here (on the Mac, `~/Dev/anvil-apple-signing`).

3. **Windows signing** is not set up yet; Windows shows a SmartScreen prompt on first install. Once the SignPath
   application for Anvil is approved, the same can be added for Ember.

## Making a release

1. Bump the version in `package.json`, `Cargo.toml` (`[workspace.package]`) and `src-tauri/tauri.conf.json`.
2. Add a section to `CHANGELOG.md`.
3. Commit, then tag and push:

   ```sh
   git tag v0.3.0
   git push origin v0.3.0
   ```

4. The workflow builds macOS (universal), Windows and Linux installers, publishes the release, and uploads
   `latest.json`. Tags with a hyphen (`v0.4.0-beta.1`) are published as pre-releases; the updater only follows the
   latest full release.

Installed copies see the new version the next time someone presses **Check for updates**. Data (characters, chats,
vault) is untouched by an update.
