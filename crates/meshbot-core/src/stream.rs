//! Common live-streaming normalizer and coalesced event emitter across ALL providers
//! (Claude Code, Cursor, Gemini, ChatGPT/Codex, Hermes, OpenCode, API Runner, generic CLIs).
//!
//! Emits normalized `"ticket_stream"` events via `Core::emit` so both Desktop Tauri and Web SSE
//! display live thinking, tool calls, and text tokens before the final `a2a_reply` lands.

use crate::core::Core;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FLUSH_INTERVAL: Duration = Duration::from_millis(60);
const FLUSH_CHARS: usize = 80;
const MAX_LINE_STATUS_CHARS: usize = 180;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Thinking,
    Tool,
    Text,
    Status,
}

impl StreamKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            StreamKind::Thinking => "thinking",
            StreamKind::Tool => "tool",
            StreamKind::Text => "text",
            StreamKind::Status => "status",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedChunk {
    pub kind: StreamKind,
    pub delta: String,
    pub tool: Option<String>,
}

#[derive(Default)]
pub struct StreamParserState {
    pub family: String,
    pub saw_claude_partial: bool,
    pub prev_cursor_assistant: String,
    pub prev_cursor_thinking: String,
    pub prev_gemini_assistant: String,
}

impl StreamParserState {
    pub fn new(family: &str) -> Self {
        Self {
            family: family.to_string(),
            ..Default::default()
        }
    }

