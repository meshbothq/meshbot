#!/usr/bin/env node
// Runs the native MeshBot binary for this Mac (shipped in @meshbothq/cli-darwin-arm64 / -x64).
// `npx @meshbothq/cli` with no arguments sets MeshBot up (`meshbot init`).
"use strict";
const { spawnSync } = require("node:child_process");

if (process.platform !== "darwin") {
  console.error("MeshBot CLI installer currently targets macOS; see https://meshbot.dev for Linux/Docker.");
  process.exit(1);
}
const arch = process.arch === "arm64" ? "arm64" : process.arch === "x64" ? "x64" : null;
if (!arch) {
  console.error(`MeshBot doesn't have a build for ${process.arch} Macs.`);
  process.exit(1);
}
let bin;
try {
  bin = require.resolve(`@meshbothq/cli-darwin-${arch}/bin/meshbot`);
} catch {
  console.error(`The MeshBot binary for ${arch} Macs is missing. Reinstall with: npm install -g @meshbothq/cli`);
  process.exit(1);
}
let args = process.argv.slice(2);
if (args.length === 0 && process.env.npm_command === "exec") args = ["init"];
const r = spawnSync(bin, args, { stdio: "inherit" });
if (r.error) {
  console.error(r.error.message);
  process.exit(1);
}
process.exit(r.status ?? 1);
