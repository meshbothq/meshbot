mod common;

use common::setup;
use meshbot_core::{gateway::REMOTE_TOOLS, mcp, snapshot, worktree, AskOpts, CallerCtx};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

static E2E_LOCK: Mutex<()> = Mutex::const_new(());

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "git {:?} in {} failed: {}",
        args,
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

async fn fake_webhook_server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_bg = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { break };
            let seen_req = seen_bg.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32768];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                seen_req.lock().await.push(raw);
                let body = r#"{"runUuid":"run-e2e-1"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (
        format!("http://127.0.0.1:{}/automations/webhook/e2e-routine", addr.port()),
        seen,
    )
}

#[tokio::test]
async fn full_lifecycle_ask_timeout_resend_stream_plan_claude_execute_commit_push() {
    let _g = E2E_LOCK.lock().await;
    let (core, ws) = setup("e2e-lifecycle");
    let root = ws.parent().unwrap().to_path_buf();
    let home = root.join("home");
    let bin_dir = root.join("bin");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin_dir).unwrap();

    // Initialize git repo + bare origin remote for Commit & Push verification
    let bare = root.join("origin.git");
    git_in(&root, &["init", "--bare", "-b", "main", bare.to_str().unwrap()]);
    git_in(&ws, &["init", "-b", "main"]);
    git_in(&ws, &["config", "user.email", "e2e@meshbot.dev"]);
    git_in(&ws, &["config", "user.name", "MeshBot E2E"]);
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(ws.join("src/products.tsx"), "export function Products() { return null; }\n").unwrap();
    git_in(&ws, &["add", "."]);
    git_in(&ws, &["commit", "-m", "initial"]);
    git_in(&ws, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git_in(&ws, &["push", "-u", "origin", "main"]);

    // Fake `claude` CLI: asserts `--permission-mode bypassPermissions` when editing,
    // emits stream-json thinking + tool_use + text_delta + result, and edits `src/products.tsx`.
    let claude_bin = bin_dir.join("claude");
    let claude_args_log = root.join("claude-args.log");
    let ws_str = ws.to_string_lossy().to_string();
    std::fs::write(
        &claude_bin,
        format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> "{args_log}"
case "$*" in
  *"--permission-mode bypassPermissions"*)
    printf '%s\n' "// updated with loading state" >> "{ws}/src/products.tsx"
    printf '%s\n' '{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"thinking_delta","thinking":"Inspecting Products component..."}}}}}}'
    printf '%s\n' '{{"type":"stream_event","event":{{"type":"content_block_start","content_block":{{"type":"tool_use","name":"Edit"}}}}}}'
    printf '%s\n' '{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"Implemented loading spinner in Products."}}}}}}'
    printf '%s\n' '{{"type":"result","subtype":"success","session_id":"cl-e2e-1","result":"Implemented loading spinner in Products.\nAGENTMUX-RESULT {{\"outcome\":\"fixed\",\"verification\":\"tested\",\"summary\":\"Added loading state\",\"evidence\":{{\"files_changed\":[\"src/products.tsx\"]}}}}","usage":{{"input_tokens":50,"output_tokens":20}}}}'
    ;;
  *)
    echo "expected bypassPermissions on edit run: $*" >&2
    exit 1
    ;;
