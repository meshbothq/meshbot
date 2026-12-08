mod common;
use common::{setup, tool};
use meshbot_core::{Core, Vault, brief, knowledge, resume, stream::StreamSink};
use rusqlite::{Connection, params};
use serde_json::json;
use std::{path::Path, sync::Arc, time::Duration};

#[tokio::test]
async fn saved_plan_survives_timeout_restart_and_legacy_handoff() {
    let (core, ws) = setup("knowledge-restart");
    let root = ws.parent().unwrap();
    let db = root.join("vault.db");
    unsafe {
        std::env::set_var("AGENTMUX_HOME", root.join("home"));
    }
    let room = core
        .vault
        .ensure_room_only(ws.to_str().unwrap(), "main")
        .unwrap();
    let sess = core.vault.new_session(&room, "Customer admin").unwrap();
    core.vault.set_setting("resume.enabled", "off").unwrap();
    let first = core
        .vault
        .create_ticket(&sess, &room, "user", "cursor", "Investigate", 1, None, true)
        .unwrap();
    let path = "src/admin.ts";
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(ws.join(path), "export const loading=false").unwrap();
    let stream = StreamSink::new(core.clone(), &first, &sess, "cursor", "cursor");
    stream.on_stdout_line(
        &json!({"type":"tool_call","tool_call":{"readToolCall":{"args":{"path":ws.join(path)}}}})
            .to_string(),
    );
    assert_eq!(
        knowledge::entries(&core.vault, &sess, 0, 8).unwrap()[0]["key"],
        path
    );
    let (saved,_) = tool(&core,"cursor",&ws,"mesh_create_plan",json!({"title":"Customer loading states","overview":"Show feedback on submit","body_md":"- `src/admin.ts` owns customer submission.","questions":[{"id":"style","prompt":"Which style?","options":[{"id":"spinner","label":"Spinner"}]}],"todos":[{"content":"Update customer submit"}]})).await.unwrap();
    let id = saved["planId"].as_str().unwrap();
    let plan = core.vault.get_plan(id).unwrap().unwrap();
    assert_eq!(plan["createdTicketId"], first);
    assert!(plan["activeTicketId"].is_null());
    assert!(
        core.vault
            .messages(&sess)
            .unwrap()
            .iter()
            .any(|m| m["type"] == "plan_saved" && m["fallbackMeta"]["planId"] == id)
    );
    core.finish(&first, "failed", "@cursor did not answer within 300s", None)
        .unwrap();
    assert_eq!(
        core.vault.get_plan(id).unwrap().unwrap()["status"],
        "needs_clarification"
    );
    assert!(core.vault.messages(&sess).unwrap().iter().any(|m| {
        m["text"]
            .as_str()
            .unwrap()
            .contains("Its final reply timed out.")
    }));
    drop(stream);
    drop(core);
    let core = Core::with_vault(Arc::new(
        Vault::open_at(&db, &root.join("threads")).unwrap(),
    ));
    let r = core.vault.room(&room).unwrap().unwrap();
    let t = core
        .vault
        .create_ticket(&sess, &room, "user", "claude", "fix it", 1, None, true)
        .unwrap();
    let request = core.vault.ticket(&t).unwrap().unwrap();
    let prompt = brief::build(&core.vault, &request, &r, false)
        .unwrap()
        .text();
    for item in [id, path, "owns customer submission", "fix it"] {
        assert!(prompt.contains(item), "{prompt}");
    }
    core.finish(&t, "answered", "Reviewed.", None).unwrap();
    knowledge::record(
        &core.vault,
        &sess,
        &ws,
        "- `src/admin.ts` now delegates to the customer handler.",
        "cursor",
        Some(&first),
    )
    .unwrap();
    std::fs::write(ws.join(path), "export const loading=true").unwrap();
    let delta = brief::build_delta(&core.vault, &request, &r)
        .unwrap()
        .unwrap();
    assert!(
        delta.contains("delegates") && delta.contains("file changed"),
        "{delta}"
    );
    Connection::open(&db)
        .unwrap()
        .execute("DELETE FROM am_thread_knowledge", [])
        .unwrap();
    let legacy = brief::build(&core.vault, &request, &r, false)
        .unwrap()
        .text();
    for item in [id, path, "Update customer submit"] {
        assert!(legacy.contains(item), "{legacy}");
    }
    let fresh = core.vault.new_session(&room, "Follow-up").unwrap();
    let q = json!({"to":"claude","sessionId":fresh,"question":"Customer loading states"});
    assert!(
        brief::build(&core.vault, &q, &r, false)
            .unwrap()
            .text()
            .contains(id)
    );
    let remote = json!({"to":"grok:other","sessionId":fresh,"question":"Customer loading states"});
    assert!(
        !brief::build(&core.vault, &remote, &r, false)
            .unwrap()
            .text()
            .contains(id)
    );
}

