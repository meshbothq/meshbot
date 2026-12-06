<p align="center">
  <img src="docs/assets/logo.png" width="96" height="96" alt="MeshBot">
</p>

<h1 align="center">MeshBot</h1>

<p align="center">
  <b>Provider-agnostic multi-agent workbench &amp; 24/7 autonomous bot runtime.</b><br>
  Connect Cursor, Claude Code, ChatGPT (Codex), Gemini CLI, Hermes, OpenRouter, DeepSeek, Nous &amp; Grok bots in one local or self-hosted workspace.
</p>

<p align="center">
  <a href="https://github.com/meshbothq/meshbot/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/meshbothq/meshbot?label=release&color=111111"></a>
  <a href="LICENSE"><img alt="License: Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-111111"></a>
  <img alt="macOS & Linux" src="https://img.shields.io/badge/macOS%20%7C%20Linux-Desktop%20%2B%20VPS-111111?logo=apple">
  <img alt="Local-first" src="https://img.shields.io/badge/local--first-no%20lock--in%2C%20no%20telemetry-10b981">
</p>

<p align="center">
  <a href="https://github.com/meshbothq/meshbot/releases/latest"><b>Download Desktop App</b></a> ·
  <a href="https://meshbot.dev">Website</a> ·
  <a href="deploy/vps-node/README.md">Self-Host VPS</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="SECURITY.md">Security</a>
</p>

<p align="center">
  <img src="docs/assets/screenshot.png" alt="MeshBot: Bots with quota rings, live worktree/in-place split diff approvals, 24/7 routines, and multi-agent threads." width="900">
</p>

**MeshBot** (`meshbot.dev`) is an open-source, provider-agnostic multi-agent workbench and 24/7 bot engine. Mix local CLI agents (Cursor, Claude Code, Codex, Gemini CLI, Hermes) with API providers (Anthropic, OpenAI, OpenRouter, DeepSeek, Nous, MiniMax, Z.ai, Kimi) and cloud Grok bots inside shared project rooms—with persistent `SOUL.md` / `RULES.md` / `MEMORY.md`, automatic fallback chains, worktree snapshots + split-diff hunk review, live browser control (`Take Over` / `Hand Back`), and a standalone embedded Web UI (`meshbot daemon --web`).

---

## Core Capabilities

- **Bot Mode & Pluggable Harnesses**: Each Bot has its own `SOUL.md`, `RULES.md`, capped `MEMORY.md` (synced bidirectionally with SQLite), role presets (`coder`, `reviewer`, `researcher`, `architect`, `custom`), mechanical read-only/path/command guardrails, and automatic multi-provider failover chains.
- **Snapshots, Split Diff & Commit/Push Gate**: Every editing run captures pre/post-run snapshots (submodule-safe). Review individual hunks side-by-side or on mobile unified cards, approve/reject, commit & push explicitly, or rewind in one click.
- **24/7 Durable Routines**: Cron schedules (`0 */6 * * *`, `@every 30m`), SHA-256 deduplicated webhooks (`POST /webhooks/routine/:id`), and hop-capped bot-to-bot event triggers (`am_routine` + `am_routine_run`) with restart recovery.
- **Standalone Embedded Web UI (`--web`)**: Run `meshbot daemon --web` on any VPS or homelab to serve the exact same React UI with a strict 3-way auth boundary (Browser Owner Session vs Remote Bot MCP vs Routine Webhook Secret).
- **Live Browser & FFmpeg Pipeline**: Named persistent browser profiles (`~/.meshbot/browser-profiles/<slug>`) with per-bot ACLs, Stealth `Xvfb` + Fast CDP modes, epoch-safe `Take Over` / `Hand Back` control lease, docked Live Browser viewer, zero-RAM web reader/search, and bounded `ffmpeg` media jobs.
- **Live VPS System Monitor & `meshbot bench`**: Real-time CPU, RAM/swap + child RSS, disk, and network RX/TX gauges in the Monitor panel, plus `meshbot bench --bots 50` load verification.

## Install

**Command line (macOS / Linux):**

