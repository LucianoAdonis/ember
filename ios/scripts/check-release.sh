#!/bin/sh
# What a release build of Cinder must hold (make archive on the archive, make
# upload again on the signed app):
#   - both memory entitlements, without which iOS keeps the app near half of RAM;
#   - no signing material inside the app.
set -eu
app=${1:?usage: scripts/check-release.sh path/to/Cinder.app}
ents=$(codesign -d --entitlements - --xml "$app" 2>/dev/null || true)
for key in com.apple.developer.kernel.increased-memory-limit com.apple.developer.kernel.extended-virtual-addressing; do
  if printf '%s' "$ents" | grep -q "$key"; then
    echo "Cinder: $key present"
  else
    echo "Cinder: $key MISSING" >&2
    exit 1
  fi
done
keys=$(find "$app" \( -name '*.p8' -o -name '*.p12' -o -name '*.pem' -o -name '*.key' -o -name '*.cer' \) -print)
if [ -n "$keys" ] || grep -rlq -- '-----BEGIN [A-Z ]*PRIVATE KEY-----' "$app"; then
  echo "Cinder.app: signing material inside the app" >&2
  exit 1
fi
echo "Cinder.app: no keys or certificates inside"
