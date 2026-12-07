//! Shared Native Rust Agentic Runner for HTTP API & Subscription providers
//! (`nous`, `deepseek`, `minimax`, `openrouter`, `zai`, `kimi`).
//!
//! Runs an OpenAI Chat Completions or Anthropic Messages tool-calling loop with:
//! - In-process AgentMux MCP tools (`mesh_*` via `mcp::handle`)
//! - Read-only workspace inspection tools (`read_file`, `list_dir`, `search_files`)
//! - Worktree edit/shell tools (`write_file`, `patch_file`, `run_shell`) strictly gated on `allow_edits == true`

use crate::core::{CallerCtx, Core};
use crate::providers::{ApiAuth, ApiProtocol, ApiSpec};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const MAX_TURNS: usize = 16;
const MAX_TOOL_OUTPUT: usize = 12_000;

fn clip_out(s: &str) -> String {
    if s.len() <= MAX_TOOL_OUTPUT {
        return s.to_string();
    }
    let mut end = MAX_TOOL_OUTPUT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…\n[truncated]", &s[..end])
}

fn resolve_ws_path(ws: &str, raw: &str, must_exist: bool) -> Result<PathBuf> {
    if ws.trim().is_empty() {
        bail!("no workspace directory attached to this room");
    }
    let root = std::fs::canonicalize(ws).unwrap_or_else(|_| PathBuf::from(ws));
    let p = Path::new(raw);
    let candidate = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
    if must_exist {
        let canon = std::fs::canonicalize(&candidate)?;
        if !canon.starts_with(&root) {
            bail!("path '{}' escapes workspace '{}'", raw, root.display());
        }
        return Ok(canon);
    }
    // For writes: ensure parent exists inside workspace (or create relative dirs inside root)
    let parent = candidate.parent().ok_or_else(|| anyhow!("invalid path '{raw}'"))?;
    if parent.exists() {
        let cp = std::fs::canonicalize(parent)?;
        if !cp.starts_with(&root) {
            bail!("path '{}' escapes workspace '{}'", raw, root.display());
        }
        return Ok(cp.join(candidate.file_name().ok_or_else(|| anyhow!("invalid filename"))?));
    }
    // Check normalized lexical components don't contain `..` escaping root
    if raw.split(['/', '\\']).any(|seg| seg == "..") {
        bail!("relative path traversal '..' is not allowed: '{raw}'");
    }
    Ok(candidate)
}

fn workspace_tool_defs(allow_edits: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "read_file",
            "description": "Read a file inside the room workspace (1-indexed offset/limit optional).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "offset": {"type": "integer"},
                    "limit": {"type": "integer"}
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "list_dir",
            "description": "List files and directories inside the room workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Relative directory path (defaults to workspace root)"}
                }
            }
        }),
        json!({
            "name": "search_files",
            "description": "Search for a substring across text files in the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "pattern": {"type": "string"},
                    "path": {"type": "string"}
                },
                "required": ["pattern"]
            }
        }),
    ];
    if allow_edits {
        tools.push(json!({
            "name": "write_file",
            "description": "Create or overwrite a file inside the thread's isolated git worktree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"}
                },
                "required": ["path", "content"]
            }
        }));
        tools.push(json!({
            "name": "patch_file",
            "description": "Replace an exact unique string in a file inside the thread's worktree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "old_text": {"type": "string"},
                    "new_text": {"type": "string"}
                },
                "required": ["path", "old_text", "new_text"]
            }
        }));
        tools.push(json!({
            "name": "run_shell",
            "description": "Run a shell command inside the thread's isolated git worktree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "string"}
                },
                "required": ["command"]
            }
        }));
    }
    tools
}

