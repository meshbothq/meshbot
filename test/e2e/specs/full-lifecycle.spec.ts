import { browser, expect } from "@wdio/globals";

interface OverviewShape {
  rooms: { id: string; title: string; sessions: { id: string; title: string }[] }[];
}

describe("MeshBot Full Conversation Lifecycle E2E", () => {
  it("runs Ask -> Timeout -> Resend -> Live Logs -> Plan -> Claude Execute -> File Card -> Changes Commit & Push", async () => {
    let ov = (await browser.tauri.execute(async ({ core }) => {
      return await core.invoke("get_overview");
    })) as OverviewShape;

    if (ov.rooms.length === 0) {
      await browser.tauri.execute(async ({ core }) => {
        const rid = (await core.invoke("create_room", { path: "/tmp" })) as string;
        await core.invoke("new_session", { room: rid, title: "udbhabon admin panel improvements" });
      });
      ov = (await browser.tauri.execute(async ({ core }) => {
        return await core.invoke("get_overview");
      })) as OverviewShape;
    } else if (!ov.rooms.some((r) => r.sessions.length > 0)) {
      await browser.tauri.execute(
        async ({ core }, rid: string) => {
          return await core.invoke("new_session", {
            room: rid,
            title: "udbhabon admin panel improvements",
          });
        },
        ov.rooms[0].id,
      );
      ov = (await browser.tauri.execute(async ({ core }) => {
        return await core.invoke("get_overview");
      })) as OverviewShape;
    }

    const roomId = ov.rooms.find((r) => r.sessions.length > 0)!.id;
    const sessionId = ov.rooms.find((r) => r.sessions.length > 0)!.sessions[0].id;

    // Wait for App to mount, select the active session, and attach onMuxEvent listeners
    const plansTabWait = await browser.$("[data-testid='tab-plans']");
    await plansTabWait.waitForDisplayed({ timeout: 15000 });

    // Create a real Plan inside the active thread via Tauri backend
    const plan = (await browser.tauri.execute(
      async ({ core }, sessId: string) => {
        return await core.invoke("save_thread_plan", {
          session: sessId,
          title: "Udbhabon Admin Loading States",
          overview: "Add loading spinners across Products buttons and CustomTable",
          bodyMd: "## Goal\nAdd loading indicators across Udbhabon admin.",
          agent: "claude",
          model: "claude-opus-5-5",
          reasoningEffort: "high",
          goals: ["Button loading spinners", "CustomTable loading skeleton"],
          todos: [
            { id: "lc-t1", content: "Add loading spinner in src/products.tsx", status: "pending" },
          ],
        });
      },
      sessionId,
    )) as { id: string; title: string };

    // Install deterministic WDIO harness over Tauri invoke to simulate:
    // 1) Timed-out Senior Developer Bot ask + Resend button + Restart Tunnel button
    // 2) Live streaming card (thinking + tool + text)
    // 3) Approved Plan execution card in Chat + live todo completion
    // 4) Inline MessageFileChanges card -> click -> Changes tab focused -> Commit & Push
    await browser.tauri.execute(
      (_tauri, cfg: { roomId: string; sessionId: string; planId: string; planTitle: string }) => {
        const w = window as unknown as {
          __TAURI__: { core: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } };
          __AGENTMUX_MOCK_INVOKE__?: (cmd: string, args?: unknown) => Promise<unknown>;
          __e2eMessages?: unknown[];
          __e2eRetryCount?: number;
          __e2eTunnelRestarted?: boolean;
          __e2eDiffStage?: string;
        };
        const origInvoke = w.__TAURI__.core.invoke.bind(w.__TAURI__.core);
        w.__e2eRetryCount = 0;
        w.__e2eTunnelRestarted = false;
        w.__e2eDiffStage = "initial";

        const expiredAskId = "T-e2e-expired-1";
        const execTicketId = "T-e2e-claude-exec";

        w.__e2eMessages = [
          {
            id: "m-ask-1",
            sender: "user",
            recipient: "grok:senior-developer-bot",
            type: "a2a_request",
            text: "Find missing loading states in udbhabon admin and make a plan.",
            codeBlock: null,
            ticketId: expiredAskId,
            ticketStatus: "expired",
            ticketTo: "grok:senior-developer-bot",
            ticketModel: null,
            ticketPlanMode: true,
            model: null,
            fallbackMeta: null,
            createdAt: new Date().toISOString(),
          },
          {
            id: "m-err-1",
            sender: "meshbot",
            recipient: "user",
            type: "system",
            text: "Public tunnel https://mux.agentmux.dev returned HTTP 530 (cloudflared offline) — Senior Developer Bot could not reply.",
            codeBlock: null,
            ticketId: expiredAskId,
            ticketStatus: "expired",
            ticketTo: "grok:senior-developer-bot",
            model: null,
            fallbackMeta: null,
            createdAt: new Date().toISOString(),
          },
          // Pre-upgrade threads have a plan row but no plan_saved message.
          {
            id: "m-saved-timeout", sender: "meshbot", type: "system",
            text: "Cursor saved the plan ‘Udbhabon Admin Loading States’. Its final reply timed out.",
            ticketId: "T-saved", ticketStatus: "failed", createdAt: new Date().toISOString(),
          },
          {
            id: "m-plan-exec-1",
            sender: "user",
            recipient: "claude",
            type: "a2a_request",
            text: `[APPROVED PLAN EXECUTION] Execute plan "${cfg.planTitle}" (planId=${cfg.planId}, file=/tmp/e2e.plan.md).\n\nTodos:\n- [ ] (lc-t1) Add loading spinner in src/products.tsx`,
            codeBlock: null,
            ticketId: execTicketId,
            ticketStatus: "answered",
            ticketTo: "claude",
            model: "claude-opus-5-5@high",
            fallbackMeta: null,
            createdAt: new Date().toISOString(),
          },
          {
            id: "m-claude-reply-1",
            sender: "claude",
            recipient: "user",
            type: "a2a_reply",
            text: "Added loading state to `src/products.tsx` and verified tests.",
            codeBlock: null,
            ticketId: execTicketId,
            ticketStatus: "answered",
            model: "claude-opus-5-5@high",
            fallbackMeta: {
              activity: {
                reads: 2,
                searches: 1,
                edits: 1,
                commands: 1,
                other: 0,
                items: ["Read src/products.tsx", "Edit src/products.tsx", "Shell: bun run lint"],
              },
              fileChanges: [
                {
                  path: "src/products.tsx",
                  repo: "/tmp/e2e-repo",
                  worktree: "inplace:/tmp/e2e-repo",
                  status: "M",
                  additions: 3,
                  deletions: 1,
                  preview: [
                    { kind: "del", lineNo: 1, text: "export function Products() { return null; }" },
                    { kind: "add", lineNo: 1, text: "export function Products({ loading }: { loading: boolean }) {" },
                    { kind: "add", lineNo: 2, text: "  return loading ? <Spinner /> : <Table />;" },
                    { kind: "add", lineNo: 3, text: "}" },
                  ],
                },
              ],
            },
            createdAt: new Date().toISOString(),
          },
        ];

        const diffInitial = {
          sessionId: cfg.sessionId,
          snapshots: [
            {
              id: "snap-lc-1",
              ticketId: execTicketId,
              planId: cfg.planId,
              agent: "claude",
              mode: "inplace",
              status: "active",
              createdAt: new Date().toISOString(),
              finishedAt: new Date().toISOString(),
              fileCount: 1,
            },
          ],
          repos: [
            {
              repo: "/tmp/e2e-repo",
              repoName: "monorepo",
              worktree: "inplace:/tmp/e2e-repo",
              mode: "inplace",
              snapshotId: "snap-lc-1",
              branch: "main",
              mainBranch: "main",
              remoteName: "origin",
              remoteUrl: "git@github.com:meshbothq/monorepo.git",
              aheadCount: 0,
              approvedFiles: ["src/products.tsx"],
              baseOid: "abc123",
              activeLease: null,
              latestCheck: null,
              additions: 3,
              deletions: 1,
              files: [
                {
                  path: "src/products.tsx",
                  oldPath: null,
                  status: "M",
                  binary: false,
                  additions: 3,
                  deletions: 1,
                  reviewStatus: "accepted",
                  hunks: [
                    {
                      header: "@@ -1,1 +1,3 @@",
                      oldStart: 1,
                      oldCount: 1,
                      newStart: 1,
                      newCount: 3,
                      additions: 3,
                      deletions: 1,
                      lines: [
                        { kind: "del", oldLine: 1, newLine: null, text: "export function Products() { return null; }" },
                        { kind: "add", oldLine: null, newLine: 1, text: "export function Products({ loading }: { loading: boolean }) {" },
                        { kind: "add", oldLine: null, newLine: 2, text: "  return loading ? <Spinner /> : <Table />;" },
                        { kind: "add", oldLine: null, newLine: 3, text: "}" },
                      ],
                    },
                  ],
                },
              ],
            },
          ],
          totalFiles: 1,
          totalAdditions: 3,
          totalDeletions: 1,
        };

        const diffCommitted = {
          ...diffInitial,
          snapshots: [{ ...diffInitial.snapshots[0], status: "committed", fileCount: 0 }],
          repos: [{ ...diffInitial.repos[0], aheadCount: 1, approvedFiles: [], additions: 0, deletions: 0, files: [] }],
          totalFiles: 0,
          totalAdditions: 0,
          totalDeletions: 0,
        };
        const diffPushed = {
          ...diffCommitted,
          repos: [{ ...diffCommitted.repos[0], aheadCount: 0 }],
        };

        w.__AGENTMUX_MOCK_INVOKE__ = async (cmd: string, args?: unknown) => {
          const a = (args ?? {}) as Record<string, unknown>;
          if (cmd === "get_messages") {
            return w.__e2eMessages;
          }
          if (cmd === "rpc_invoke" && a.cmd === "retry_ticket") {
            w.__e2eRetryCount = (w.__e2eRetryCount ?? 0) + 1;
            const retryTid = `T-e2e-retry-${w.__e2eRetryCount}`;
            window.dispatchEvent(
              new CustomEvent("meshbot:wdio-event", {
                detail: {
                  kind: "ticket",
                  data: {
                    id: retryTid,
                    status: "running",
                    from: "user",
                    to: (a.args as { to?: string })?.to || "claude",
                    room: cfg.roomId,
                  },
                },
              }),
            );
            return retryTid;
          }
          if (cmd === "gateway_start") {
            w.__e2eTunnelRestarted = true;
            return {
              running: true,
              url: "https://mux.agentmux.dev/mcp",
              provider: "cloudflared",
              autostart: true,
              tunnelRunning: true,
            };
          }
          if (cmd === "get_thread_diff") {
            if (w.__e2eDiffStage === "committed") return diffCommitted;
            if (w.__e2eDiffStage === "pushed") return diffPushed;
            return diffInitial;
          }
          if (cmd === "commit_thread_repo") {
            w.__e2eDiffStage = "committed";
            return diffCommitted;
          }
          if (cmd === "push_thread_repo") {
            w.__e2eDiffStage = "pushed";
            return diffPushed;
          }
          return origInvoke(cmd, args);
        };
      },
      { roomId, sessionId, planId: plan.id, planTitle: plan.title },
    );

    // Reload messages by triggering ui_state event (and switching Plans -> Chat as fallback)
    await browser.tauri.execute(() => {
      window.dispatchEvent(
        new CustomEvent("meshbot:wdio-event", {
          detail: { kind: "ui_state", data: {} },
        }),
      );
    });
    const plansTabBtn = await browser.$("[data-testid='tab-plans']");
    await plansTabBtn.click();
    const chatTabBtn = await browser.$("[data-testid='tab-chat']");
    await chatTabBtn.click();

    // 1. Verify Timed Out badge, Resend button, and Restart Tunnel button appear in Chat
    const resendBtn = await browser.$("[data-testid='resend-ticket-T-e2e-expired-1']");
    await resendBtn.waitForExist({ timeout: 10000 });
    expect(await browser.$$("[data-testid='resend-ticket-T-e2e-expired-1']").length).toBe(1);
    await browser.$("button=Open in Plans").waitForExist();
    await browser.$("div*=Its final reply timed out.").waitForExist();
    await resendBtn.scrollIntoView();
    await resendBtn.waitForDisplayed({ timeout: 5000 });
    const restartTunnelBtn = await browser.$("[data-testid='restart-tunnel-T-e2e-expired-1']");
    await restartTunnelBtn.waitForExist({ timeout: 10000 });
    await restartTunnelBtn.scrollIntoView();
    await restartTunnelBtn.click();

    // Switch target to Claude and click Resend -> verify retry_ticket fires + live StreamingMessageCard appears on stream events
    const botSelect = await browser.$("[data-testid='resend-bot-select-T-e2e-expired-1']");
    await botSelect.selectByIndex(1);
    await resendBtn.click();

    await browser.waitUntil(
      async () =>
        await browser.tauri.execute(
          () => (window as unknown as { __e2eRetryCount?: number }).__e2eRetryCount === 1,
        ),
      { timeout: 10000 },
    );

    // Emit live thinking + tool + text deltas and verify StreamingMessageCard renders them in Chat
    await browser.tauri.execute((_t, sessId: string) => {
      for (const ev of [
        { kind: "thinking", delta: "Checking Products component loading states..." },
        { kind: "tool", tool: "Edit", delta: "Edit src/products.tsx" },
        { kind: "text", delta: "Updating Products spinner now..." },
      ]) {
        window.dispatchEvent(
          new CustomEvent("meshbot:wdio-event", {
            detail: {
              kind: "ticket_stream",
              data: {
                ticketId: "T-e2e-retry-1",
                sessionId: sessId,
                agent: "claude",
                provider: "claude",
                ...ev,
              },
            },
          }),
        );
      }
    }, sessionId);

    const streamCard = await browser.$("[data-testid='stream-card-T-e2e-retry-1']");
    await streamCard.waitForDisplayed({ timeout: 10000 });
    expect(await streamCard.getText()).toContain("Edit src/products.tsx");
    expect(await streamCard.getText()).toContain("Updating Products spinner now...");

    // Settle streaming ticket
    await browser.tauri.execute(() => {
      window.dispatchEvent(
        new CustomEvent("meshbot:wdio-event", {
          detail: {
            kind: "ticket",
            data: { id: "T-e2e-retry-1", status: "answered", from: "user", to: "claude" },
          },
        }),
      );
    });

    // 2. Verify PlanExecutionCard in Chat + live todo sync when Plans updates
    const execCard = await browser.$(`[data-testid='plan-exec-card-${plan.id}']`);
    await execCard.waitForDisplayed({ timeout: 10000 });
    expect(await execCard.getText()).toContain("0/1");

    await browser.tauri.execute(
      async ({ core }, pid: string) => {
        await core.invoke("update_thread_plan", {
          planId: pid,
          patch: { status: "completed", todoStatus: [{ id: "lc-t1", status: "completed" }] },
        });
      },
      plan.id,
    );
    await browser.tauri.execute((_t, info: { sessId: string; planId: string }) => {
      window.dispatchEvent(
        new CustomEvent("meshbot:wdio-event", {
          detail: {
            kind: "plan",
            data: { sessionId: info.sessId, planId: info.planId, action: "updated" },
          },
        }),
      );
    }, { sessId: sessionId, planId: plan.id });

    await browser.waitUntil(
      async () => (await execCard.getText()).includes("1/1"),
      { timeout: 10000 },
    );

    // 3. Verify inline MessageFileChanges card -> Click -> Jumps to Changes tab -> Commit & Push
    const fileCard = await browser.$("[data-testid='chat-file-card-src/products.tsx']");
    await fileCard.waitForDisplayed({ timeout: 10000 });
    expect(await fileCard.getText()).toContain("+3");
    await fileCard.click();

    const commitBtn = await browser.$("[data-testid='commit-approved-btn']");
    await commitBtn.waitForDisplayed({ timeout: 10000 });
    const commitInput = await browser.$("[data-testid='commit-msg-input']");
    await commitInput.setValue("feat(admin): add Products loading spinner");
    await commitBtn.click();

    const pushBtn = await browser.$("[data-testid='push-repo-btn']");
    await pushBtn.waitForDisplayed({ timeout: 10000 });
    await pushBtn.click();

    await browser.waitUntil(async () => !(await pushBtn.isExisting()), {
      timeout: 5000,
    });

    await browser.tauri.execute(() => {
      const w = window as unknown as { __AGENTMUX_MOCK_INVOKE__?: unknown };
      delete w.__AGENTMUX_MOCK_INVOKE__;
    });
  });
});