#[tokio::test]
async fn concurrent_planners_cannot_guess_or_cross_threads() {
    let (core, ws) = setup("knowledge-attribution");
    let v = &core.vault;
    let room = v.ensure_room_only(ws.to_str().unwrap(), "main").unwrap();
    let a = v.new_session(&room, "a").unwrap();
    let b = v.new_session(&room, "b").unwrap();
    let t = v
        .create_ticket(&a, &room, "user", "cursor", "plan", 1, None, true)
        .unwrap();
    v.create_ticket(&b, &room, "user", "cursor", "plan", 1, None, true)
        .unwrap();
    let mut args = json!({"title":"One","body_md":"Investigate."});
    assert!(
        tool(&core, "cursor", &ws, "mesh_create_plan", args.clone())
            .await
            .unwrap_err()
            .contains("multiple active tickets")
    );
    args["ticket"] = json!(t);
    args["session"] = json!(b);
    assert!(
        tool(&core, "cursor", &ws, "mesh_create_plan", args.clone())
            .await
            .is_err()
    );
    args["session"] = json!(a);
    tool(&core, "cursor", &ws, "mesh_create_plan", args)
        .await
        .unwrap();
    assert_eq!(v.list_plans(&a).unwrap().len(), 1);
    assert!(v.list_plans(&b).unwrap().is_empty());
}

#[tokio::test]
async fn cli_activity_renews_lease_and_survives_sweeper_then_expires_when_idle() {
    let (core, ws) = setup("knowledge-heartbeat");
    unsafe {
        std::env::set_var("MESHBOT_WAKE_TIMEOUT_SECS", "2");
    }
    let v = &core.vault;
    let room = v.ensure_room_only(ws.to_str().unwrap(), "main").unwrap();
    let sess = v.new_session(&room, "Heartbeat").unwrap();
    let ticket = v
        .create_ticket(&sess, &room, "user", "cursor", "inspect", 1, None, true)
        .unwrap();
    let db = Connection::open(ws.parent().unwrap().join("vault.db")).unwrap();
    db.execute(
        "INSERT INTO am_lease(path,ticket_id,until) VALUES(?1,?2,?3)",
        params![ws.to_str(), ticket, meshbot_core::vault::now()],
    )
    .unwrap();
    let sink = StreamSink::new(core.clone(), &ticket, &sess, "cursor", "cursor");
    let spec = meshbot_core::providers::WakeSpec {
        bin: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "for n in 1 2 3 4; do echo working; sleep 1; done; exec sleep 10".into(),
        ],
    };
    let worker = meshbot_core::wakers::run_spec_stream(
        "cursor",
        spec,
        ws.to_str().unwrap(),
        &[],
        None,
        Some(sink),
    );
    let checker = async {
        tokio::time::sleep(Duration::from_millis(3200)).await;
        assert_eq!(core.sweep_stale_after(0), 0);
        assert_eq!(
            meshbot_core::checkout::active_lease(v, &ws)
                .unwrap()
                .as_deref(),
            Some(ticket.as_str())
        );
    };
    let (result, ()) = tokio::join!(worker, checker);
    assert!(result.unwrap_err().to_string().contains("idle timeout"));
    for agent in ["claude", "chatgpt", "gemini", "cursor", "hermes"] {
        v.bind_native(agent, "native", &ws.to_string_lossy(), &sess, true)
            .unwrap();
        let link = v.native_for(agent, &sess).unwrap().unwrap();
        assert!(link.owned && resume::check(v, &link).is_ok(), "{agent}");
    }
}

