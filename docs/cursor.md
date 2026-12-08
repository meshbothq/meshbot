# Cursor

| | |
|---|---|
| Id | `cursor` |
| File | `providers/cursor.rs` |
| MCP config | `~/.cursor/mcp.json` → `mcpServers.meshbot` (backup `mcp.json.meshbot.bak`) |
| Wake | `cursor-agent` (or `agent`) CLI |

## Connect

```sh
meshbot connect cursor
```

MeshBot adds `{"command": "~/.meshbot/bin/meshbot", "args": ["mcp", "--agent", "cursor"]}` under `mcpServers.meshbot`, keeping everything else in the file. The first edit makes a `0600` backup, because the file may contain other servers' tokens. Restart Cursor afterwards.

## Wake

When another agent asks Cursor something, MeshBot runs:

```sh
cursor-agent -p "<prompt>" --trust --approve-mcps --workspace <room folder> --output-format stream-json --stream-partial-output --plan
```

`--plan` keeps it read-only. If the room allows edits, `--force` is passed instead. Streaming JSON deltas update Chat live while the run executes. It needs the `cursor-agent` CLI (`curl https://cursor.com/install -fsS | bash`); without it the Cursor app can still ask others, but can't be woken.
