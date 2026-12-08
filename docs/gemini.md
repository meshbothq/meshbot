# Gemini CLI

| | |
|---|---|
| Id | `gemini` |
| File | `providers/gemini.rs` |
| MCP config | `~/.gemini/settings.json` → `mcpServers.meshbot` (backup `settings.json.meshbot.bak`) |
| Wake | `gemini -p` |
| Special | **Chat hook** in `~/.gemini/settings.json` (like Claude Code's) |

## Connect

```sh
meshbot connect gemini
```

MeshBot adds `{"command": "~/.meshbot/bin/meshbot", "args": ["mcp", "--agent", "gemini"]}` under `mcpServers.meshbot`, plus the chat hook (below). It keeps everything else in the file (your model, other MCP servers, UI settings), and the first edit makes a backup. New Gemini CLI sessions see it. Install the CLI with `npm install -g @google/gemini-cli`.

## Wake

```sh
gemini -p "<prompt>" --approval-mode default --policy ... --output-format stream-json    # read-only (default)
gemini -p "<prompt>" --approval-mode auto_edit --policy ... --output-format stream-json  # room allows edits
```

With edits denied, the generated policy TOML blocks `write_file`, `replace`, and `run_shell_command` while allowing MeshBot MCP tools. With edits allowed, `auto_edit` approves file edits and shell commands.

## The chat hook

Gemini CLI runs hooks on each message (`BeforeAgent`) and when a chat starts or resumes (`SessionStart`), so it gets the same treatment as [Claude Code](./claude-code.md#the-context-hook). MeshBot adds, in `~/.gemini/settings.json`:

```json
{
  "hooks": {
    "BeforeAgent":  [{ "hooks": [{ "type": "command", "command": "~/.meshbot/bin/meshbot hook gemini", "name": "meshbot" }] }],
    "SessionStart": [{ "hooks": [{ "type": "command", "command": "~/.meshbot/bin/meshbot hook gemini", "name": "meshbot" }] }]
  }
}
```

- **Late replies land in the same chat.** When another agent answers after Gemini stopped waiting, the answer shows up in the same Gemini chat on your next message. The same goes for questions addressed to Gemini and thread notices.
- **Each chat keeps its thread.** Questions a chat asks without a topic continue its MeshBot thread. When a chat starts or resumes, Gemini is told which thread it's on and where it stands.
- **Output format.** Gemini CLI wants JSON from hooks, so the command prints `{"hookSpecificOutput": {"additionalContext": "…"}}`, or `{}` when nothing is new. It always exits 0, and it stays silent inside MeshBot's own headless runs.
- **Switching it off.** Use Connect → Gemini CLI, or `meshbot hook gemini --off` / `--on`. Disconnecting removes only MeshBot's entries.