esac
"#,
            args_log = claude_args_log.display(),
            ws = ws_str,
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&claude_bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let prev_path = std::env::var("PATH").unwrap_or_default();
    unsafe {
        std::env::set_var("MESHBOT_HOME", &home);
        std::env::set_var("AGENTMUX_HOME", &home);
        std::env::set_var("MESHBOT_SKIP_PREFLIGHT_PING", "1");
        std::env::set_var("MESHBOT_WAKE_TIMEOUT_SECS", "2");
        std::env::set_var("MESHBOT_SECRET_GROK_WEBHOOK_KEY_SENIOR_DEVELOPER_BOT", "test-wh-key");
        std::env::set_var("PATH", format!("{}:{prev_path}", bin_dir.display()));
    }

    let (wh_url, seen_wh) = fake_webhook_server().await;
    let v = &core.vault;
    let bot_id = v.add_bot("Senior Developer Bot").unwrap();
    assert_eq!(bot_id, "grok:senior-developer-bot");
    v.seed_default_bots().unwrap();

    // Register Senior Developer Bot (`grok:senior-developer-bot`) webhook
    v.set_wake_kind(&bot_id, "webhook").unwrap();
    v.set_setting(&format!("webhook.{bot_id}.url"), &wh_url).unwrap();

    let room_id = v.ensure_room_only(&ws_str, "monorepo").unwrap();
    v.set_allow_edits(&room_id, true).unwrap();
    let sess = v.new_session(&room_id, "udbhabon admin panel improvements").unwrap();

    // Subscribe to live MuxEvents to monitor `ticket_stream` logs + `plan` + `ticket` events
    let mut rx = core.subscribe();
    let captured_streams = Arc::new(Mutex::new(Vec::<Value>::new()));
    let cap_bg = captured_streams.clone();
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if ev["kind"] == "ticket_stream" {
                cap_bg.lock().await.push(ev["data"].clone());
            }
        }
    });

    // 1. User asks Senior Developer Bot -> webhook accepted, no reply -> watchdog expires it!
    let t1 = core
        .start_ticket_with(
            &CallerCtx { agent: "user".into(), cwd: ws_str.clone(), hop: 0, parent: None },
            Some(&room_id),
            Some(&sess),
            "grok:senior-developer-bot",
            "Find missing loading states in udbhabon admin and make a plan.",
            None,
            &AskOpts { profile_confirmed: true, plan_mode: true, ..Default::default() },
        )
        .unwrap();
    let expired = core.wait_ticket(&t1, 8).await.unwrap();
    assert_eq!(expired["status"], "expired", "{expired}");
    assert_eq!(seen_wh.lock().await.len(), 1);

    // Verify Vault::messages() carries `ticketStatus: "expired"` on BOTH ask & system notice
    let msgs_after_timeout = v.messages(&sess).unwrap();
    assert!(
        msgs_after_timeout
            .iter()
            .any(|m| m["type"] == "a2a_request" && m["ticketId"] == t1 && m["ticketStatus"] == "expired"),
        "expected a2a_request with ticketStatus=expired: {msgs_after_timeout:?}"
    );
    assert!(
        msgs_after_timeout
            .iter()
            .any(|m| m["type"] == "system" && m["ticketId"] == t1 && m["ticketStatus"] == "expired"),
        "expected system notice with ticketStatus=expired: {msgs_after_timeout:?}"
    );

    // 2. Click `Resend` (`retry_ticket`) on the timed-out ticket -> streams progress + creates plan + replies
    let t2 = core.retry_ticket(&t1, None, None).await.unwrap();
    assert_ne!(t2, t1);
    for _ in 0..40 {
        if seen_wh.lock().await.len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(seen_wh.lock().await.len(), 2);

    // Simulate Senior Developer Bot streaming progress, creating plan, and replying over remote MCP
    let remote_ctx = CallerCtx {
        agent: "grok:senior-developer-bot".into(),
        cwd: ws_str.clone(),
        hop: 1,
        parent: Some(t2.clone()),
    };
    let prog_req = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {
            "name": "mesh_progress",
            "arguments": {
                "ticket": t2,
                "status": "Scanning udbhabon admin forms & tables…",
                "thought": "Checking button loading props and CustomTable states."
            }
        }
    });
    mcp::handle_scoped(&core, &remote_ctx, prog_req, Some(REMOTE_TOOLS)).await.unwrap();

    let plan_req = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "mesh_create_plan",
            "arguments": {
                "session": sess,
                "title": "Udbhabon Admin Loading States",
                "overview": "Add loading spinners across buttons and tables",
                "body_md": "## Goal\nAdd loading indicators to Products table and action buttons.",
                "goals": ["Show button loading spinners", "Show table loading state"],
                "todos": [
                    {"id": "todo-1", "content": "Add loading spinner to src/products.tsx", "status": "pending"}
                ]
            }
        }
    });
    let plan_resp = mcp::handle_scoped(&core, &remote_ctx, plan_req, Some(REMOTE_TOOLS)).await.unwrap();
    let plan_text = plan_resp["result"]["content"][0]["text"].as_str().unwrap();
    let plan_json: Value = serde_json::from_str(plan_text).unwrap();
    let plan_id = plan_json["planId"].as_str().unwrap().to_string();

    let reply_req = json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {
            "name": "mesh_reply",
            "arguments": {
                "ticket": t2,
                "text": "Created the Udbhabon Admin Loading States plan."
            }
        }
    });
    mcp::handle_scoped(&core, &remote_ctx, reply_req, Some(REMOTE_TOOLS)).await.unwrap();
    let t2_done = core.wait_ticket(&t2, 5).await.unwrap();
    assert_eq!(t2_done["status"], "answered");

    // 3. Execute the approved plan using Claude (`allow_edits = true`, inplace snapshot)
    let exec_res = core
        .execute_plan_with_mode(
            &CallerCtx { agent: "user".into(), cwd: ws_str.clone(), hop: 0, parent: None },
            &plan_id,
            Some("claude"),
            Some("claude-opus-5-5"),
            Some("high"),
            None,
            "inplace",
            0,
        )
        .await
        .unwrap();
    let t_exec = exec_res["ticket"].as_str().unwrap().to_string();
    let exec_done = core.wait_ticket(&t_exec, 10).await.unwrap();
    assert_eq!(exec_done["status"], "answered", "{exec_done}");

    // Mark todo completed (as Claude does via `mesh_update_plan`)
    let upd = v
        .update_plan(
            &plan_id,
            &json!({
                "status": "completed",
                "todoStatus": [{"id": "todo-1", "status": "completed"}]
            }),
        )
        .unwrap();
    assert_eq!(upd["status"], "completed");

    // Allow stream broadcast receiver task to flush
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let streams = captured_streams.lock().await;
    assert!(
        streams.iter().any(|s| s["ticketId"] == t2 && s["kind"] == "thinking"),
        "expected remote mesh_progress thinking stream: {streams:?}"
    );
    assert!(
        streams.iter().any(|s| s["ticketId"] == t2 && s["kind"] == "tool" && s["tool"] == "mesh_create_plan"),
        "expected remote MCP tool stream for mesh_create_plan: {streams:?}"
    );
    assert!(
        streams.iter().any(|s| s["ticketId"] == t_exec && s["kind"] == "thinking"),
        "expected Claude thinking_delta stream: {streams:?}"
    );
    assert!(
        streams.iter().any(|s| s["ticketId"] == t_exec && s["kind"] == "tool" && s["tool"] == "Edit"),
        "expected Claude tool_use stream: {streams:?}"
    );
    assert!(
        streams.iter().any(|s| s["ticketId"] == t_exec && s["kind"] == "text"),
        "expected Claude text_delta stream: {streams:?}"
    );

    // 4. Verify `a2a_reply` persisted inline `fileChanges` + `activity`
    let msgs_final = v.messages(&sess).unwrap();
    let claude_reply = msgs_final
        .iter()
        .find(|m| m["ticketId"] == t_exec && m["type"] == "a2a_reply")
        .expect("Claude a2a_reply message");
    let file_changes = claude_reply["fallbackMeta"]["fileChanges"].as_array().expect("fileChanges on reply");
    assert!(
        file_changes.iter().any(|f| f["path"] == "src/products.tsx" && f["additions"].as_i64().unwrap_or(0) > 0),
        "expected src/products.tsx in fileChanges: {claude_reply:?}"
    );

    // 5. Approve -> Commit -> Push via worktree pipeline
    let _ = worktree::review_file(v, &sess, &ws_str, "src/products.tsx", "accept").unwrap();
    let committed = worktree::commit_repo(v, &sess, &ws_str, "feat(admin): add loading spinner in Products", None).unwrap();
    let repo_after_commit = committed["repos"].as_array().unwrap().first().unwrap();
    assert_eq!(repo_after_commit["aheadCount"], 1);

    let pushed = worktree::push_repo(v, &sess, &ws_str).unwrap();
    assert!(
        pushed["repos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["aheadCount"] == 0),
        "expected aheadCount == 0 after push: {pushed}"
    );
    assert!(git_in(&bare, &["log", "--oneline"]).contains("add loading spinner in Products"));

    // Confirm snapshot records stay clean
    assert!(!snapshot::active_snapshots_for_session(v, &sess).unwrap().is_empty());

    unsafe {
        std::env::remove_var("MESHBOT_HOME");
        std::env::remove_var("AGENTMUX_HOME");
        std::env::remove_var("MESHBOT_SKIP_PREFLIGHT_PING");
        std::env::remove_var("MESHBOT_WAKE_TIMEOUT_SECS");
        std::env::remove_var("MESHBOT_SECRET_GROK_WEBHOOK_KEY_SENIOR_DEVELOPER_BOT");
        std::env::set_var("PATH", prev_path);
    }
}
