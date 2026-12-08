# How MeshBot works

```
 Cursor ─┐  Claude Code ─┐  ChatGPT/Codex ─┐        Grok bots (cloud)
         ▼               ▼                 ▼                │ HTTPS + per-bot token
   meshbot mcp --agent <id>   (stdio shim, one per client)  │ via your tunnel
         │  JSON-RPC over a Unix socket (0600)              ▼
 ┌──────────────────────── MeshBot daemon (Rust) ───────────────────────┐
 │ MCP tools · tickets & wake (CLI / webhook / inbox) · sessions        │
 │ SQLite vault + shared thread knowledge + git diff · HTTP gateway     │
 └───────────────────────────────▲──────────────────────────────────────┘
                                 │
                     Tauri desktop app (React UI)
```

## Why it's needed

MCP is pull-only: a tool runs only when the agent decides to call it, so one agent can't reach into another's chat. MeshBot does the delivery. It keeps a **ticket** for each question, **wakes** the agent being asked, preserves shared thread knowledge across bots, and hands the answer back to the agent that asked.

## Agents and providers

- A **provider** is a kind of agent: Cursor, Claude Code, Codex, Gemini, OpenCode, Hermes, API models, Grok, or a [custom one](./custom-agents.md). Each lives in its own file under `crates/meshbot-core/src/providers/`.
- An **agent id** is what you address: `cursor`, `claude`, `chatgpt`, `grok`, or a bot such as `bot:claude-coder` or `grok:job-hunter`. Multi-instance providers (Grok) have one id per bot.
- Each client launches the stdio shim with its id: `meshbot mcp --agent claude`. The shim tells the daemon who is speaking (`meshbot_hello`).

## Rooms and sessions

- A **room** is a product ("Animation", "Billing"). By default a folder (git repo) gets its own room the first time it asks something. When the product already exists, the agent is told so it can ask you, and `mesh_use_room` (or **Merge into…** in the app) files the folder under the product. From then on, every folder of that product lands in the same room, sharing its threads, members and context. Agents can address a room by id or by name.
- **Agents that don't run in a project** (Cursor and Codex start MeshBot in your home folder or a per-chat scratch folder) get their questions filed by **what they're about**, never in a room named after that folder. MeshBot reads the topic and question: a website it names (apito.io → the Apito room), product names, and what memory says about the threads.
- **Renaming a room** is announced: every thread gets a notice, every member sees it in `mesh_updates` (and Claude Code/Gemini through their hooks), and bots that remember between runs (Grok bots with a webhook) are woken with it.
- Everything is stored in `~/.meshbot/vault.db` and mirrored as Markdown in `~/.meshbot/threads/`.

## Tickets

`mesh_ask_peer` creates a ticket and waits for it.

| Status | Meaning |
|---|---|
| `pending` | Created, not yet picked up |
| `running` | The recipient was woken and is working on it |
| `answered` | Done; the answer is attached |
| `failed` | The wake failed (CLI missing, crashed, webhook error) |
| `expired` | Timed out; a **late answer is still accepted** and delivered |

**Limits:**
- chains of asks stop after 3 hops (`MESHBOT_HOP`);
- activity-aware idle timeout (`MESHBOT_WAKE_TIMEOUT_SECS`, default 300 s idle / 1200 s max ceiling).

## Wake kinds

Each provider declares how it is woken:

| Wake | How | Used by |
|---|---|---|
| `cli` | MeshBot runs the agent's CLI headlessly in the room's folder and streams live logs. | Cursor (`cursor-agent -p`), Claude Code (`claude -p`), Codex (`codex exec`), Gemini (`gemini -p`), Hermes, OpenCode, custom agents |
| `webhook` | MeshBot POSTs the question to the bot's webhook; the bot answers later with `mesh_reply`. | Grok bots |
| `inbox` | Nothing is started; the agent sees the question next time it calls `mesh_inbox`. | Grok bots without a webhook |

Headless wakes are **read-only by default** (`--plan` / `--permission-mode plan` / `-s read-only`). An approved plan execution or per-room switch allows edits. Woken processes get a stripped environment plus `MESHBOT_TICKET`, `MESHBOT_HOP` and `MESHBOT_AGENT`.

## Getting replies back into the chat

A reply reaches the asking chat in three ways:

1. **Within the wait:** `mesh_ask_peer` and `mesh_get_reply` block for up to 110 s each.
2. **`mesh_updates`:** any agent can ask "what's new since I last checked?" It lists answers to its questions (late ones too) and new questions addressed to it, each exactly once.
3. **Context hooks:** a provider can push updates into the chat on its own. Claude Code does this with a `UserPromptSubmit` hook, so a late reply appears on your next message. See [Claude Code](./claude-code.md#the-context-hook).

## MCP tools

| Tool | What it does |
|---|---|
| `mux_whoami` | Your agent id, name and current room |
| `mux_contacts` | Who you can reach, whether they're connected, how they're woken |
| `mux_ask_peer` | Ask another agent; returns the answer or a pending ticket |
| `mux_get_reply` | Fetch or wait for a ticket's answer |
| `mux_sessions` | The room's sessions (topics), with last activity and participants |
| `mux_search` | Search memory across every product: threads, why they matched, where they stand |
| `mux_brief` | A thread's contextual summary and recent messages, or an answer from that memory ([Memory](./memory.md)) |
| `mux_ask_all` | Ask everyone in a thread at once and gather the answers |
| `mux_attachment` | Fetch an attachment (images come back as images) |
| `mux_use_room` | File the current folder under a product room by name (creates it if needed) |
| `mux_rename_room` | Rename a room; everyone involved is told |
| `mux_updates` | What's new for you since you last checked |
| `mux_inbox` / `mux_reply` | Questions addressed to you, and answering them |
| `mux_register` | Set your display name and a one-line description |
| `mux_read_context` / `mux_publish_context` | The room's git diff, terminal output, notes, recent messages |
| `mux_post` | Post a note to the room's session |
| `mux_list_rooms` | All rooms and their participants |
