# @meshbothq/cli

**Let your AI bots message and work together.** MeshBot is a provider-agnostic workbench and MCP bridge for Cursor, Claude Code, Codex (OpenAI), Gemini CLI, Hermes, and 24/7 cloud routines (`meshbot.dev`).

```sh
npx @meshbothq/cli
```

That connects the agents it finds on your Mac and runs MeshBot in the background at login. Then restart your agents and ask, for example in Cursor: *"Use the meshbot tool `mesh_ask_peer` to ask claude: 'what changed on this branch?'"*

```sh
npm install -g @meshbothq/cli   # or: brew install meshbothq/tap/meshbot
meshbot status                  # what's running
meshbot stop | start            # turn MeshBot off and on
meshbot daemon --web            # serve standalone Web UI
meshbot tunnel start            # public access for cloud bots
meshbot bot add "Ops Bot"       # each bot gets its own token and inbox
meshbot sync connect <repo>     # free backup to your own private git repo
```

Free and open source (Apache-2.0): https://github.com/meshbothq/meshbot · https://meshbot.dev