async fn exec_workspace_tool(
    ws: &str,
    name: &str,
    args: &Value,
    allow_edits: bool,
    bot: Option<&crate::bots::BotConfig>,
) -> Result<String> {
    match name {
        "read_file" => {
            let p = args["path"].as_str().unwrap_or("");
            let path = resolve_ws_path(ws, p, true)?;
            let raw = tokio::fs::read_to_string(&path).await?;
            let offset = args["offset"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
            let limit = args["limit"].as_u64().unwrap_or(400) as usize;
            let lines: Vec<String> = raw
                .lines()
                .enumerate()
                .skip(offset)
                .take(limit)
                .map(|(i, l)| format!("{:>5}|{l}", i + 1))
                .collect();
            Ok(clip_out(&lines.join("\n")))
        }
        "list_dir" => {
            let sub = args["path"].as_str().unwrap_or(".");
            let dir = resolve_ws_path(ws, sub, true)?;
            let mut entries = Vec::new();
            let mut rd = tokio::fs::read_dir(&dir).await?;
            while let Ok(Some(ent)) = rd.next_entry().await {
                let name = ent.file_name().to_string_lossy().to_string();
                if name == ".git" || name == "node_modules" || name == "target" {
                    continue;
                }
                let is_dir = ent.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                entries.push(if is_dir { format!("{name}/") } else { name });
                if entries.len() >= 200 {
                    break;
                }
            }
            entries.sort();
            Ok(entries.join("\n"))
        }
        "search_files" => {
            let pat = args["pattern"].as_str().unwrap_or("");
            if pat.is_empty() {
                bail!("pattern is required");
            }
            let sub = args["path"].as_str().unwrap_or(".");
            let base = resolve_ws_path(ws, sub, true)?;
            let mut hits = Vec::new();
            let mut stack = vec![base.clone()];
            while let Some(dir) = stack.pop() {
                let Ok(mut rd) = tokio::fs::read_dir(&dir).await else { continue };
                while let Ok(Some(ent)) = rd.next_entry().await {
                    let p = ent.path();
                    let fname = ent.file_name().to_string_lossy().to_string();
                    if matches!(fname.as_str(), ".git" | "node_modules" | "target" | "dist") {
                        continue;
                    }
                    if ent.file_type().await.map(|t| t.is_dir()).unwrap_or(false) {
                        stack.push(p);
                    } else if let Ok(raw) = tokio::fs::read_to_string(&p).await {
                        let rel = p.strip_prefix(&base).unwrap_or(&p).display().to_string();
                        for (idx, line) in raw.lines().enumerate() {
                            if line.contains(pat) {
                                hits.push(format!("{rel}:{}: {}", idx + 1, line.trim()));
                                if hits.len() >= 80 {
                                    return Ok(clip_out(&hits.join("\n")));
                                }
                            }
                        }
                    }
                }
            }
            Ok(if hits.is_empty() { "No matches.".into() } else { clip_out(&hits.join("\n")) })
        }
        "write_file" => {
            if !allow_edits {
                bail!("read-only run: write_file is disabled");
            }
            let p = args["path"].as_str().unwrap_or("");
            if let Some(b) = bot {
                crate::bots::check_allowed_path(b, ws, p)?;
            }
            let content = args["content"].as_str().unwrap_or("");
            let target = resolve_ws_path(ws, p, false)?;
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&target, content).await?;
            Ok(format!("Wrote {} ({} bytes)", p, content.len()))
        }
        "patch_file" => {
            if !allow_edits {
                bail!("read-only run: patch_file is disabled");
            }
            let p = args["path"].as_str().unwrap_or("");
            if let Some(b) = bot {
                crate::bots::check_allowed_path(b, ws, p)?;
            }
            let old = args["old_text"].as_str().unwrap_or("");
            let new = args["new_text"].as_str().unwrap_or("");
            let target = resolve_ws_path(ws, p, true)?;
            let raw = tokio::fs::read_to_string(&target).await?;
            let count = raw.matches(old).count();
            if count != 1 {
                bail!("old_text matched {count} times in '{p}' (must match once)");
            }
            tokio::fs::write(&target, raw.replacen(old, new, 1)).await?;
            Ok(format!("Patched {p}"))
        }
        "run_shell" => {
            if !allow_edits {
                bail!("read-only run: run_shell is disabled");
            }
            let cmd_str = args["command"].as_str().unwrap_or("");
            if cmd_str.trim().is_empty() {
                bail!("command is required");
            }
            if let Some(b) = bot {
                crate::bots::check_denied_command(b, cmd_str)?;
            }
            let mut cmd = tokio::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(cmd_str).current_dir(ws);
            if let Ok(git_env) = crate::checkout::worker_git_env() {
                for (k, v) in git_env {
                    cmd.env(k, v);
                }
            }
            let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
                .await
                .map_err(|_| anyhow!("command timed out after 30s"))??;
            let text = format!(
                "exit={}\n{}{}",
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            Ok(clip_out(text.trim()))
        }
        _ => bail!("unknown tool '{name}'"),
    }
}

async fn run_one_tool(
    core: &Arc<Core>,
    ctx: &CallerCtx,
    ws: &str,
    name: &str,
    args: &Value,
    allow_edits: bool,
    bot: Option<&crate::bots::BotConfig>,
) -> String {
    if name.starts_with("mesh_") {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        });
        match Box::pin(crate::mcp::handle(core, ctx, req)) as std::pin::Pin<Box<dyn std::future::Future<Output = Option<Value>> + Send>> {
            fut => match fut.await {
            Some(resp) => {
                let txt = resp["result"]["content"][0]["text"].as_str().unwrap_or("").to_string();
                if resp["result"]["isError"] == true {
                    format!("ERROR: {txt}")
                } else {
                    clip_out(&txt)
                }
            }
            None => "ERROR: empty MCP response".into(),
        }
        }
    } else {
        match exec_workspace_tool(ws, name, args, allow_edits, bot).await {
            Ok(out) => out,
            Err(e) => format!("ERROR: {e}"),
        }
    }
}

