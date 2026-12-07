//! Skill Discovery, Custom Store (`~/.meshbot/skills/<slug>/SKILL.md`),
//! Per-Bot Policy (`always | auto | off`), and Progressive Prompt Injection.

use crate::bots::BotConfig;
use crate::config;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_SKILL_BODY_CHARS: usize = 4500;
const MAX_TOTAL_SKILLS_CHARS: usize = 12000;
const MAX_CATALOG_ITEMS: usize = 24;
const MAX_CATALOG_CHARS: usize = 2200;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub source: String, // "meshbot" | "workspace" | "global_claude" | "global_cursor" | "global_agents"
    pub repo_hint: Option<String>,
    pub path: String,
    pub editable: bool,
    pub triggers: Vec<String>,
    pub chars: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDetail {
    pub info: SkillInfo,
    pub body: String,
    pub raw: String,
}

#[derive(Clone, Debug)]
struct ParsedSkill {
    name: String,
    description: String,
    triggers: Vec<String>,
    body: String,
    raw: String,
}

pub fn skills_dir() -> PathBuf {
    config::home().join("skills")
}

pub fn safe_slug(raw: &str) -> String {
    let s: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() || c == '.' || c == '/' {
                '-'
            } else {
                '-'
            }
        })
        .collect();
    let mut collapsed = String::with_capacity(s.len());
    let mut prev_dash = false;
    for c in s.chars() {
        if c == '-' {
            if !prev_dash && !collapsed.is_empty() {
                collapsed.push('-');
            }
            prev_dash = true;
        } else {
            collapsed.push(c);
            prev_dash = false;
        }
    }
    collapsed.trim_matches('-').to_string()
}

