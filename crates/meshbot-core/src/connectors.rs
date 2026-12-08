use crate::config;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Point `~/.agentmux/bin/agentmux` at the running binary so client configs survive rebuilds/updates.
/// Where `~/.agentmux/bin/agentmux` should point for a binary running at `exe`, and whether the
/// binary has to be copied there first because its own location won't survive.
///  * npx runs from a cache that gets cleaned, so the binary is copied into ~/.agentmux/bin.
///  * Homebrew runs from a versioned Cellar path that `brew upgrade` deletes; use the stable
///    `<prefix>/bin/agentmux` instead.
///  * The app bundle and a dev build are linked as they are.
pub fn stable_target(exe: &Path) -> (PathBuf, bool) {
    let s = exe.to_string_lossy();
    if s.contains("/_npx/") || s.contains("/node_modules/") {
        return (config::bin_dir().join("meshbot-cli"), true);
    }
    if let Some(i) = s.find("/Cellar/meshbot/").or_else(|| s.find("/Cellar/agentmux/")) {
        let brew_bin = PathBuf::from(&s[..i]).join("bin").join("meshbot");
        return (brew_bin, false);
    }
    (exe.to_path_buf(), false)
}

/// Built by cargo in a checkout (`target/debug`, `target/release`), not an installed copy.
pub fn is_dev_build(exe: &Path) -> bool {
    let s = exe.to_string_lossy();
    s.contains("/target/debug/") || s.contains("/target/release/") || s.contains("/target/aarch64-apple-darwin/") || s.contains("/target/x86_64-apple-darwin/")
}

