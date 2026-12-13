#!/bin/bash
# Downloads the llama.cpp xcframework pinned in LlamaBinary/Package.swift, checks it
# against the same checksum SwiftPM would, and unzips it next to Package.swift.
# Then build with LLAMA_XCFRAMEWORK_LOCAL=1 in the environment.
set -euo pipefail
cd "$(dirname "$0")/../LlamaBinary"
url=$(sed -n -E 's/^let url = "(.*)"/\1/p' Package.swift)
sum=$(sed -n -E 's/^let checksum = "(.*)"/\1/p' Package.swift)
[ -d llama.xcframework ] && [ "$(cat llama.xcframework/.checksum 2>/dev/null)" = "$sum" ] && { echo "llama.xcframework is current"; exit 0; }
tmp=$(mktemp -d)
curl -sSfL --retry 3 -o "$tmp/llama.zip" "$url"
echo "$sum  $tmp/llama.zip" | shasum -a 256 -c -
rm -rf llama.xcframework
unzip -q "$tmp/llama.zip" -d "$tmp/x"
found=$(find "$tmp/x" -maxdepth 3 -name '*.xcframework' -type d | head -1)
[ -n "$found" ] || { echo "no xcframework in $url" >&2; exit 1; }
mv "$found" llama.xcframework
echo "$sum" > llama.xcframework/.checksum
rm -rf "$tmp"
echo "llama.xcframework ready"