fn all_tool_schemas(allow_edits: bool) -> Vec<Value> {
    let mut list: Vec<Value> = crate::mcp::tools()
        .into_iter()
        .filter(|t| t["name"].as_str() != Some("mesh_reply")) // final response returns directly
        .collect();
    list.extend(workspace_tool_defs(allow_edits));
    list
}

fn apply_auth(mut req: reqwest::RequestBuilder, spec: &ApiSpec) -> reqwest::RequestBuilder {
    match &spec.auth {
        ApiAuth::Bearer(k) => req = req.bearer_auth(k),
        ApiAuth::Header { name, value } => req = req.header(name.as_str(), value.as_str()),
    }
    for (k, v) in &spec.extra_headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req
}

pub fn run_api_ticket<'a>(
    core: &'a Arc<Core>,
    spec: &'a ApiSpec,
    ctx: &'a CallerCtx,
    workspace: &'a str,
    prompt: &'a str,
    allow_edits: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(String, Value)>> + Send + 'a>> {
    Box::pin(run_api_ticket_inner(core, spec, ctx, workspace, prompt, allow_edits, None, None))
}

pub fn run_api_ticket_for_bot<'a>(
    core: &'a Arc<Core>,
    spec: &'a ApiSpec,
    ctx: &'a CallerCtx,
    workspace: &'a str,
    prompt: &'a str,
    allow_edits: bool,
    bot: Option<crate::bots::BotConfig>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(String, Value)>> + Send + 'a>> {
    Box::pin(async move {
        run_api_ticket_inner(core, spec, ctx, workspace, prompt, allow_edits, bot.as_ref(), None).await
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run_api_ticket_for_bot_stream<'a>(
    core: &'a Arc<Core>,
    spec: &'a ApiSpec,
    ctx: &'a CallerCtx,
    workspace: &'a str,
    prompt: &'a str,
    allow_edits: bool,
    bot: Option<crate::bots::BotConfig>,
    sink: Option<Arc<crate::stream::StreamSink>>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(String, Value)>> + Send + 'a>> {
    Box::pin(async move {
        run_api_ticket_inner(core, spec, ctx, workspace, prompt, allow_edits, bot.as_ref(), sink).await
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_api_ticket_inner(
    core: &Arc<Core>,
    spec: &ApiSpec,
    ctx: &CallerCtx,
    workspace: &str,
    prompt: &str,
    allow_edits: bool,
    bot: Option<&crate::bots::BotConfig>,
    sink: Option<Arc<crate::stream::StreamSink>>,
) -> Result<(String, Value)> {
    let _api = crate::wakers::acquire_api_permit().await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(crate::config::wake_timeout_secs().max(60)))
        .build()?;
    let schemas = all_tool_schemas(allow_edits);
    let bot_persona = bot
        .map(|b| crate::bots::prompt_section_for_task(b, (!workspace.is_empty()).then_some(workspace), prompt))
        .filter(|s| !s.is_empty());
    let mut system_prompt = format!(
        "You are @{} running inside AgentMux. Use the provided AgentMux (`mesh_*`) and workspace tools when needed, then return a concise final answer.\n{}",
        ctx.agent,
        if allow_edits {
            "You have edit permissions for this turn. NEVER run `git commit` or `git push`; leave all edits unstaged for user review in AgentMux Changes."
        } else {
            "This run is read-only: do not modify files."
        }
    );
    if let Some(p) = bot_persona {
        system_prompt.push_str("\n\n");
        system_prompt.push_str(&p);
    }

    let res = match spec.protocol {
        ApiProtocol::OpenAiChat => {
            run_openai_loop(core, &client, spec, ctx, workspace, &system_prompt, prompt, &schemas, allow_edits, bot, sink.as_ref()).await
        }
        ApiProtocol::AnthropicMessages => {
            run_anthropic_loop(core, &client, spec, ctx, workspace, &system_prompt, prompt, &schemas, allow_edits, bot, sink.as_ref()).await
        }
    };
    if let Some(s) = &sink {
        s.flush();
    }
    res
}

#[allow(clippy::too_many_arguments)]
async fn run_openai_loop(
    core: &Arc<Core>,
    client: &reqwest::Client,
    spec: &ApiSpec,
    ctx: &CallerCtx,
    ws: &str,
    system_prompt: &str,
    user_prompt: &str,
    schemas: &[Value],
    allow_edits: bool,
    bot: Option<&crate::bots::BotConfig>,
    sink: Option<&Arc<crate::stream::StreamSink>>,
) -> Result<(String, Value)> {
    let url = format!("{}/chat/completions", spec.base_url.trim_end_matches('/'));
    let oai_tools: Vec<Value> = schemas
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t["name"],
                    "description": t["description"],
                    "parameters": t["inputSchema"],
                }
            })
        })
        .collect();

    let mut messages = vec![
        json!({"role": "system", "content": system_prompt}),
        json!({"role": "user", "content": user_prompt}),
    ];
    let (mut total_in, mut total_cached, mut total_out) = (0i64, 0i64, 0i64);

    for _turn in 0..MAX_TURNS {
        let mut body = json!({
            "model": spec.model,
            "messages": messages,
            "tools": oai_tools,
            "stream": sink.is_some(),
        });
        if sink.is_some() {
            body["stream_options"] = json!({"include_usage": true});
        }
        if let Some(eff) = &spec.reasoning_effort {
            body["reasoning_effort"] = json!(eff);
        }
        let mut resp = apply_auth(client.post(&url).json(&body), spec).send().await?;
        let status = resp.status();
        let is_sse = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.contains("text/event-stream"));

        let (choice, turn_in, turn_cached, turn_out) = if status.is_success() && is_sse {
            let mut content_buf = String::new();
            let mut tool_calls: std::collections::BTreeMap<usize, (String, String, String)> =
                std::collections::BTreeMap::new();
            let mut sse_buf = String::new();
            let (mut ti, mut tc, mut to) = (0i64, 0i64, 0i64);

            while let Some(chunk) = resp.chunk().await? {
                sse_buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = sse_buf.find('\n') {
                    let line = sse_buf[..pos].trim_end_matches('\r').to_string();
                    sse_buf.drain(..=pos);
                    let Some(payload) = line.strip_prefix("data:").map(str::trim) else { continue };
                    if payload.is_empty() || payload == "[DONE]" {
                        continue;
                    }
                    let Ok(ev) = serde_json::from_str::<Value>(payload) else { continue };
                    if ev["usage"].is_object() {
                        ti = ev["usage"]["prompt_tokens"].as_i64().unwrap_or(ti);
                        tc = ev["usage"]["prompt_tokens_details"]["cached_tokens"].as_i64().unwrap_or(tc);
                        to = ev["usage"]["completion_tokens"].as_i64().unwrap_or(to);
                    }
                    let delta = &ev["choices"][0]["delta"];
                    if let Some(r) = delta["reasoning_content"]
                        .as_str()
                        .or_else(|| delta["reasoning"].as_str())
                    {
                        if !r.is_empty() {
                            if let Some(s) = sink {
                                s.push_delta(crate::stream::StreamKind::Thinking, r, None);
                            }
                        }
                    }
                    if let Some(c) = delta["content"].as_str() {
                        if !c.is_empty() {
                            content_buf.push_str(c);
                            if let Some(s) = sink {
                                s.push_delta(crate::stream::StreamKind::Text, c, None);
                            }
                        }
                    }
                    if let Some(tcs) = delta["tool_calls"].as_array() {
                        for tc_delta in tcs {
                            let idx = tc_delta["index"].as_u64().unwrap_or(0) as usize;
                            let entry = tool_calls.entry(idx).or_insert_with(|| (String::new(), String::new(), String::new()));
                            if let Some(id) = tc_delta["id"].as_str() {
                                entry.0.push_str(id);
                            }
                            if let Some(name) = tc_delta["function"]["name"].as_str() {
                                entry.1.push_str(name);
                            }
                            if let Some(args) = tc_delta["function"]["arguments"].as_str() {
                                entry.2.push_str(args);
                            }
                        }
                    }
                }
            }
            if let Some(s) = sink {
                s.flush();
            }
            let tc_json: Vec<Value> = tool_calls
                .into_values()
                .map(|(id, name, args)| {
                    json!({
                        "id": if id.is_empty() { "call_1".to_string() } else { id },
                        "type": "function",
                        "function": { "name": name, "arguments": args }
                    })
                })
                .collect();
            let mut msg = json!({ "role": "assistant", "content": content_buf });
            if !tc_json.is_empty() {
                msg["tool_calls"] = Value::Array(tc_json);
            }
            (msg, ti, tc, to)
        } else {
            let data: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                let msg = data["error"]["message"]
                    .as_str()
                    .or_else(|| data["message"].as_str())
                    .map(String::from)
                    .unwrap_or_else(|| format!("HTTP {status}: {data}"));
                bail!("{msg}");
            }
            let msg = data["choices"][0]["message"].clone();
            if let Some(s) = sink {
                if let Some(r) = msg["reasoning_content"].as_str().filter(|x| !x.is_empty()) {
                    s.push_delta(crate::stream::StreamKind::Thinking, r, None);
                }
                if let Some(c) = msg["content"].as_str().filter(|x| !x.is_empty()) {
                    s.push_delta(crate::stream::StreamKind::Text, c, None);
                }
                s.flush();
            }
            (
                msg,
                data["usage"]["prompt_tokens"].as_i64().unwrap_or(0),
                data["usage"]["prompt_tokens_details"]["cached_tokens"].as_i64().unwrap_or(0),
                data["usage"]["completion_tokens"].as_i64().unwrap_or(0),
            )
        };

        total_in += turn_in;
        total_cached += turn_cached;
        total_out += turn_out;

        let calls = choice["tool_calls"].as_array().cloned().unwrap_or_default();
        if calls.is_empty() {
            let text = choice["content"].as_str().unwrap_or("").trim().to_string();
            let usage = json!({"input": total_in, "cached": total_cached, "output": total_out});
            return Ok((text, usage));
        }
        messages.push(choice.clone());
        for tc in calls {
            let id = tc["id"].as_str().unwrap_or("call_1");
            let fname = tc["function"]["name"].as_str().unwrap_or("");
            if let Some(s) = sink {
                s.push_delta(crate::stream::StreamKind::Tool, &format!("Using {fname}"), Some(fname.to_string()));
            }
            let fargs: Value = tc["function"]["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| tc["function"]["arguments"].clone());
            let out = run_one_tool(core, ctx, ws, fname, &fargs, allow_edits, bot).await;
            messages.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": out,
            }));
        }
    }
    bail!("API tool loop exceeded {MAX_TURNS} turns without final answer")
}