#[tokio::test]
async fn named_bot_provider_mcp_update_plan_and_late_settlement_recover_cleanly() {
    let (core, ws) = setup("named-bot-plan-settle");
    let v = &core.vault;
    let room = v.ensure_room_only(ws.to_str().unwrap(), "monorepo").unwrap();
    v.set_allow_edits(&room, true).unwrap();
    let sess = v.new_session(&room, "Claude bot execution").unwrap();
    let bot = v
        .create_bot(&json!({
            "name": "Claude Coder Test",
            "role": "coder",
            "harness": "native",
            "primaryProvider": "claude",
            "canEdit": true,
        }))
        .unwrap();

    let plan = v
        .save_plan(
            &sess,
            "Admin Loading Plan",
            "Add loading spinners",
            "## Goal\nAdd loading spinners.",
            Some(&bot.id),
            None,
            None,
            None,
            &["Add spinners".into()],
            &[
                meshbot_core::plans::PlanTodo {
                    id: "t1".into(),
                    content: "Update CSS".into(),
                    status: "pending".into(),
                },
                meshbot_core::plans::PlanTodo {
                    id: "t2".into(),
                    content: "Browser verify".into(),
                    status: "pending".into(),
                },
            ],
            &[],
            "cursor",
            None,
        )
        .unwrap();
    let pid = plan["id"].as_str().unwrap().to_string();

    let exec_ticket = v
        .create_ticket(&sess, &room, "user", &bot.id, "Execute plan", 1, None, false)
        .unwrap();
    v.set_ticket_approved(&exec_ticket, true).unwrap();
    v.update_plan(&pid, &json!({ "status": "executing", "activeTicketId": exec_ticket }))
        .unwrap();

    // 1. Named Bot running via provider `--agent claude` (ctx.agent == "claude", no ctx.parent)
    //    can call `mesh_update_plan` cleanly without "ticket is not an open ticket".
    let upd = meshbot_core::mcp::handle(
        &core,
        &common::ctx("claude", &ws),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "mesh_update_plan",
                "arguments": {
                    "plan_id": pid,
                    "todo_status": [{"id": "t1", "status": "completed"}]
                }
            }
        }),
    )
    .await
    .unwrap();
    assert!(
        upd["result"]["isError"] != true,
        "expected named bot via provider MCP to update plan: {upd}"
    );
    let after_upd = v.get_plan(&pid).unwrap().unwrap();
    assert_eq!(after_upd["todos"][0]["status"], "completed");
    assert_eq!(after_upd["todos"][1]["status"], "pending");

    // 2. Simulate premature effect-abandonment marking ticket expired -> plan failed,
    //    followed by a late answer from the bot: plan recovers cleanly to "ready" (with t2 still pending)
    //    and "completed" once all todos are done.
    core.finish(&exec_ticket, "expired", "MeshBot stopped while this was being worked on", None)
        .unwrap();
    assert_eq!(v.get_plan(&pid).unwrap().unwrap()["status"], "failed");

    core.finish(&exec_ticket, "answered", "Implemented t1, browser check remains.", None)
        .unwrap();
    let recovered = v.get_plan(&pid).unwrap().unwrap();
    assert_eq!(recovered["status"], "ready");
    assert_eq!(recovered["todos"][0]["status"], "completed");
    assert_eq!(recovered["todos"][1]["status"], "pending");

    // 3. Verify effect_renew extends lease cleanly without failing
    let (eid, _) = v.effect_enqueue("dispatch", &exec_ticket, &format!("renew:{exec_ticket}")).unwrap();
    assert!(v.effect_claim(eid, "proc-1", 1).unwrap());
    assert!(v.effect_renew(eid, "proc-1", 120).unwrap());
    assert!(v.effects_stale(0).unwrap().into_iter().all(|(id, ..)| id != eid));
}

/// Run the ordinary follow-up through the dispatcher using a disposable copy of a project
/// and vault. The caller supplies an authenticated CLI and the mapped source path to verify.
#[tokio::test]
#[ignore = "requires a disposable project fixture and an authenticated live Claude CLI"]
async fn live_followup_uses_saved_plan() {
    let base = std::env::var("MESHBOT_HANDOFF_FIXTURE").unwrap();
    let root = Path::new(&base).canonicalize().unwrap();
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            || root.starts_with("/private/tmp")
    );
    assert_eq!(meshbot_core::config::home().canonicalize().unwrap(), root);
    let core = Core::with_vault(Arc::new(
        Vault::open_at(&root.join("vault.db"), &root.join("threads")).unwrap(),
    ));
    let sess = std::env::var("MESHBOT_HANDOFF_SESSION").unwrap();
    let expected = std::env::var("MESHBOT_HANDOFF_EXPECTED_FILE").unwrap();
    let v = &core.vault;
    let room = v.session_room(&sess).unwrap().unwrap();
    let r = v.room(&room).unwrap().unwrap();
    let ws = Path::new(r["workspacePath"].as_str().unwrap())
        .canonicalize()
        .unwrap();
    assert!(ws.starts_with(&root));
    v.set_allow_edits(&room, false).unwrap();
    v.set_setting("resume.enabled", "off").unwrap();
    assert!(!meshbot_core::engines::Engine::load(v, "writer").enabled());
    let id = core
        .start_ticket_in(
            &common::ctx("user", &ws),
            Some(&room),
            Some(&sess),
            "claude",
            "fix it",
            None,
        )
        .unwrap();
    let done = core.wait_ticket(&id, 300).await.unwrap();
    assert_eq!(done["status"], "answered", "{}", done["answer"]);
    let entries = knowledge::entries(v, &sess, 0, 300).unwrap();
    assert!(
        entries
            .iter()
            .any(|e| e["kind"] == "file_map" && e["key"] == expected && e["agent"] == "claude"),
        "The stream contained no read of {expected}"
    );
    assert!(
        v.runs(&id)
            .unwrap()
            .iter()
            .any(|run| run["mode"] == "fresh")
    );
    println!("Fresh Claude answered ticket {id} after opening {expected}");
}