fn parse_skill_md(raw: &str, fallback_slug: &str) -> ParsedSkill {
    let normalized = raw.replace("\r\n", "\n");
    let mut name = String::new();
    let mut description = String::new();
    let mut triggers: Vec<String> = Vec::new();
    let mut body = normalized.as_str();

    if let Some(after_open) = normalized.strip_prefix("---\n") {
        if let Some(end_idx) = after_open.find("\n---") {
            let fm = &after_open[..end_idx];
            let rest = &after_open[end_idx + 4..];
            body = rest.trim_start_matches('\n');
            parse_frontmatter(fm, &mut name, &mut description, &mut triggers);
        }
    }

    if name.trim().is_empty() {
        name = fallback_slug.to_string();
    }
    if description.trim().is_empty() {
        description = body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("```"))
            .unwrap_or("")
            .chars()
            .take(180)
            .collect();
    }

    ParsedSkill {
        name: name.trim().to_string(),
        description: description.trim().to_string(),
        triggers,
        body: body.trim().to_string(),
        raw: normalized,
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn parse_frontmatter(
    fm: &str,
    name: &mut String,
    description: &mut String,
    triggers: &mut Vec<String>,
) {
    let lines: Vec<&str> = fm.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "name" => {
                    *name = unquote(val);
                }
                "description" => {
                    if val == "|" || val == "|-" || val == ">" || val == ">-" {
                        let mut block = Vec::new();
                        i += 1;
                        while i < lines.len() {
                            let next = lines[i];
                            if next.starts_with(' ') || next.starts_with('\t') || next.trim().is_empty() {
                                if !next.trim().is_empty() {
                                    block.push(next.trim());
                                }
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        *description = block.join(" ");
                        continue;
                    } else {
                        *description = unquote(val);
                    }
                }
                "triggers" => {
                    if val.starts_with('[') && val.ends_with(']') {
                        for item in val[1..val.len() - 1].split(',') {
                            let clean = unquote(item);
                            if !clean.is_empty() {
                                triggers.push(clean);
                            }
                        }
                    } else if val.is_empty() {
                        i += 1;
                        while i < lines.len() {
                            let next = lines[i].trim();
                            if let Some(item) = next.strip_prefix("- ") {
                                let clean = unquote(item);
                                if !clean.is_empty() {
                                    triggers.push(clean);
                                }
                                i += 1;
                            } else if next.is_empty() {
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        continue;
                    } else {
                        for item in val.split(',') {
                            let clean = unquote(item);
                            if !clean.is_empty() {
                                triggers.push(clean);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
}

fn collect_skill_files_in_dir(
    root: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<PathBuf>,
) {
    if depth > max_depth || !root.is_dir() {
        return;
    }
    let skill_md = root.join("SKILL.md");
    if skill_md.is_file() {
        out.push(skill_md);
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let name = ent.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "node_modules" | "target" | "dist" | "build" | ".git" | ".next" | "vendor" | ".venv" | "venv"
        ) {
            continue;
        }
        collect_skill_files_in_dir(&p, depth + 1, max_depth, out);
    }
}

fn collect_workspace_skill_roots(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    roots: &mut Vec<(PathBuf, Option<String>)>,
    ws_root: &Path,
) {
    if depth > max_depth || !dir.is_dir() {
        return;
    }
    for rel in [".cursor/skills", ".claude/skills", ".agents/skills"] {
        let candidate = dir.join(rel);
        if candidate.is_dir() {
            let hint = dir
                .strip_prefix(ws_root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .filter(|s| !s.is_empty());
            roots.push((candidate, hint));
        }
    }
    if depth == max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let name = ent.file_name();
        let n = name.to_string_lossy();
        if n.starts_with('.')
            || matches!(
                n.as_ref(),
                "node_modules" | "target" | "dist" | "build" | "vendor" | ".venv" | "venv"
            )
        {
            continue;
        }
        collect_workspace_skill_roots(&p, depth + 1, max_depth, roots, ws_root);
    }
}

fn load_skill_from_path(
    skill_md: &Path,
    source: &str,
    repo_hint: Option<String>,
    editable: bool,
) -> Option<SkillDetail> {
    let raw = std::fs::read_to_string(skill_md).ok()?;
    let parent_name = skill_md
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "skill".to_string());
    let slug = safe_slug(&parent_name);
    if slug.is_empty() {
        return None;
    }
    let parsed = parse_skill_md(&raw, &slug);
    let path_str = skill_md.to_string_lossy().to_string();
    let id = match &repo_hint {
        Some(hint) if !hint.is_empty() => format!("{source}:{hint}:{slug}"),
        _ => format!("{source}:{slug}"),
    };
    let chars = parsed.body.chars().count();
    Some(SkillDetail {
        info: SkillInfo {
            id,
            slug,
            name: parsed.name,
            description: parsed.description,
            source: source.to_string(),
            repo_hint,
            path: path_str,
            editable,
            triggers: parsed.triggers,
            chars,
        },
        body: parsed.body,
        raw: parsed.raw,
    })
}

pub fn discover_skills(workspace: Option<&str>) -> Vec<SkillDetail> {
    discover_skills_with_roots(workspace, &skills_dir(), true)
}

pub fn discover_skills_with_roots(
    workspace: Option<&str>,
    custom_root: &Path,
    include_global_home: bool,
) -> Vec<SkillDetail> {
    let mut out = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let mut push_from_dir = |dir: &Path, source: &str, repo_hint: Option<String>, editable: bool| {
        let mut files = Vec::new();
        collect_skill_files_in_dir(dir, 0, 3, &mut files);
        files.sort();
        for f in files {
            let canon = std::fs::canonicalize(&f)
                .unwrap_or_else(|_| f.clone())
                .to_string_lossy()
                .to_string();
            if !seen_paths.insert(canon) {
                continue;
            }
            if let Some(detail) = load_skill_from_path(&f, source, repo_hint.clone(), editable) {
                out.push(detail);
            }
        }
    };

    // 1. Custom MeshBot skills (~/.meshbot/skills/<slug>/SKILL.md)
    push_from_dir(custom_root, "meshbot", None, true);

    // 2. Room workspace skills (.cursor/skills, .claude/skills, .agents/skills + sub-repos)
    if let Some(ws) = workspace.map(str::trim).filter(|s| !s.is_empty()) {
        let ws_path = Path::new(ws);
        if ws_path.is_dir() {
            let mut ws_roots = Vec::new();
            collect_workspace_skill_roots(ws_path, 0, 2, &mut ws_roots, ws_path);
            for (r, hint) in ws_roots {
                push_from_dir(&r, "workspace", hint, false);
            }
        }
    }

    // 3. Global agent stores (~/.claude/skills, ~/.cursor/skills, ~/.agents/skills)
    if include_global_home {
        if let Some(home) = dirs::home_dir() {
            push_from_dir(&home.join(".claude").join("skills"), "global_claude", None, false);
            push_from_dir(&home.join(".cursor").join("skills"), "global_cursor", None, false);
            push_from_dir(&home.join(".agents").join("skills"), "global_agents", None, false);
        }
    }

    // Ensure unique IDs even if two subdirs share same slug + hint
    let mut seen_ids: HashMap<String, usize> = HashMap::new();
    for item in &mut out {
        let n = seen_ids.entry(item.info.id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            item.info.id = format!("{}-{}", item.info.id, *n);
        }
    }

    out
}

pub fn list_skills(workspace: Option<&str>) -> Vec<SkillInfo> {
    discover_skills(workspace)
        .into_iter()
        .map(|d| d.info)
        .collect()
}

pub fn get_skill(id_or_slug: &str, workspace: Option<&str>) -> Result<SkillDetail> {
    let needle = id_or_slug.trim();
    let all = discover_skills(workspace);
    all.into_iter()
        .find(|d| d.info.id == needle || d.info.slug == needle)
        .ok_or_else(|| anyhow!("skill '{needle}' not found"))
}

pub fn save_custom_skill(
    slug_raw: &str,
    name: &str,
    description: &str,
    body: &str,
    triggers: &[String],
) -> Result<SkillDetail> {
    save_custom_skill_in_root(&skills_dir(), slug_raw, name, description, body, triggers)
}

pub fn save_custom_skill_in_root(
    custom_root: &Path,
    slug_raw: &str,
    name: &str,
    description: &str,
    body: &str,
    triggers: &[String],
) -> Result<SkillDetail> {
    let slug = safe_slug(slug_raw);
    if slug.is_empty() {
        bail!("skill slug is required");
    }
    let clean_name = name.trim();
    if clean_name.is_empty() {
        bail!("skill name is required");
    }
    let clean_desc = description.trim();
    let clean_body = body.trim();
    if clean_body.is_empty() {
        bail!("skill instructions body is required");
    }

    let dir = custom_root.join(&slug);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("SKILL.md");

    let mut md = String::from("---\n");
    md.push_str(&format!("name: {}\n", yaml_quote(clean_name)));
    if !clean_desc.is_empty() {
        md.push_str(&format!("description: {}\n", yaml_quote(clean_desc)));
    }
    let clean_triggers: Vec<String> = triggers
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if !clean_triggers.is_empty() {
        let joined = clean_triggers
            .iter()
            .map(|t| yaml_quote(t))
            .collect::<Vec<_>>()
            .join(", ");
        md.push_str(&format!("triggers: [{joined}]\n"));
    }
    md.push_str("---\n\n");
    md.push_str(clean_body);
    md.push('\n');

    crate::vault::atomic_write(&path, &md)?;
    load_skill_from_path(&path, "meshbot", None, true)
        .ok_or_else(|| anyhow!("failed to reload saved skill '{slug}'"))
}

pub fn delete_custom_skill(slug_raw: &str) -> Result<bool> {
    delete_custom_skill_in_root(&skills_dir(), slug_raw)
}

pub fn delete_custom_skill_in_root(custom_root: &Path, slug_raw: &str) -> Result<bool> {
    let slug = safe_slug(slug_raw);
    if slug.is_empty() {
        bail!("skill slug is required");
    }
    let dir = custom_root.join(&slug);
    if !dir.exists() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(true)
}

fn yaml_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn task_matches_skill(skill: &SkillInfo, task_text: &str, workspace: Option<&str>) -> bool {
    let task_low = task_text.to_lowercase();
    let ws_low = workspace.unwrap_or("").to_lowercase();

    if !task_low.is_empty() {
        if task_low.contains(&skill.slug) {
            return true;
        }
        for trig in &skill.triggers {
            let t = trig.trim().to_lowercase();
            if t.len() >= 3 && task_low.contains(&t) {
                return true;
            }
        }
        if let Some(hint) = skill.repo_hint.as_deref() {
            let hint_low = hint.to_lowercase();
            if !hint_low.is_empty() && task_low.contains(&hint_low) {
                return true;
            }
        }

        // For global agent stores (~/.claude, ~/.cursor, ~/.agents), require an explicit slug or
        // trigger match under "auto" so unrelated installed plugins don't bloat prompts.
        if skill.source.starts_with("global_") {
            return false;
        }

        // Tokenize slug + description for meaningful domain hits (require >= 2 distinct token hits)
        let stop = [
            "use", "when", "with", "that", "this", "from", "into", "your", "file", "files",
            "code", "make", "need", "want", "check", "update", "create", "build", "using",
            "should", "after", "before", "about", "where", "which", "these", "those",
        ];
        let mut keywords: HashSet<String> = HashSet::new();
        for tok in skill.slug.split(['-', '_']) {
            if tok.len() >= 4 && !stop.contains(&tok) {
                keywords.insert(tok.to_string());
            }
        }
        for tok in skill
            .description
            .to_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        {
            if tok.len() >= 5 && !stop.contains(&tok) {
                keywords.insert(tok.to_string());
            }
        }
        let hits = keywords.iter().filter(|kw| task_low.contains(kw.as_str())).count();
        if hits >= 2 {
            return true;
        }
    }

    if let Some(hint) = skill.repo_hint.as_deref() {
        let hint_low = hint.to_lowercase();
        if !hint_low.is_empty() && !ws_low.is_empty() && ws_low.ends_with(&hint_low) {
            return true;
        }
    }

    false
}

fn clip_skill(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let taken: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{taken}…")
}

/// Progressive skill prompt section for a Bot + Workspace + Task:
/// - `"always"` skills: full `SKILL.md` body injected.
/// - `"auto"` skills: full body when task/workspace matches, otherwise compact catalog entry (workspace + meshbot skills).
/// - `"off"` skills: excluded completely.
pub fn prompt_section_for_skills(
    bot: &BotConfig,
    workspace: Option<&str>,
    task_text: &str,
) -> String {
    prompt_section_for_skills_with_roots(bot, workspace, task_text, &skills_dir(), true)
}

pub fn prompt_section_for_skills_with_roots(
    bot: &BotConfig,
    workspace: Option<&str>,
    task_text: &str,
    custom_root: &Path,
    include_global_home: bool,
) -> String {
    let all = discover_skills_with_roots(workspace, custom_root, include_global_home);
    if all.is_empty() {
        return String::new();
    }

    let mut always_blocks: Vec<String> = Vec::new();
    let mut matched_blocks: Vec<String> = Vec::new();
    let mut catalog_lines: Vec<String> = Vec::new();
    let mut total_body_chars = 0usize;

    // Deduplicate by slug keeping workspace/meshbot priority order
    let mut seen_slugs: HashSet<String> = HashSet::new();

    for detail in all {
        if !seen_slugs.insert(detail.info.slug.clone()) {
            continue;
        }
        let policy = bot
            .skills
            .get(&detail.info.slug)
            .map(String::as_str)
            .unwrap_or("auto");

        if policy == "off" {
            continue;
        }

        if policy == "always" {
            if total_body_chars < MAX_TOTAL_SKILLS_CHARS {
                let remaining = MAX_TOTAL_SKILLS_CHARS - total_body_chars;
                let snippet = clip_skill(&detail.body, remaining.min(MAX_SKILL_BODY_CHARS));
                total_body_chars += snippet.chars().count();
                always_blocks.push(format!(
                    "### Skill `{}` ({}, policy=always)\n{}",
                    detail.info.slug, detail.info.source, snippet
                ));
            }
            continue;
        }

        // policy == "auto"
        if task_matches_skill(&detail.info, task_text, workspace)
            && total_body_chars < MAX_TOTAL_SKILLS_CHARS
        {
            let remaining = MAX_TOTAL_SKILLS_CHARS - total_body_chars;
            let snippet = clip_skill(&detail.body, remaining.min(MAX_SKILL_BODY_CHARS));
            total_body_chars += snippet.chars().count();
            matched_blocks.push(format!(
                "### Skill `{}` ({}, auto-matched)\n{}",
                detail.info.slug, detail.info.source, snippet
            ));
        } else if matches!(detail.info.source.as_str(), "meshbot" | "workspace")
            && catalog_lines.len() < MAX_CATALOG_ITEMS
        {
            let desc = clip_skill(&detail.info.description, 140);
            catalog_lines.push(format!(
                "- **{}** ({}): {} (`{}`)",
                detail.info.slug,
                detail.info.repo_hint.as_deref().unwrap_or(&detail.info.source),
                if desc.is_empty() { "See SKILL.md" } else { &desc },
                detail.info.path
            ));
        }
    }

    if always_blocks.is_empty() && matched_blocks.is_empty() && catalog_lines.is_empty() {
        return String::new();
    }

    let mut out = vec!["## Active Skills (follow matching project/bot skills)".to_string()];
    out.extend(always_blocks);
    out.extend(matched_blocks);
    if !catalog_lines.is_empty() {
        let catalog = clip_skill(&catalog_lines.join("\n"), MAX_CATALOG_CHARS);
        out.push(format!(
            "### Available Workspace & Custom Skills (read SKILL.md if relevant)\n{catalog}"
        ));
    }
    out.join("\n\n")
}

/// Sync enabled skills (`"always"` or `"auto"`) into an isolated Hermes home (`<home>/skills/<slug>/SKILL.md`),
/// removing any stale or `"off"` skills previously synced there.
pub fn sync_hermes_skills(
    bot: &BotConfig,
    hermes_home: &Path,
    workspace: Option<&str>,
    custom_root: &Path,
    include_global_home: bool,
) -> Result<()> {
    let target_root = hermes_home.join("skills");
    std::fs::create_dir_all(&target_root)?;

    let all = discover_skills_with_roots(workspace, custom_root, include_global_home);
    let mut keep_slugs: HashSet<String> = HashSet::new();

    for detail in all {
        let slug = &detail.info.slug;
        if keep_slugs.contains(slug) {
            continue;
        }
        let policy = bot.skills.get(slug).map(String::as_str).unwrap_or("auto");
        if policy == "off" {
            continue;
        }
        // Sync meshbot custom skills, workspace skills, and any explicitly "always" skill
        if policy == "always" || matches!(detail.info.source.as_str(), "meshbot" | "workspace") {
            let dest_dir = target_root.join(slug);
            std::fs::create_dir_all(&dest_dir)?;
            crate::vault::atomic_write(&dest_dir.join("SKILL.md"), &detail.raw)?;
            keep_slugs.insert(slug.clone());
        }
    }

    // Prune skills no longer enabled
    if let Ok(entries) = std::fs::read_dir(&target_root) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                let name = ent.file_name().to_string_lossy().to_string();
                if !keep_slugs.contains(&name) {
                    let _ = std::fs::remove_dir_all(&p);
                }
            }
        }
    }
    Ok(())
}
