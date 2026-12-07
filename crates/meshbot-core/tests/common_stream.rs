use meshbot_core::{
    resume,
    stream::{StreamKind, StreamParserState},
};

#[test]
fn normalizes_all_provider_streams_and_extracts_final_results() {
    // 1. Claude Code stream-json (--include-partial-messages)
    let mut claude = StreamParserState::new("claude");
    let c_think = claude.parse_stdout_line(
        r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Inspecting auth..."}}}"#,
    );
    assert_eq!(c_think[0].kind, StreamKind::Thinking);
    assert_eq!(c_think[0].delta, "Inspecting auth...");
    let c_tool = claude.parse_stdout_line(
        r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read"}}}"#,
    );
    assert_eq!(c_tool[0].kind, StreamKind::Tool);
    assert_eq!(c_tool[0].tool.as_deref(), Some("Read"));
    let c_text = claude.parse_stdout_line(
        r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"All good."}}}"#,
    );
    assert_eq!(c_text[0].kind, StreamKind::Text);
    assert_eq!(c_text[0].delta, "All good.");
    // Duplicate assistant snapshot after partial deltas is suppressed
    assert!(claude
        .parse_stdout_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"All good."}]}}"#)
        .is_empty());

    let ((ans, usage), sid) = resume::parse_full(
        "claude",
        concat!(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"All good."}}}"#,
            "\n",
            r#"{"type":"result","result":"All good.","session_id":"cl-123","usage":{"input_tokens":10,"output_tokens":5}}"#,
        ),
    );
    assert_eq!(ans, "All good.");
    assert_eq!(sid.as_deref(), Some("cl-123"));
    assert_eq!(usage["output"], 5);

    // 2. Cursor stream-json (--stream-partial-output)
    let mut cursor = StreamParserState::new("cursor");
    let cur_think = cursor.parse_stdout_line(r#"{"type":"thinking","subtype":"delta","text":"Checking..."}"#);
    assert_eq!(cur_think[0].kind, StreamKind::Thinking);
    let cur_tool = cursor.parse_stdout_line(r#"{"type":"tool_call","subtype":"started","tool_call":{"readToolCall":{"args":{"path":"src/main.rs"}}}}"#);
    assert_eq!(cur_tool[0].kind, StreamKind::Tool);
    assert_eq!(cur_tool[0].delta, "Read src/main.rs");
    let cur_a1 = cursor.parse_stdout_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"}]}}"#);
    let cur_a2 = cursor.parse_stdout_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}]}}"#);
    assert_eq!(cur_a1[0].delta, "Hello");
    assert_eq!(cur_a2[0].delta, " world");

    // 3. Gemini stream-json
    let mut gemini = StreamParserState::new("gemini");
    let g_tool = gemini.parse_stdout_line(r#"{"type":"tool_use","tool_name":"read_file"}"#);
    assert_eq!(g_tool[0].kind, StreamKind::Tool);
    let g_msg = gemini.parse_stdout_line(r#"{"type":"message","role":"assistant","content":"Gemini ok","delta":true}"#);
    assert_eq!(g_msg[0].kind, StreamKind::Text);
    assert_eq!(g_msg[0].delta, "Gemini ok");
    let ((g_ans, g_usage), g_sid) = resume::parse_full(
        "gemini",
        concat!(
            r#"{"type":"init","session_id":"gem-1"}"#,
            "\n",
            r#"{"type":"message","role":"assistant","content":"Gemini ok","delta":true}"#,
            "\n",
            r#"{"type":"result","status":"success","stats":{"models":{"gemini-2.5-pro":{"tokens":{"prompt":12,"cached":2,"candidates":4}}}}}"#,
        ),
    );
    assert_eq!(g_ans, "Gemini ok");
    assert_eq!(g_sid.as_deref(), Some("gem-1"));
    assert_eq!(g_usage["output"], 4);

    // 4. Codex / ChatGPT exec --json
    let mut codex = StreamParserState::new("chatgpt");
    let cx_think = codex.parse_stdout_line(r#"{"type":"item.completed","item":{"type":"reasoning","text":"Analyzing"}}"#);
    assert_eq!(cx_think[0].kind, StreamKind::Thinking);
    let cx_tool = codex.parse_stdout_line(r#"{"type":"item.started","item":{"type":"command_execution","command":"go test ./..."}}"#);
    assert_eq!(cx_tool[0].kind, StreamKind::Tool);
    assert!(cx_tool[0].delta.contains("go test"));
    let cx_msg = codex.parse_stdout_line(r#"{"type":"item.completed","item":{"type":"agent_message","text":"Tests pass."}}"#);
    assert_eq!(cx_msg[0].kind, StreamKind::Text);
    assert_eq!(cx_msg[0].delta, "Tests pass.");

    // 5. Hermes stream-json
    let mut hermes = StreamParserState::new("hermes");
    assert_eq!(
        hermes.parse_stdout_line(r#"{"type":"thinking","text":"Thinking..."}"#)[0].kind,
        StreamKind::Thinking
    );
    assert_eq!(
        hermes.parse_stdout_line(r#"{"type":"tool_call","name":"mesh_ask_peer"}"#)[0].kind,
        StreamKind::Tool
    );
    assert_eq!(
        hermes.parse_stdout_line(r#"{"type":"text","text":"Done"}"#)[0].delta,
        "Done"
    );

    // 6. Generic fallback CLI
    let mut generic = StreamParserState::new("opencode");
    let gen_txt = generic.parse_stdout_line("Plain line output");
    assert_eq!(gen_txt[0].kind, StreamKind::Text);
    assert_eq!(gen_txt[0].delta, "Plain line output\n");
}
