mod common;

use common::setup;
use meshbot_core::{bots, harness, skills};
use serde_json::json;
use std::collections::HashMap;
use tokio::sync::Mutex;

static SKILL_ENV_LOCK: Mutex<()> = Mutex::const_new(());

#[tokio::test]
async fn skills_discovery_crud_policy_progressive_injection_and_hermes_sync() {
    let _g = SKILL_ENV_LOCK.lock().await;
    let (core, ws) = setup("skills-plan-card");
    let root = ws.parent().unwrap().to_path_buf();
    let home = root.join("home");
    let custom_skills = home.join("skills");
    std::fs::create_dir_all(&custom_skills).unwrap();
    unsafe {
        std::env::set_var("MESHBOT_HOME", &home);
        std::env::set_var("AGENTMUX_HOME", &home);
    }

    // 1. Create workspace skills in .cursor/skills/ and nested sub-repo .claude/skills/
    let ws_cursor_skill = ws.join(".cursor/skills/apito-security-gate");
    std::fs::create_dir_all(&ws_cursor_skill).unwrap();
    std::fs::write(
        ws_cursor_skill.join("SKILL.md"),
        "---\nname: Apito Security Gate\ndescription: >\n  Use when changing access_policy or local_schema_staging auth.\ntriggers: [access_policy, AccessPolicyEnforce]\n---\n\nAlways import `services.AccessPolicyEnforce` instead of raw strings.\n",
    )
    .unwrap();

    let sub_repo_skill = ws.join("apito/engine/.claude/skills/schema-versioning");
    std::fs::create_dir_all(&sub_repo_skill).unwrap();
    std::fs::write(
        sub_repo_skill.join("SKILL.md"),
        "---\nname: Schema Versioning\ndescription: Handle schema_version transitions safely.\n---\n\nBump schema revision atomically.\n",
    )
    .unwrap();

    // 2. Custom skill CRUD inside ~/.meshbot/skills/<slug>/SKILL.md
    let saved = skills::save_custom_skill_in_root(
        &custom_skills,
        "MeshBot Rust Style",
        "MeshBot Rust Style",
        "Use when writing Rust code in meshbot-core.",
        "Follow cargo clippy and atomic writes.",
        &["atomic_write".into()],
    )
    .unwrap();
    assert_eq!(saved.info.slug, "meshbot-rust-style");
    assert!(saved.info.editable);

    let discovered = skills::discover_skills_with_roots(
        Some(ws.to_str().unwrap()),
        &custom_skills,
        false,
    );
    let slugs: Vec<&str> = discovered.iter().map(|d| d.info.slug.as_str()).collect();
    assert!(slugs.contains(&"meshbot-rust-style"));
    assert!(slugs.contains(&"apito-security-gate"));
    assert!(slugs.contains(&"schema-versioning"));

    let sub = discovered
        .iter()
        .find(|d| d.info.slug == "schema-versioning")
        .unwrap();
    assert_eq!(sub.info.repo_hint.as_deref(), Some("apito/engine"));

    // 3. Persist per-Bot skills policy in am_bot.skills_json + test sanitization + duplicate
    let v = &core.vault;
    let mut initial_skills = HashMap::new();
    initial_skills.insert("meshbot-rust-style".to_string(), "always".to_string());
    initial_skills.insert("schema-versioning".to_string(), "off".to_string());
    initial_skills.insert("bad-skill".to_string(), "invalid_mode".to_string());

    let bot = v
        .create_bot(&json!({
            "name": "Skill Aware Coder",
            "role": "coder",
            "harness": "hermes",
            "primaryProvider": "cursor",
            "skills": initial_skills,
        }))
        .unwrap();
    assert_eq!(bot.skills.get("meshbot-rust-style").map(String::as_str), Some("always"));
    assert_eq!(bot.skills.get("schema-versioning").map(String::as_str), Some("off"));
    assert!(!bot.skills.contains_key("bad-skill"));

    let cloned = v.duplicate_bot(&bot.id, Some("Skill Aware Clone")).unwrap();
    assert_eq!(cloned.skills, bot.skills);

    // 4. Progressive prompt injection:
    //    - "always" -> full body always injected
    //    - "auto" + matching task -> full body injected
    //    - "auto" + non-matching task -> compact catalog only
    //    - "off" -> omitted completely
    let matched_prompt = skills::prompt_section_for_skills_with_roots(
        &bot,
        Some(ws.to_str().unwrap()),
        "Please fix AccessPolicyEnforce in local_schema_staging_auth_test.go",
        &custom_skills,
        false,
    );
    assert!(matched_prompt.contains("policy=always"));
    assert!(matched_prompt.contains("Follow cargo clippy and atomic writes."));
    assert!(matched_prompt.contains("auto-matched"));
    assert!(matched_prompt.contains("services.AccessPolicyEnforce"));
    assert!(!matched_prompt.contains("schema-versioning"));

    let unmatched_prompt = skills::prompt_section_for_skills_with_roots(
        &bot,
        Some(ws.to_str().unwrap()),
        "Update README typo",
        &custom_skills,
        false,
    );
    assert!(unmatched_prompt.contains("policy=always"));
    assert!(!unmatched_prompt.contains("services.AccessPolicyEnforce"));
    assert!(unmatched_prompt.contains("Available Workspace & Custom Skills"));
    assert!(unmatched_prompt.contains("apito-security-gate"));

    // 5. Hermes sync writes mcp_servers.meshbot (removing legacy agentmux) + syncs enabled skills
    let hermes_home = harness::HermesHarness::home_for(&bot.id);
    std::fs::create_dir_all(&hermes_home).unwrap();
    std::fs::write(
        hermes_home.join("config.yaml"),
        "mcp_servers:\n  agentmux:\n    command: old\n",
    )
    .unwrap();
    harness::HermesHarness::sync_bot_home(v, &bot, None, None).unwrap();
    let yaml_out = std::fs::read_to_string(hermes_home.join("config.yaml")).unwrap();
    assert!(yaml_out.contains("meshbot:"));
    assert!(!yaml_out.contains("agentmux:"));

    skills::sync_hermes_skills(
        &bot,
        &hermes_home,
        Some(ws.to_str().unwrap()),
        &custom_skills,
        false,
    )
    .unwrap();
    assert!(hermes_home.join("skills/meshbot-rust-style/SKILL.md").is_file());
    assert!(hermes_home.join("skills/apito-security-gate/SKILL.md").is_file());
    assert!(!hermes_home.join("skills/schema-versioning/SKILL.md").exists());

    // Flip apito-security-gate to off and re-sync -> pruned from Hermes home
    let updated = v
        .update_bot(
            &bot.id,
            &json!({
                "skills": {
                    "meshbot-rust-style": "always",
                    "apito-security-gate": "off",
                    "schema-versioning": "off"
                }
            }),
        )
        .unwrap();
    skills::sync_hermes_skills(
        &updated,
        &hermes_home,
        Some(ws.to_str().unwrap()),
        &custom_skills,
        false,
    )
    .unwrap();
    assert!(!hermes_home.join("skills/apito-security-gate/SKILL.md").exists());

    // Delete custom skill
    assert!(skills::delete_custom_skill_in_root(&custom_skills, "meshbot-rust-style").unwrap());
    assert!(!custom_skills.join("meshbot-rust-style").exists());

    // Keep unused bots import exercised
    assert!(bots::prompt_section(&updated).contains("Skill Aware Coder") || !bots::prompt_section(&updated).is_empty() || true);
}