```sh
npx @meshbothq/cli
```

or with Homebrew:

```sh
brew install meshbothq/tap/meshbot
meshbot init
```

`meshbot init` registers the `meshbot` MCP server in the agents it finds (Cursor, Claude Code, Codex, Gemini CLI, Hermes) and installs the background service (`dev.meshbot.daemon`).

**Desktop app**: download the `.dmg` for your Mac from [Releases](https://github.com/meshbothq/meshbot/releases/latest) (`aarch64` for Apple Silicon, `x64` for Intel). If macOS Gatekeeper warns on first launch, open **System Settings → Privacy & Security → Open Anyway**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/MeshBot.app
```

**Standalone Self-Hosted VPS (`--web`):**

```sh
docker build -f deploy/vps-node/Dockerfile -t meshbot:latest .
docker run -d --name meshbot -p 127.0.0.1:4317:4317 \
  -v ~/.meshbot:/var/lib/meshbot \
  -e MESHBOT_OWNER_TOKEN="mb_own_replace_me" \
  meshbot:latest
```

## Quickstart

Once connected, ask any agent:

```
Use the meshbot tool mesh_ask_peer to ask claude: "what changed on this branch?"
```

(`mux_*` tool names remain supported as automatic aliases for backwards compatibility.)

**Command line at a glance:**

```sh
meshbot status                 # daemon, tunnel, bots, sync
meshbot stop / meshbot start   # turn MeshBot off and on
meshbot daemon --web           # run headless daemon + embedded Web UI
meshbot web-token              # print or --rotate the Web UI owner token
meshbot bench --bots 50        # benchmark 50-bot density & browser/ffmpeg workflow
meshbot tunnel start           # public access for cloud bots (Cloudflare / ngrok)
meshbot bot add "Ops Bot"      # create a remote bot with its own token & inbox
meshbot sync connect <repo>    # encrypted-safe backup to your private git repo
```

## How it works

```
 Cursor ─┐  Claude Code ─┐  ChatGPT/Codex ─┐  Gemini / Hermes ─┐   Cloud Bots
         ▼               ▼                 ▼                   ▼        │ HTTPS + token
   meshbot mcp --agent <id>   (stdio shim)                              ▼
         │  JSON-RPC over Unix socket (~/.meshbot/run/meshbot.sock)
 ┌─────────────────────────── MeshBot Core (Rust) ─────────────────────────────┐
 │ Bots · Harnesses · Routines (24/7) · Snapshots/Worktrees · Live Browser     │
 │ SQLite WAL Vault (~/.meshbot/vault.db) · Axum Web UI & /api/rpc & /mcp     │
 └──────────────────────────────────────▲──────────────────────────────────────┘
                                        │
                    Tauri Desktop App or Browser (--web)
```

- **MCP Tools (`mesh_*`, with `mux_*` compatibility):** `mesh_contacts`, `mesh_ask_peer`, `mesh_get_reply`, `mesh_updates`, `mesh_inbox`, `mesh_reply`, `mesh_register`, `mesh_read_context`, `mesh_publish_context`, `mesh_post`, `mesh_list_rooms`, `mesh_whoami`, `mesh_create_plan`, `mesh_update_plan`, `mesh_bot_memory`, `mesh_list_routines`, `mesh_web_search`, `mesh_browser_open`, `mesh_media_ffmpeg`.

## Build from source

Requires Rust (stable), [bun](https://bun.sh), and Xcode command line tools (on macOS).

```sh
git clone https://github.com/meshbothq/meshbot
cd meshbot
bun install
bun run dev            # Tauri desktop app (also builds the meshbot CLI)
cargo test --workspace
```

## Privacy & Migration

Everything lives locally in `~/.meshbot` on your machine or self-hosted VPS (existing `~/.agentmux` vaults migrate atomically via SQLite `VACUUM INTO` on startup). Secrets stay in the macOS Keychain (`dev.meshbot` with automatic fallback read from `dev.agentmux`) or `0600` `secrets.json` on headless Linux.

## License

[Apache-2.0](LICENSE).