#[allow(clippy::too_many_arguments)]
async fn run_anthropic_loop(
    core: &Arc<Core>,
    client: &reqwest::Client,
    spec: &ApiSpec,
    ctx: &CallerCtx,
    ws: &str,
    system_prompt: &str,
    user_prompt: &str,
    schemas: &[Value],
    allow_edits: bool,
    bot: Option<&crate::bots::BotConfig>,
    sink: Option<&Arc<crate::stream::StreamSink>>,
) -> Result<(String, Value)> {
    let base = spec.base_url.trim_end_matches('/');
    let url = if base.ends_with("/v1") {
        format!("{base}/messages")
    } else {
        format!("{base}/v1/messages")
    };
    let ant_tools: Vec<Value> = schemas
        .iter()
        .map(|t| {
            json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["inputSchema"],
            })
        })
        .collect();

    let mut messages = vec![json!({"role": "user", "content": user_prompt})];
    let (mut total_in, mut total_cached, mut total_out) = (0i64, 0i64, 0i64);

    for _turn in 0..MAX_TURNS {
        let body = json!({
            "model": spec.model,
            "max_tokens": 4096,
            "system": system_prompt,
            "messages": messages,
            "tools": ant_tools,
            "stream": sink.is_some(),
        });
        let req = apply_auth(
            client.post(&url).header("anthropic-version", "2023-06-01").json(&body),
            spec,
        );
        let mut resp = req.send().await?;
        let status = resp.status();
        let is_sse = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.contains("text/event-stream"));

        let (content, turn_in, turn_cached, turn_out) = if status.is_success() && is_sse {
            let mut blocks: std::collections::BTreeMap<usize, Value> = std::collections::BTreeMap::new();
            let mut tool_json_bufs: std::collections::BTreeMap<usize, String> = std::collections::BTreeMap::new();
            let mut sse_buf = String::new();
            let (mut ti, mut tc, mut to) = (0i64, 0i64, 0i64);

            while let Some(chunk) = resp.chunk().await? {
                sse_buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = sse_buf.find('\n') {
                    let line = sse_buf[..pos].trim_end_matches('\r').to_string();
                    sse_buf.drain(..=pos);
                    let Some(payload) = line.strip_prefix("data:").map(str::trim) else { continue };
                    if payload.is_empty() {
                        continue;
                    }
                    let Ok(ev) = serde_json::from_str::<Value>(payload) else { continue };
                    match ev["type"].as_str() {
                        Some("message_start") => {
                            let u = &ev["message"]["usage"];
                            ti = u["input_tokens"].as_i64().unwrap_or(ti);
                            tc = u["cache_read_input_tokens"].as_i64().unwrap_or(tc);
                        }
                        Some("message_delta") => {
                            to = ev["usage"]["output_tokens"].as_i64().unwrap_or(to);
                        }
                        Some("content_block_start") => {
                            let idx = ev["index"].as_u64().unwrap_or(0) as usize;
                            let cb = ev["content_block"].clone();
                            if cb["type"] == "tool_use" {
                                let name = cb["name"].as_str().unwrap_or("tool");
                                if let Some(s) = sink {
                                    s.push_delta(crate::stream::StreamKind::Tool, &format!("Using {name}"), Some(name.to_string()));
                                }
                                tool_json_bufs.insert(idx, String::new());
                            }
                            blocks.insert(idx, cb);
                        }
                        Some("content_block_delta") => {
                            let idx = ev["index"].as_u64().unwrap_or(0) as usize;
                            let d = &ev["delta"];
                            match d["type"].as_str() {
                                Some("thinking_delta") => {
                                    if let Some(t) = d["thinking"].as_str() {
                                        if let Some(b) = blocks.get_mut(&idx) {
                                            let prev = b["thinking"].as_str().unwrap_or("").to_string();
                                            b["thinking"] = json!(format!("{prev}{t}"));
                                        }
                                        if let Some(s) = sink {
                                            s.push_delta(crate::stream::StreamKind::Thinking, t, None);
                                        }
                                    }
                                }
                                Some("text_delta") => {
                                    if let Some(t) = d["text"].as_str() {
                                        if let Some(b) = blocks.get_mut(&idx) {
                                            let prev = b["text"].as_str().unwrap_or("").to_string();
                                            b["text"] = json!(format!("{prev}{t}"));
                                        }
                                        if let Some(s) = sink {
                                            s.push_delta(crate::stream::StreamKind::Text, t, None);
                                        }
                                    }
                                }
                                Some("input_json_delta") => {
                                    if let Some(part) = d["partial_json"].as_str() {
                                        tool_json_bufs.entry(idx).or_default().push_str(part);
                                    }
                                }
                                _ => {}
                            }
                        }
                        Some("content_block_stop") => {
                            let idx = ev["index"].as_u64().unwrap_or(0) as usize;
                            if let Some(raw_json) = tool_json_bufs.remove(&idx) {
                                if let Some(b) = blocks.get_mut(&idx) {
                                    if !raw_json.trim().is_empty() {
                                        if let Ok(parsed) = serde_json::from_str::<Value>(&raw_json) {
                                            b["input"] = parsed;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(s) = sink {
                s.flush();
            }
            (blocks.into_values().collect::<Vec<_>>(), ti, tc, to)
        } else {
            let data: Value = resp.json().await.unwrap_or(Value::Null);
            if !status.is_success() {
                let msg = data["error"]["message"]
                    .as_str()
                    .or_else(|| data["message"].as_str())
                    .map(String::from)
                    .unwrap_or_else(|| format!("HTTP {status}: {data}"));
                bail!("{msg}");
            }
            let content = data["content"].as_array().cloned().unwrap_or_default();
            if let Some(s) = sink {
                for b in &content {
                    if b["type"] == "thinking" {
                        if let Some(t) = b["thinking"].as_str() {
                            s.push_delta(crate::stream::StreamKind::Thinking, t, None);
                        }
                    } else if b["type"] == "text" {
                        if let Some(t) = b["text"].as_str() {
                            s.push_delta(crate::stream::StreamKind::Text, t, None);
                        }
                    }
                }
                s.flush();
            }
            (
                content,
                data["usage"]["input_tokens"].as_i64().unwrap_or(0),
                data["usage"]["cache_read_input_tokens"].as_i64().unwrap_or(0),
                data["usage"]["output_tokens"].as_i64().unwrap_or(0),
            )
        };

        total_in += turn_in;
        total_cached += turn_cached;
        total_out += turn_out;

        let tool_uses: Vec<&Value> = content.iter().filter(|b| b["type"] == "tool_use").collect();
        if tool_uses.is_empty() {
            let text: String = content
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string();
            let usage = json!({"input": total_in, "cached": total_cached, "output": total_out});
            return Ok((text, usage));
        }

        messages.push(json!({"role": "assistant", "content": content}));
        let mut results = Vec::new();
        for tu in tool_uses {
            let id = tu["id"].as_str().unwrap_or("tool_1");
            let name = tu["name"].as_str().unwrap_or("");
            if let Some(s) = sink {
                s.push_delta(crate::stream::StreamKind::Tool, &format!("Using {name}"), Some(name.to_string()));
            }
            let input = &tu["input"];
            let out = run_one_tool(core, ctx, ws, name, input, allow_edits, bot).await;
            results.push(json!({
                "type": "tool_result",
                "tool_use_id": id,
                "content": out,
            }));
        }
        messages.push(json!({"role": "user", "content": results}));
    }
    bail!("Anthropic API tool loop exceeded {MAX_TURNS} turns without final answer")
}
