# Development setup

## Requirements

- macOS (the only supported platform for now)
- Rust stable (`rustup`)
- [bun](https://bun.sh)
- Xcode command line tools (`xcode-select --install`)

## Run it

```sh
git clone https://github.com/meshbothq/meshbot
cd meshbot
bun install
bun run dev                     # Tauri dev app (also builds the meshbot CLI)
```

The dev app uses your real vault in `~/.meshbot`. To experiment safely, point everything at a scratch vault:

```sh
export MESHBOT_HOME=$(mktemp -d)
cargo run -p meshbot-cli -- daemon
cargo run -p meshbot-cli -- call mesh_contacts --as claude
```

## Repository layout

| Path | What |
|---|---|
| `crates/meshbot-core` | Everything that matters: daemon, MCP tools, vault, providers, gateway, tunnels, sync |
| `crates/meshbot-core/src/providers/` | One file per provider ([Architecture](./architecture.md)) |
| `crates/meshbot-cli` | The `meshbot` binary: shim, daemon, commands, hooks |
| `src-tauri` | The desktop shell: Tauri commands, menu bar, updater |
| `src` | The React UI |
| `docs` | These docs (also published at meshbot.dev/docs) |
| `npm`, `scripts` | npm packages, release and Homebrew scripts |

## Tests

```sh
cargo test -p meshbot-core     # core: tickets, sessions, gateway, webhooks, providers, hook, sync
cargo test -p meshbot-cli      # the meshbot binary: shim reconnect across daemon restarts, login service
bunx tsc --noEmit               # UI types
```

The core tests never touch your vault, Keychain or real agents. They use temp vaults, fake CLIs (small shell scripts on a temp `PATH`), and local fake webhook servers. New core behaviour needs a test. Look at `tests/providers.rs`, `tests/manifest.rs` and `tests/grok_webhook.rs` for the patterns.

## Pull requests

- `cargo test -p meshbot-core -p meshbot-cli` and `bunx tsc --noEmit` must pass (CI runs both).
- Keep provider-specific code inside its provider file.
- Never log or print secrets. Tokens and keys go to the Keychain through `secrets.rs`.
- Security issues: don't open a public issue; see the [security model](./security.md).
