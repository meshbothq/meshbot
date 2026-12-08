//! Shared discoveries belong to the MeshBot thread, independently of a provider's native chat.
use crate::vault::Vault;
use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

pub fn workspace(v: &Vault, session: &str, base: &str) -> PathBuf {
    v.approval(session)
        .ok()
        .flatten()
        .and_then(|a| a["worktreePath"].as_str().map(PathBuf::from))
        .filter(|p| p.is_dir())
        .or_else(|| {
            crate::checkout::for_session(v, session)
                .ok()
                .flatten()
                .map(|(p, _)| PathBuf::from(p))
                .filter(|p| p.is_dir())
        })
        .unwrap_or_else(|| PathBuf::from(base))
}

fn relative_file(root: &Path, raw: &str) -> Option<PathBuf> {
    let p = Path::new(raw.trim());
    let p = if p.is_absolute() {
        p.strip_prefix(root).ok()?
    } else {
        p
    };
    if p.as_os_str().is_empty()
        || p.components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    Some(
        p.components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s),
                _ => None,
            })
            .collect(),
    )
}

fn fingerprint(root: &Path, rel: &Path) -> Option<String> {
    if root.as_os_str().is_empty() {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = root.join(rel).canonicalize().ok()?;
    if !file.starts_with(root) || !file.is_file() {
        return None;
    }
    let meta = file.metadata().ok()?;
    if meta.len() > 2_000_000 {
        return Some(format!("{}:{:?}", meta.len(), meta.modified().ok()?));
    }
    Some(
        Sha256::digest(std::fs::read(file).ok()?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

fn put(
    v: &Vault,
    session: &str,
    kind: &str,
    key: &str,
    content: &str,
    hash: Option<&str>,
    agent: &str,
    ticket: Option<&str>,
) -> Result<()> {
    v.conn().execute(
        "INSERT INTO am_thread_knowledge(session_id,kind,key,content,fingerprint,source_agent,ticket_id,revision)
         SELECT ?1,?2,?3,?4,?5,?6,?7,COALESCE(MAX(revision),0)+1 FROM am_thread_knowledge WHERE session_id=?1
         ON CONFLICT(session_id,kind,key) DO UPDATE SET content=excluded.content, fingerprint=excluded.fingerprint,
         source_agent=excluded.source_agent,ticket_id=excluded.ticket_id,revision=excluded.revision
         WHERE content!=excluded.content OR fingerprint IS NOT excluded.fingerprint",
        params![session,kind,key,content,hash,agent,ticket])?;
    Ok(())
}

pub fn file(
    v: &Vault,
    session: &str,
    root: &Path,
    raw: &str,
    agent: &str,
    ticket: Option<&str>,
) -> Result<()> {
    if let Some(rel) = relative_file(root, raw) {
        let key = rel.to_string_lossy();
        put(
            v,
            session,
            "file_map",
            &key,
            &key,
            fingerprint(root, &rel).as_deref(),
            agent,
            ticket,
        )?;
    }
    Ok(())
}

fn mentioned_paths(text: &str) -> impl Iterator<Item = &str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .map(str::trim)
        .filter(|s| {
            let clean = !s.is_empty()
                && s.len() <= 300
                && !s.starts_with('.')
                && !s.contains("://")
                && !s.contains(['\n', '*', '{', '}', '=', ':', '"']);
            clean && (s.contains('/') || Path::new(s).extension().is_some())
        })
}

// Plans in monorepos often name the package once, then use package-relative paths.
fn plan_paths(root: &Path, body: &str) -> Vec<String> {
    let candidates: Vec<_> = mentioned_paths(body)
        .filter_map(|s| relative_file(root, s))
        .take(200)
        .collect();
    let dirs: Vec<_> = candidates
        .iter()
        .filter(|p| root.join(p).is_dir())
        .collect();
    let mut paths = Vec::new();
    let mut seen = BTreeSet::new();
    for candidate in &candidates {
        if root.join(candidate).is_dir() {
            continue;
        }
        let resolved = if root.join(candidate).is_file() {
            candidate.clone()
        } else {
            dirs.iter()
                .map(|d| d.join(candidate))
                .find(|p| root.join(p).is_file())
                .unwrap_or_else(|| candidate.clone())
        };
        if resolved.extension().is_some() && seen.insert(resolved.clone()) {
            paths.push(resolved.to_string_lossy().into_owned());
        }
    }
    paths
}

pub fn record(
    v: &Vault,
    session: &str,
    root: &Path,
    text: &str,
    agent: &str,
    ticket: Option<&str>,
) -> Result<()> {
    for p in mentioned_paths(text).take(80) {
        file(v, session, root, p, agent, ticket)?;
    }
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .take(64)
    {
        let path = mentioned_paths(line).find_map(|p| relative_file(root, p));
        let finding = crate::memory::clip(line, 400);
        if let Some(path) = path {
            put(
                v,
                session,
                "finding",
                &path.to_string_lossy(),
                &finding,
                fingerprint(root, &path).as_deref(),
                agent,
                ticket,
            )?;
        } else if line.starts_with("- ") || line.to_lowercase().starts_with("decision:") {
            let key = line.split_once(':').map(|(key, _)| key).unwrap_or(line);
            put(
                v,
                session,
                "decision",
                &crate::memory::clip(key, 120),
                &finding,
                None,
                agent,
                ticket,
            )?;
        }
    }
    Ok(())
}

pub fn entries(v: &Vault, session: &str, after: i64, limit: usize) -> Result<Vec<Value>> {
    read_entries(v, session, after, limit, None)
}

fn read_entries(
    v: &Vault,
    session: &str,
    after: i64,
    limit: usize,
    delta_for: Option<&str>,
) -> Result<Vec<Value>> {
    let conn = v.conn();
    let mut stmt = conn.prepare("SELECT kind,key,content,fingerprint,source_agent,revision FROM am_thread_knowledge
        WHERE session_id=?1 AND revision>?2 AND (?4 IS NULL OR source_agent!=?4 OR kind='plan_summary')
        ORDER BY CASE WHEN ?4 IS NULL THEN -revision ELSE revision END LIMIT ?3")?;
    let rows = stmt.query_map(params![session,after,limit as i64,delta_for], |r| Ok(json!({
        "kind":r.get::<_,String>(0)?, "key":r.get::<_,String>(1)?, "content":r.get::<_,String>(2)?,
        "fingerprint":r.get::<_,Option<String>>(3)?, "agent":r.get::<_,String>(4)?, "revision":r.get::<_,i64>(5)?
    })))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn related(v: &Vault, room: &str, to: &str, question: &str) -> Result<Option<Value>> {
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 3)
            .map(str::to_lowercase)
            .collect::<BTreeSet<_>>()
    };
    let query = words(question);
    let remote = crate::providers::remote_access(to);
    let mut matches = Vec::new();
    let rows = {
        let c = v.conn();
        let mut stmt = c.prepare("SELECT id,session_id,title,overview FROM am_plan WHERE room_id=?1 ORDER BY updated_at DESC")?;
        stmt.query_map([room], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, session, title, overview) in rows {
        if remote && !v.took_part(&session, to)? {
            continue;
        }
        let score = words(&format!("{title} {overview}"))
            .intersection(&query)
            .count();
        if score >= 2 {
            matches.push((score, id));
        }
    }
    matches.sort_by(|a, b| b.0.cmp(&a.0));
    match matches.first() {
        Some((score, id)) if matches.get(1).is_none_or(|next| next.0 < *score) => v.get_plan(id),
        _ => Ok(None),
    }
}

pub fn section(
    v: &Vault,
    t: &Value,
    room: &Value,
    after: Option<i64>,
    budget: usize,
) -> Result<String> {
    let session = t["sessionId"].as_str().unwrap_or("");
    let to = t["to"].as_str().unwrap_or("");
    let root = workspace(v, session, room["workspacePath"].as_str().unwrap_or(""));
    let entries = read_entries(v, session, after.unwrap_or(0), 65, after.map(|_| to))?;
    let mut plan = v.list_plans(session)?.into_iter().next();
    let mut heading = "Ancestral Thread Knowledge";
    if plan.is_none() && after.is_none() && entries.is_empty() {
        plan = related(
            v,
            room["id"].as_str().unwrap_or(""),
            to,
            t["question"].as_str().unwrap_or(""),
        )?;
        heading = "Related Prior Plan in This Project";
    }
    let mut lines = Vec::new();
    if let Some(p) = plan.filter(|p| after.is_none() || entries.iter().any(|e| e["key"] == p["id"]))
    {
        lines.push(format!(
            "Saved plan: {} [{}], {}. Retrieve with mesh_get_plan if needed.\n{}",
            p["title"].as_str().unwrap_or(""),
            p["id"].as_str().unwrap_or(""),
            p["filePath"].as_str().unwrap_or(""),
            p["overview"].as_str().unwrap_or("")
        ));
        let body = p["bodyMd"].as_str().unwrap_or("");
        let paths: Vec<_> = plan_paths(&root, body).into_iter().take(30).collect();
        if !paths.is_empty() {
            lines.push(format!("Mapped paths: {}", paths.join(", ")));
        }
        if let Some(todos) = p["todos"].as_array() {
            for todo in todos
                .iter()
                .filter(|td| td["status"] != "completed" && td["status"] != "cancelled")
                .take(6)
            {
                lines.push(format!(
                    "Open: {}",
                    crate::memory::clip(todo["content"].as_str().unwrap_or(""), 160)
                ));
            }
        }
        let findings: Vec<_> = body
            .lines()
            .map(str::trim)
            .filter(|line| line.len() > 40 && mentioned_paths(line).next().is_some())
            .take(3)
            .collect();
        if !findings.is_empty() {
            lines.push(crate::memory::clip(&findings.join("\n"), 550));
        }
    }
    if entries.is_empty() && lines.is_empty() {
        return Ok(String::new());
    }
    let mut out = format!(
        "## {heading}\nOpen the mapped files to verify the findings before repeating repository discovery.\n"
    );
    if budget <= out.len() + 80 {
        return Ok(String::new());
    }
    if !lines.is_empty() {
        let max = if after.is_some() {
            budget / 2
        } else {
            budget * 2 / 3
        };
        out.push_str(&crate::brief::clip(&lines.join("\n"), max));
        out.push('\n');
    }
    let mut included_revision = after.unwrap_or(0);
    let mut overflow = false;
    for entry in entries {
        let stale = entry["fingerprint"].as_str().is_some_and(|old| {
            fingerprint(&root, Path::new(entry["key"].as_str().unwrap_or(""))).as_deref()
                != Some(old)
        });
        let line = format!(
            "- [{}] {}{}\n",
            entry["kind"].as_str().unwrap_or(""),
            entry["content"].as_str().unwrap_or(""),
            if stale {
                " [file changed since recorded; verify locally]"
            } else {
                ""
            }
        );
        let line = crate::brief::clip(&line, budget.saturating_sub(180).min(512));
        if out.len() + line.len() + 2 > budget {
            overflow = true;
            break;
        }
        out.push_str(&line);
        out.push('\n');
        included_revision = included_revision.max(entry["revision"].as_i64().unwrap_or(0));
    }
    // A capped cold brief shows newest findings first. Leave older entries available to
    // subsequent ordered deltas whenever the initial packet could not fit them all.
    if after.is_none() && overflow {
        included_revision = 0;
    }
    if let Some(id) = t["id"].as_str() {
        v.conn().execute("UPDATE tickets SET knowledge_rev=?4 WHERE id=?1 AND session_id=?2 AND recipient=?3 AND status IN ('pending','running')",
            params![id,session,to,included_revision])?;
    }
    out.push('\n');
    Ok(out)
}

pub fn plan_saved(v: &Vault, p: &Value) -> Result<()> {
    plan_updated(v, p, true)
}

pub fn plan_updated(v: &Vault, p: &Value, content_changed: bool) -> Result<()> {
    let session = p["sessionId"].as_str().unwrap_or("");
    let agent = p["createdBy"].as_str().unwrap_or("");
    let ticket = p["createdTicketId"].as_str();
    let room = v
        .room(p["roomId"].as_str().unwrap_or(""))?
        .unwrap_or_default();
    let root = workspace(v, session, room["workspacePath"].as_str().unwrap_or(""));
    if content_changed {
        record(
            v,
            session,
            &root,
            p["bodyMd"].as_str().unwrap_or(""),
            agent,
            ticket,
        )?;
    }
    put(
        v,
        session,
        "plan_summary",
        p["id"].as_str().unwrap_or(""),
        &format!("{} ({})", p["title"], p["updatedAt"]),
        None,
        agent,
        ticket,
    )
}

pub fn watermark(v: &Vault, session: &str, agent: &str) -> Result<i64> {
    Ok(v.conn()
        .query_row(
            "SELECT last_knowledge_rev FROM am_participant_cursor WHERE session_id=?1 AND agent=?2",
            params![session, agent],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}