pub fn ensure_bin_link() -> Result<PathBuf> {
    let mut exe = std::env::current_exe()?;
    // Inside the desktop app, current_exe() is the GUI; the stdio shim is the sibling `meshbot` CLI.
    let sibling_mesh = exe.with_file_name("meshbot");
    let sibling_legacy = exe.with_file_name("agentmux");
    if sibling_mesh.is_file() {
        exe = sibling_mesh;
    } else if sibling_legacy.is_file() {
        exe = sibling_legacy;
    } else if exe.file_name().map(|n| n != "meshbot" && n != "agentmux").unwrap_or(true) {
        bail!("meshbot CLI binary not found next to {} (build it with: cargo build -p meshbot-cli)", exe.display());
    }
    let link = config::bin_link();
    std::fs::create_dir_all(config::bin_dir())?;
    if is_dev_build(&exe) && config::env("DEV_LINK").as_deref() != Some("1") {
        if let Ok(cur) = std::fs::canonicalize(&link) {
            if cur.is_file() && !is_dev_build(&cur) {
                return Ok(link);
            }
        }
    }
    let (target, copy) = stable_target(&exe);
    if copy {
        let tmp = target.with_extension("tmp");
        std::fs::copy(&exe, &tmp).with_context(|| format!("copy {} to {}", exe.display(), tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &target)?;
    }
    #[cfg(unix)]
    {
        install_alias(&target, &link)?;
        install_alias(&link, &config::bin_dir().join("agentmux"))?;
    }
    Ok(link)
}

#[cfg(unix)]
fn install_alias(target: &Path, link: &Path) -> Result<()> {
    // The standalone binary may already live at this path. Replacing it with a
    // symlink to itself would break every MCP client on the next launch.
    if link == target || std::fs::canonicalize(link).ok().is_some_and(|current| {
        std::fs::canonicalize(target).is_ok_and(|resolved| resolved == current)
    }) {
        return Ok(());
    }
    let temp = link.with_extension(format!("link-{}", uuid::Uuid::new_v4()));
    std::os::unix::fs::symlink(target, &temp)?;
    if let Err(err) = std::fs::rename(&temp, link) {
        let _ = std::fs::remove_file(temp);
        return Err(err).with_context(|| format!("install link {}", link.display()));
    }
    Ok(())
}

#[cfg(all(test, unix))]
#[test]
fn standalone_binary_survives_alias_refresh() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&dir).unwrap();
    let binary = dir.join("meshbot");
    let alias = dir.join("agentmux");
    std::fs::write(&binary, "standalone").unwrap();
    install_alias(&binary, &binary).unwrap();
    install_alias(&binary, &alias).unwrap();
    install_alias(&alias, &binary).unwrap();
    assert_eq!(std::fs::read_to_string(alias).unwrap(), "standalone");
    assert!(binary.symlink_metadata().unwrap().is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

pub fn detect(agent: &str) -> Value {
    match crate::providers::get(agent) {
        Some(p) => crate::providers::describe(p.as_ref()),
        None => json!({"agent": agent, "installed": false, "detail": "unknown agent", "configured": false}),
    }
}

/// Register AgentMux as an MCP server in the agent. Never prints existing config contents.
pub fn install(agent: &str) -> Result<String> {
    let p = crate::providers::get(agent).ok_or_else(|| anyhow!("unknown agent '{agent}'"))?;
    let link = ensure_bin_link()?;
    p.install(&link)
}

pub fn uninstall(agent: &str) -> Result<String> {
    let p = crate::providers::get(agent).ok_or_else(|| anyhow!("unknown agent '{agent}'"))?;
    p.uninstall()
}

/// A provider-specific switch, e.g. Claude Code's `hook`.
pub fn set_option(agent: &str, name: &str, on: bool) -> Result<String> {
    crate::providers::get(agent).ok_or_else(|| anyhow!("unknown agent '{agent}'"))?.set_option(name, on)
}

/// Once per provider, switch on the context hook for agents that were connected before hooks
/// existed. Remembered in the vault, so a hook the user turned off is never re-added.
pub fn adopt_context_hooks(vault: &crate::Vault) {
    // A scratch vault (tests, development) must never edit the user's real agent settings.
    if crate::config::env_os("HOME").is_some() {
        return;
    }
    for p in crate::providers::all().into_iter().filter(|p| p.caps().context_hook) {
        let key = format!("hook.{}.adopted", p.info().id);
        if vault.setting(&key).ok().flatten().is_some() || !p.configured() {
            continue;
        }
        match p.set_option("hook", true) {
            Ok(_) => tracing::info!("context hook enabled for {}", p.info().id),
            Err(e) => tracing::warn!("could not enable the context hook for {}: {e}", p.info().id),
        }
        let _ = vault.set_setting(&key, "1");
    }
}

/// Automatically migrate any connected provider whose config still registers the legacy `agentmux`
/// MCP server, `.agentmux` binary path, or `.agentmux` hook onto `meshbot` (`~/.meshbot/bin/meshbot`).
pub fn migrate_legacy_mcp(link: &Path) {
    if crate::config::env_os("HOME").is_some() {
        return;
    }
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let checks: &[(&str, &[&str])] = &[
        ("cursor", &[".cursor/mcp.json"]),
        ("claude", &[".claude.json", ".claude/settings.json"]),
        ("chatgpt", &[".codex/config.toml"]),
        ("gemini", &[".gemini/settings.json"]),
        ("opencode", &[".config/opencode/opencode.json"]),
        ("hermes", &[".hermes/config.yaml"]),
        ("claude-desktop", &["Library/Application Support/Claude/claude_desktop_config.json"]),
    ];
    for (id, rels) in checks {
        let has_legacy = rels.iter().any(|rel| {
            let p = home.join(rel);
            std::fs::read_to_string(&p)
                .map(|raw| raw.contains("\"agentmux\"") || raw.contains("[mcp_servers.agentmux") || raw.contains(".agentmux/bin/"))
                .unwrap_or(false)
        });
        if !has_legacy {
            continue;
        }
        if let Some(p) = crate::providers::get(id) {
            match p.install(link) {
                Ok(msg) => tracing::info!("migrated legacy agentmux MCP for @{id} -> meshbot: {msg}"),
                Err(e) => tracing::warn!("could not migrate legacy agentmux MCP for @{id}: {e}"),
            }
        }
    }
}