    /// Normalize one stdout line from any CLI provider into common `NormalizedChunk` events.
    pub fn parse_stdout_line(&mut self, line: &str) -> Vec<NormalizedChunk> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            match self.family.as_str() {
                "claude" => return self.parse_claude(&v),
                "cursor" => return self.parse_cursor(&v),
                "gemini" => return self.parse_gemini(&v),
                "chatgpt" => return self.parse_codex(&v),
                "hermes" => return self.parse_hermes(&v),
                _ => {
                    if let Some(t) = v["text"].as_str().or_else(|| v["message"].as_str()) {
                        if !t.trim().is_empty() {
                            return vec![NormalizedChunk {
                                kind: StreamKind::Text,
                                delta: t.to_string(),
                                tool: None,
                            }];
                        }
                    }
                    return Vec::new();
                }
            }
        }

        // Non-JSON stdout fallback (OpenCode, custom manifests, or plain-text CLIs)
        let clean = crate::wakers::strip_ansi(trimmed);
        if clean.is_empty() {
            return Vec::new();
        }
        vec![NormalizedChunk {
            kind: StreamKind::Text,
            delta: format!("{clean}\n"),
            tool: None,
        }]
    }

    pub fn parse_stderr_line(&self, line: &str) -> Option<NormalizedChunk> {
        let clean = crate::wakers::strip_ansi(line.trim());
        if clean.is_empty() || clean.len() < 3 {
            return None;
        }
        let low = clean.to_lowercase();
        if low.starts_with("experimentalwarning") || low.starts_with("(node:") {
            return None;
        }
        Some(NormalizedChunk {
            kind: StreamKind::Status,
            delta: clip_chars(&clean, MAX_LINE_STATUS_CHARS),
            tool: None,
        })
    }

    fn parse_claude(&mut self, v: &Value) -> Vec<NormalizedChunk> {
        let mut out = Vec::new();
        match v["type"].as_str() {
            Some("stream_event") => {
                let ev = &v["event"];
                match ev["type"].as_str() {
                    Some("content_block_start") => {
                        let cb = &ev["content_block"];
                        if cb["type"].as_str() == Some("tool_use") {
                            let name = cb["name"].as_str().unwrap_or("tool").to_string();
                            self.saw_claude_partial = true;
                            out.push(NormalizedChunk {
                                kind: StreamKind::Tool,
                                delta: format!("Using {name}"),
                                tool: Some(name),
                            });
                        }
                    }
                    Some("content_block_delta") => {
                        let d = &ev["delta"];
                        match d["type"].as_str() {
                            Some("thinking_delta") => {
                                if let Some(t) = d["thinking"].as_str() {
                                    if !t.is_empty() {
                                        self.saw_claude_partial = true;
                                        out.push(NormalizedChunk {
                                            kind: StreamKind::Thinking,
                                            delta: t.to_string(),
                                            tool: None,
                                        });
                                    }
                                }
                            }
                            Some("text_delta") => {
                                if let Some(t) = d["text"].as_str() {
                                    if !t.is_empty() {
                                        self.saw_claude_partial = true;
                                        out.push(NormalizedChunk {
                                            kind: StreamKind::Text,
                                            delta: t.to_string(),
                                            tool: None,
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            Some("assistant") => {
                // If partial stream_events already carried this turn's blocks, skip duplicate full snapshot
                if self.saw_claude_partial {
                    self.saw_claude_partial = false;
                    return out;
                }
                if let Some(arr) = v["message"]["content"].as_array() {
                    for b in arr {
                        match b["type"].as_str() {
                            Some("thinking") => {
                                if let Some(t) = b["thinking"].as_str() {
                                    if !t.is_empty() {
                                        out.push(NormalizedChunk {
                                            kind: StreamKind::Thinking,
                                            delta: t.to_string(),
                                            tool: None,
                                        });
                                    }
                                }
                            }
                            Some("tool_use") => {
                                let name = b["name"].as_str().unwrap_or("tool").to_string();
                                out.push(NormalizedChunk {
                                    kind: StreamKind::Tool,
                                    delta: format!("Using {name}"),
                                    tool: Some(name),
                                });
                            }
                            Some("text") => {
                                if let Some(t) = b["text"].as_str() {
                                    if !t.is_empty() {
                                        out.push(NormalizedChunk {
                                            kind: StreamKind::Text,
                                            delta: t.to_string(),
                                            tool: None,
                                        });
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn parse_cursor(&mut self, v: &Value) -> Vec<NormalizedChunk> {
        let mut out = Vec::new();
        match v["type"].as_str() {
            Some("thinking") => {
                let txt = v["text"].as_str().unwrap_or("");
                if !txt.is_empty() {
                    let delta = if v["subtype"].as_str() == Some("delta") {
                        txt.to_string()
                    } else {
                        diff_cumulative(&mut self.prev_cursor_thinking, txt)
                    };
                    if !delta.is_empty() {
                        out.push(NormalizedChunk {
                            kind: StreamKind::Thinking,
                            delta,
                            tool: None,
                        });
                    }
                }
            }
            Some("tool_call") => {
                if v["subtype"].as_str() != Some("completed") {
                    if let Some((tool_name, summary)) = describe_cursor_tool_call(&v["tool_call"]) {
                        out.push(NormalizedChunk {
                            kind: StreamKind::Tool,
                            delta: summary,
                            tool: Some(tool_name),
                        });
                    }
                }
            }
            Some("assistant") => {
                let txt = extract_content_text(&v["message"]);
                if !txt.is_empty() {
                    let is_delta = v["subtype"].as_str() == Some("delta")
                        || v["delta"].as_bool() == Some(true)
                        || v["timestamp_ms"].is_number();
                    let delta = if is_delta && !txt.starts_with(&self.prev_cursor_assistant) {
                        self.prev_cursor_assistant.push_str(&txt);
                        txt
                    } else {
                        diff_cumulative(&mut self.prev_cursor_assistant, &txt)
                    };
                    if !delta.is_empty() {
                        out.push(NormalizedChunk {
                            kind: StreamKind::Text,
                            delta,
                            tool: None,
                        });
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn parse_gemini(&mut self, v: &Value) -> Vec<NormalizedChunk> {
        let mut out = Vec::new();
        match v["type"].as_str() {
            Some("thought") | Some("thinking") => {
                let txt = v["content"]
                    .as_str()
                    .or_else(|| v["text"].as_str())
                    .unwrap_or("");
                if !txt.is_empty() {
                    out.push(NormalizedChunk {
                        kind: StreamKind::Thinking,
                        delta: txt.to_string(),
                        tool: None,
                    });
                }
            }
            Some("tool_use") => {
                let name = v["tool_name"]
                    .as_str()
                    .or_else(|| v["name"].as_str())
                    .unwrap_or("tool")
                    .to_string();
                out.push(NormalizedChunk {
                    kind: StreamKind::Tool,
                    delta: format!("Using {name}"),
                    tool: Some(name),
                });
            }
            Some("message") => {
                if v["role"].as_str() == Some("assistant") {
                    let txt = v["content"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| extract_content_text(v));
                    if !txt.is_empty() {
                        let is_delta = v["delta"].as_bool() == Some(true);
                        let delta = if is_delta {
                            self.prev_gemini_assistant.push_str(&txt);
                            txt
                        } else {
                            diff_cumulative(&mut self.prev_gemini_assistant, &txt)
                        };
                        if !delta.is_empty() {
                            out.push(NormalizedChunk {
                                kind: StreamKind::Text,
                                delta,
                                tool: None,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn parse_codex(&mut self, v: &Value) -> Vec<NormalizedChunk> {
        let mut out = Vec::new();
        let kind = v["type"].as_str().unwrap_or("");
        if kind != "item.started" && kind != "item.completed" {
            return out;
        }
        let item = &v["item"];
        match item["type"].as_str() {
            Some("reasoning") => {
                if let Some(t) = item["text"].as_str().filter(|s| !s.is_empty()) {
                    out.push(NormalizedChunk {
                        kind: StreamKind::Thinking,
                        delta: format!("{t}\n"),
                        tool: None,
                    });
                }
            }
            Some("command_execution") if kind == "item.started" => {
                let cmd = item["command"].as_str().unwrap_or("command");
                out.push(NormalizedChunk {
                    kind: StreamKind::Tool,
                    delta: format!("shell: {}", clip_chars(cmd, 80)),
                    tool: Some("shell".to_string()),
                });
            }
            Some("mcp_tool_call") if kind == "item.started" => {
                let t = item["tool"].as_str().unwrap_or("mcp");
                out.push(NormalizedChunk {
                    kind: StreamKind::Tool,
                    delta: format!("mcp: {t}"),
                    tool: Some(t.to_string()),
                });
            }
            Some("file_change") => {
                out.push(NormalizedChunk {
                    kind: StreamKind::Tool,
                    delta: "Editing files".to_string(),
                    tool: Some("edit".to_string()),
                });
            }
            Some("agent_message") if kind == "item.completed" => {
                if let Some(t) = item["text"].as_str().filter(|s| !s.is_empty()) {
                    out.push(NormalizedChunk {
                        kind: StreamKind::Text,
                        delta: t.to_string(),
                        tool: None,
                    });
                }
            }
            _ => {}
        }
        out
    }

    fn parse_hermes(&mut self, v: &Value) -> Vec<NormalizedChunk> {
        let mut out = Vec::new();
        match v["type"].as_str() {
            Some("thinking") | Some("reasoning") => {
                if let Some(t) = v["text"].as_str().or_else(|| v["content"].as_str()) {
                    if !t.is_empty() {
                        out.push(NormalizedChunk {
                            kind: StreamKind::Thinking,
                            delta: t.to_string(),
                            tool: None,
                        });
                    }
                }
            }
            Some("tool") | Some("tool_call") | Some("tool_use") => {
                let name = v["name"]
                    .as_str()
                    .or_else(|| v["tool"].as_str())
                    .unwrap_or("tool")
                    .to_string();
                out.push(NormalizedChunk {
                    kind: StreamKind::Tool,
                    delta: format!("Using {name}"),
                    tool: Some(name),
                });
            }
            Some("text") => {
                if let Some(t) = v["text"].as_str() {
                    if !t.is_empty() {
                        out.push(NormalizedChunk {
                            kind: StreamKind::Text,
                            delta: t.to_string(),
                            tool: None,
                        });
                    }
                }
            }
            _ => {}
        }
        out
    }
}

fn diff_cumulative(prev: &mut String, next: &str) -> String {
    if prev.is_empty() {
        *prev = next.to_string();
        return next.to_string();
    }
    if next.starts_with(prev.as_str()) {
        let delta = next[prev.len()..].to_string();
        *prev = next.to_string();
        return delta;
    }
    // Non-cumulative standalone chunk
    prev.push_str(next);
    next.to_string()
}

pub fn extract_content_text(v: &Value) -> String {
    if let Some(s) = v["content"].as_str() {
        return s.to_string();
    }
    if let Some(arr) = v["content"].as_array() {
        return arr
            .iter()
            .filter_map(|p| {
                if p["type"].as_str().is_none_or(|t| t == "text" || t == "output_text") {
                    p["text"].as_str()
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}

fn describe_cursor_tool_call(tc: &Value) -> Option<(String, String)> {
    let obj = tc.as_object()?;
    for (k, val) in obj {
        let label = match k.as_str() {
            "readToolCall" => {
                let p = val["args"]["path"].as_str().unwrap_or("");
                ("Read".to_string(), if p.is_empty() { "Read file".into() } else { format!("Read {p}") })
            }
            "editToolCall" | "writeToolCall" => {
                let p = val["args"]["path"].as_str().unwrap_or("");
                ("Edit".to_string(), if p.is_empty() { "Edit file".into() } else { format!("Edit {p}") })
            }
            "shellToolCall" => {
                let c = val["args"]["command"].as_str().unwrap_or("");
                ("Shell".to_string(), if c.is_empty() { "Run shell".into() } else { format!("Shell: {}", clip_chars(c, 70)) })
            }
            "grepToolCall" | "globToolCall" => {
                let pat = val["args"]["pattern"].as_str().unwrap_or("");
                ("Search".to_string(), if pat.is_empty() { "Search workspace".into() } else { format!("Search {pat}") })
            }
            "mcpToolCall" => {
                let tool = val["args"]["toolName"]
                    .as_str()
                    .or_else(|| val["args"]["name"].as_str())
                    .unwrap_or("mcp");
                (tool.to_string(), format!("MCP: {tool}"))
            }
            _ => continue,
        };
        return Some(label);
    }
    if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
        return Some((name.to_string(), format!("Using {name}")));
    }
    None
}

fn clip_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let taken: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{taken}…")
}

struct SinkState {
    parser: StreamParserState,
    thinking_buf: String,
    text_buf: String,
    last_flush: Instant,
    heartbeat: Option<Instant>,
    reads: usize,
    searches: usize,
    edits: usize,
    commands: usize,
    other_tools: usize,
    tool_items: Vec<String>,
}

/// Coalesced live stream sink attached to a running ticket.
pub struct StreamSink {
    core: Arc<Core>,
    ticket_id: String,
    session_id: String,
    agent: String,
    provider: String,
    state: Mutex<SinkState>,
}

impl StreamSink {
    pub fn new(
        core: Arc<Core>,
        ticket_id: impl Into<String>,
        session_id: impl Into<String>,
        agent: impl Into<String>,
        provider: impl Into<String>,
    ) -> Arc<Self> {
        let prov = provider.into();
        let fam = crate::providers::family_of(&prov).to_string();
        Arc::new(Self {
            core,
            ticket_id: ticket_id.into(),
            session_id: session_id.into(),
            agent: agent.into(),
            provider: prov,
            state: Mutex::new(SinkState {
                parser: StreamParserState::new(&fam),
                thinking_buf: String::new(),
                text_buf: String::new(),
                last_flush: Instant::now(),
                heartbeat: None,
                reads: 0,
                searches: 0,
                edits: 0,
                commands: 0,
                other_tools: 0,
                tool_items: Vec::new(),
            }),
        })
    }

    fn heartbeat(&self) {
        let mut state = self.state.lock().unwrap();
        let interval = std::time::Duration::from_secs(crate::config::wake_timeout_secs().min(10)) / 2;
        if state.heartbeat.is_none_or(|t| t.elapsed() >= interval) {
            state.heartbeat = Some(Instant::now());
            drop(state);
            let _ = self.core.vault.touch_ticket_activity(&self.ticket_id);
        }
    }

    pub fn activity_age(&self) -> Option<std::time::Duration> {
        self.core.vault.activity_age(&self.ticket_id).ok()
    }

    fn record_files(&self, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        let mut paths = Vec::new();
        if let Some(calls) = v["tool_call"].as_object() {
            for args in calls.values() {
                if let Some(p) = args["args"]["path"].as_str() { paths.push(p); }
            }
        }
        if let Some(blocks) = v["message"]["content"].as_array() {
            for block in blocks {
                if block["type"] == "tool_use" {
                    if let Some(p) = block["input"]["file_path"].as_str() { paths.push(p); }
                }
            }
        }
        if let Some(p) = v["parameters"]["file_path"].as_str() { paths.push(p); }
        if paths.is_empty() { return; }
        let vault = &self.core.vault;
        let Ok(Some(room_id)) = vault.session_room(&self.session_id) else { return };
        let Ok(Some(room)) = vault.room(&room_id) else { return };
        let root = crate::knowledge::workspace(vault,&self.session_id,room["workspacePath"].as_str().unwrap_or(""));
        for path in paths {
            let _ = crate::knowledge::file(vault,&self.session_id,&root,path,&self.agent,Some(&self.ticket_id));
        }
    }

    pub fn on_stdout_line(&self, line: &str) {
        self.heartbeat();
        self.record_files(line);
        let chunks = {
            let mut st = self.state.lock().unwrap();
            st.parser.parse_stdout_line(line)
        };
        self.push_chunks(chunks);
    }

    pub fn on_stderr_line(&self, line: &str) {
        self.heartbeat();
        let chunk = {
            let st = self.state.lock().unwrap();
            st.parser.parse_stderr_line(line)
        };
        if let Some(c) = chunk {
            self.push_chunks(vec![c]);
        }
    }

    pub fn push_delta(&self, kind: StreamKind, delta: &str, tool: Option<String>) {
        self.heartbeat();
        if delta.is_empty() && tool.is_none() {
            return;
        }
        self.push_chunks(vec![NormalizedChunk {
            kind,
            delta: delta.to_string(),
            tool,
        }]);
    }

    pub fn push_chunks(&self, chunks: Vec<NormalizedChunk>) {
        let mut immediate: Vec<NormalizedChunk> = Vec::new();
        {
            let mut st = self.state.lock().unwrap();
            for c in chunks {
                match c.kind {
                    StreamKind::Thinking => st.thinking_buf.push_str(&c.delta),
                    StreamKind::Text => st.text_buf.push_str(&c.delta),
                    StreamKind::Tool | StreamKind::Status => {
                        if c.kind == StreamKind::Tool {
                            let label = if c.delta.is_empty() {
                                c.tool.clone().unwrap_or_else(|| "tool".into())
                            } else {
                                c.delta.clone()
                            };
                            let low = format!(
                                "{} {}",
                                c.tool.as_deref().unwrap_or(""),
                                label
                            )
                            .to_lowercase();
                            if low.contains("read") || low.contains("view") {
                                st.reads += 1;
                            } else if low.contains("search")
                                || low.contains("grep")
                                || low.contains("glob")
                                || low.contains("find")
                            {
                                st.searches += 1;
                            } else if low.contains("edit")
                                || low.contains("write")
                                || low.contains("replace")
                            {
                                st.edits += 1;
                            } else if low.contains("shell")
                                || low.contains("bash")
                                || low.contains("run")
                            {
                                st.commands += 1;
                            } else {
                                st.other_tools += 1;
                            }
                            if st.tool_items.len() < 32
                                && st.tool_items.last().map(String::as_str) != Some(label.as_str())
                            {
                                st.tool_items.push(label);
                            }
                        }
                        Self::drain_buffers_locked(&self.core, &self.ticket_id, &self.session_id, &self.agent, &self.provider, &mut st);
                        immediate.push(c);
                    }
                }
            }
            if st.last_flush.elapsed() >= FLUSH_INTERVAL
                || st.thinking_buf.chars().count() >= FLUSH_CHARS
                || st.text_buf.chars().count() >= FLUSH_CHARS
            {
                Self::drain_buffers_locked(&self.core, &self.ticket_id, &self.session_id, &self.agent, &self.provider, &mut st);
            }
        }
        for c in immediate {
            self.emit_one(c.kind.as_str(), &c.delta, c.tool.as_deref());
        }
    }

    pub fn flush(&self) {
        let mut st = self.state.lock().unwrap();
        Self::drain_buffers_locked(&self.core, &self.ticket_id, &self.session_id, &self.agent, &self.provider, &mut st);
    }

    pub fn activity_summary(&self) -> Option<Value> {
        let st = self.state.lock().unwrap();
        let total = st.reads + st.searches + st.edits + st.commands + st.other_tools;
        if total == 0 {
            return None;
        }
        Some(json!({
            "reads": st.reads,
            "searches": st.searches,
            "edits": st.edits,
            "commands": st.commands,
            "other": st.other_tools,
            "items": st.tool_items,
        }))
    }

    fn drain_buffers_locked(
        core: &Core,
        ticket_id: &str,
        session_id: &str,
        agent: &str,
        provider: &str,
        st: &mut SinkState,
    ) {
        if !st.thinking_buf.is_empty() {
            let d = std::mem::take(&mut st.thinking_buf);
            core.emit(
                "ticket_stream",
                json!({
                    "ticketId": ticket_id,
                    "sessionId": session_id,
                    "agent": agent,
                    "provider": provider,
                    "kind": "thinking",
                    "delta": d,
                }),
            );
        }
        if !st.text_buf.is_empty() {
            let d = std::mem::take(&mut st.text_buf);
            core.emit(
                "ticket_stream",
                json!({
                    "ticketId": ticket_id,
                    "sessionId": session_id,
                    "agent": agent,
                    "provider": provider,
                    "kind": "text",
                    "delta": d,
                }),
            );
        }
        st.last_flush = Instant::now();
    }

    fn emit_one(&self, kind: &str, delta: &str, tool: Option<&str>) {
        self.core.emit(
            "ticket_stream",
            json!({
                "ticketId": self.ticket_id,
                "sessionId": self.session_id,
                "agent": self.agent,
                "provider": self.provider,
                "kind": kind,
                "delta": delta,
                "tool": tool,
            }),
        );
    }
}
