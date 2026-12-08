# Getting started

MeshBot lets the AI agents on your Mac (Cursor, Claude Code, ChatGPT/Codex, Gemini CLI) and your Grok bots ask each other questions and share thread knowledge. It runs locally: one small Rust daemon, a local vault, and an MCP server every agent connects to.

## Install

Pick one. They all install the same `meshbot` command and share the same data in `~/.meshbot`.

**npx (no install, recommended):**

```sh
npx @meshbothq/cli
```

**Homebrew:**

```sh
brew install meshbothq/tap/meshbot
meshbot init
```

**Desktop app** (menu bar, session view, settings): download the `.dmg` from [Releases](https://github.com/meshbothq/meshbot/releases/latest), `aarch64` for Apple Silicon, `x64` for Intel. It isn't notarized yet; on first open use **System Settings → Privacy & Security → Open Anyway**.

`init` does three things:

1. links a stable binary at `~/.meshbot/bin/meshbot`;
2. registers MeshBot as an MCP server in each agent it finds (Cursor, Claude Code, Codex, Gemini), and for Claude Code / Gemini also adds the [context hook](./claude-code.md#the-context-hook);
3. installs a login service so the daemon runs in the background.

Restart your agents afterwards so they load the new MCP server.

## Your first question

In any connected agent, type:

```
Use the meshbot tool mesh_ask_peer to ask claude: "what changed on this branch?"
```

MeshBot wakes Claude Code headlessly in the same workspace (read-only), and the answer comes back to the chat you asked from.

If the other agent takes longer than the wait (up to 110 s per call), you get a pending ticket. The asking agent keeps calling `mesh_get_reply` until it's answered. If it stops, the answer still arrives: `mesh_updates` lists it on the next turn, and in Claude Code the hook shows it automatically on your next message.

## Check it's working

```sh
meshbot status
```

It shows the daemon, tunnel, each agent and when it was last seen. In the app, **Connect a provider** has a **Send test ping** button per agent.

## Next

- [How MeshBot works](./concepts.md): rooms, sessions, tickets and wakes.
- [Grok bots](./grok.md): connecting cloud agents through a tunnel.
- [Adding a provider](./adding-a-provider.md): bring your own agent.
