#!/usr/bin/env bash
# Sets the GitHub Actions secret Ember's release workflow needs. Run once, with the
# GitHub CLI signed in (gh auth login):
#
#   ./scripts/set-release-secrets.sh path/to/ember-updater.key
#
# macOS signing is optional and uses the same Developer ID as Anvil; see docs/RELEASING.md.
set -euo pipefail
REPO="LucianoAdonis/ember"
# The key has no password, so no password secret is needed (the workflow treats a missing one as blank).
KEY="${1:?Pass the path to ember-updater.key}"

gh secret set TAURI_SIGNING_PRIVATE_KEY --repo "$REPO" < "$KEY"
echo "Updater signing key set on $REPO."
echo "Keep a copy of the key in your password manager, then delete the shared copy."
