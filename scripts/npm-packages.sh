#!/usr/bin/env bash
# Assemble the npm packages for one release:
#   scripts/npm-packages.sh <version> <arm64-binary> <x64-binary> <out-dir>
# Produces <out-dir>/cli-darwin-arm64, cli-darwin-x64 and cli, ready for `npm publish`.
set -euo pipefail
abs() { case "$1" in /*) echo "$1" ;; *) echo "$PWD/$1" ;; esac; }
V="$1"; ARM="$(abs "$2")"; X64="$(abs "$3")"; OUT="$(abs "$4")"
cd "$(dirname "$0")/.."
rm -rf "$OUT"; mkdir -p "$OUT"
REPO='{"type":"git","url":"git+https://github.com/meshbothq/meshbot.git"}'

for A in arm64 x64; do
  D="$OUT/cli-darwin-$A"; mkdir -p "$D/bin"
  SRC="$ARM"; [ "$A" = x64 ] && SRC="$X64"
  cp "$SRC" "$D/bin/meshbot"; chmod 755 "$D/bin/meshbot"
  cat > "$D/package.json" <<JSON
{
  "name": "@meshbothq/cli-darwin-$A",
  "version": "$V",
  "description": "MeshBot binary for $A Macs. Install @meshbothq/cli instead.",
  "os": ["darwin"],
  "cpu": ["$A"],
  "files": ["bin/meshbot"],
  "license": "Apache-2.0",
  "repository": $REPO,
  "homepage": "https://meshbot.dev"
}
JSON
  printf '# @meshbothq/cli-darwin-%s\n\nThe MeshBot binary for %s Macs, installed automatically by [@meshbothq/cli](https://www.npmjs.com/package/@meshbothq/cli).\n' "$A" "$A" > "$D/README.md"
done

D="$OUT/cli"; mkdir -p "$D/bin"
cp npm/cli/bin/meshbot.js "$D/bin/meshbot.js"; chmod 755 "$D/bin/meshbot.js"
cp npm/cli/README.md "$D/README.md"; cp LICENSE "$D/LICENSE"
cat > "$D/package.json" <<JSON
{
  "name": "@meshbothq/cli",
  "version": "$V",
  "description": "Provider-agnostic multi-agent workbench and 24/7 bot routines (macOS & Linux).",
  "bin": { "meshbot": "bin/meshbot.js" },
  "files": ["bin/meshbot.js", "README.md", "LICENSE"],
  "os": ["darwin"],
  "engines": { "node": ">=18" },
  "optionalDependencies": {
    "@meshbothq/cli-darwin-arm64": "$V",
    "@meshbothq/cli-darwin-x64": "$V"
  },
  "keywords": ["mcp", "model-context-protocol", "a2a", "agents", "cursor", "claude-code", "codex", "grok", "meshbot"],
  "license": "Apache-2.0",
  "repository": $REPO,
  "homepage": "https://meshbot.dev",
  "bugs": "https://github.com/meshbothq/meshbot/issues"
}
JSON
echo "npm packages for $V in $OUT"
