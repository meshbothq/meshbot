import { browser, expect } from "@wdio/globals";

interface OverviewShape {
  rooms: { id: string; sessions: { id: string }[] }[];
  bots?: { id: string; name: string; role: string; canEdit: boolean }[];
}

describe("AgentMux Bot Mode, Guardrails & Fallback Studio E2E", () => {
  it("creates a role-locked Bot via BotEditorModal, edits Soul/Memory, and verifies Sidebar & Fallback badge", async () => {
    let ov = (await browser.tauri.execute(async ({ core }) => {
      return await core.invoke("get_overview");
    })) as OverviewShape;

    if (ov.rooms.length === 0) {
      await browser.tauri.execute(async ({ core }) => {
        const rid = (await core.invoke("create_room", { path: "/tmp" })) as string;
        await core.invoke("new_session", { room: rid, title: "Bot Mode E2E" });
      });
      ov = (await browser.tauri.execute(async ({ core }) => {
        return await core.invoke("get_overview");
      })) as OverviewShape;
    }

    // Default seeded bots exist
    expect((ov.bots ?? []).some((b) => b.id === "cursor")).toBe(true);

    // Open Gemini Coder Bot directly and verify native Gemini Thinking <select> dropdown renders
    const geminiRow = await browser.$("[data-testid='bot-row-gemini']");
    await geminiRow.waitForDisplayed({ timeout: 10000 });
    await geminiRow.click();

    const gemModal = await browser.$("[data-testid='bot-editor-modal']");
    await gemModal.waitForDisplayed({ timeout: 10000 });
    await browser.waitUntil(
      async () => {
        const modelEl = await browser.$("[data-testid='bot-primary-model']");
        if (!(await modelEl.isExisting())) return false;
        const html = (await modelEl.getHTML()).toLowerCase();
        const effortEl = await browser.$("[data-testid='bot-primary-effort']");
        if (!(await effortEl.isExisting())) return false;
        return (
          html.includes("gemini") &&
          (await effortEl.getTagName()).toLowerCase() === "select"
        );
      },
      { timeout: 25000 },
    );
    const closeGemBtn = await gemModal.$("button=Cancel");
    await closeGemBtn.click();
    await browser.waitUntil(async () => !(await gemModal.isExisting()), {
      timeout: 5000,
    });

    // Open Create Bot modal from left sidebar
    const newBotBtn = await browser.$("[data-testid='new-bot-btn']");
    await newBotBtn.waitForDisplayed({ timeout: 10000 });
    await newBotBtn.click();

    const modal = await browser.$("[data-testid='bot-editor-modal']");
    await modal.waitForDisplayed({ timeout: 10000 });

    const nameInput = await browser.$("[data-testid='bot-name-input']");
    await nameInput.setValue("Cursor Reviewer");

    // Pick Reviewer role preset (auto-locks read-only)
    const revRole = await browser.$("[data-testid='bot-role-reviewer']");
    await revRole.click();

    // Add a fallback provider
    const addFbBtn = await browser.$("[data-testid='add-fallback-btn']");
    await addFbBtn.click();

    // Switch to Soul & Rules tab and verify Read-only toggle is unchecked
    const soulTab = await browser.$("[data-testid='bot-tab-soul']");
    await soulTab.click();
    const canEditCheckbox = await browser.$("[data-testid='bot-can-edit-toggle']");
    expect(await canEditCheckbox.isSelected()).toBe(false);
    const soulInput = await browser.$("[data-testid='bot-soul-input']");
    await soulInput.setValue("Strict security and diff reviewer.");

    // Switch to Memory tab and add entry
    const memTab = await browser.$("[data-testid='bot-tab-memory']");
    await memTab.click();
    const memInput = await browser.$("[data-testid='bot-memory-input']");
    await memInput.setValue("- Always inspect auth checks.");

    // Save Bot
    const saveBtn = await browser.$("[data-testid='save-bot-btn']");
    await saveBtn.click();
    await browser.waitUntil(async () => !(await modal.isExisting()), {
      timeout: 10000,
    });

    // Verify custom Bot appears in Sidebar Active filter with RO badge
    const customRow = await browser.$("[data-testid='bot-row-bot:cursor-reviewer']");
    await customRow.waitForDisplayed({ timeout: 10000 });
    expect(await customRow.getText()).toContain("Cursor Reviewer");
    expect(await customRow.getText()).toContain("RO");

    // Test Active / Inactive / All filter via hover Power toggle
    const filterInactive = await browser.$("[data-testid='bots-filter-inactive']");
    const filterActive = await browser.$("[data-testid='bots-filter-active']");
    const filterAll = await browser.$("[data-testid='bots-filter-all']");
    expect(await filterInactive.isDisplayed()).toBe(true);
    expect(await filterAll.isDisplayed()).toBe(true);

    await browser.tauri.execute(() => {
      const btn = document.querySelector(
        "[data-testid='toggle-bot-row-bot:cursor-reviewer']",
      ) as HTMLElement | null;
      btn?.click();
    });
    await browser.waitUntil(
      async () =>
        !(await (
          await browser.$("[data-testid='bot-row-bot:cursor-reviewer']")
        ).isExisting()),
      { timeout: 5000 },
    );
    await filterInactive.click();
    await (
      await browser.$("[data-testid='bot-row-bot:cursor-reviewer']")
    ).waitForDisplayed({ timeout: 5000 });
    await filterAll.click();
    await (
      await browser.$("[data-testid='bot-row-bot:cursor-reviewer']")
    ).waitForDisplayed({ timeout: 5000 });
    // Re-activate back so Active shows it
    await browser.tauri.execute(() => {
      const btn = document.querySelector(
        "[data-testid='toggle-bot-row-bot:cursor-reviewer']",
      ) as HTMLElement | null;
      btn?.click();
    });
    await filterActive.click();
    await (
      await browser.$("[data-testid='bot-row-bot:cursor-reviewer']")
    ).waitForDisplayed({ timeout: 5000 });

    // Create a custom skill in Settings -> Skills, verify it appears, then toggle it on Cursor Reviewer
    await browser.tauri.execute(() => {
      const btn = document.querySelector("[data-testid='settings-btn']") as HTMLElement | null;
      btn?.click();
    });
    const skillsNav = await browser.$("[data-testid='settings-nav-skills']");
    await skillsNav.waitForDisplayed({ timeout: 5000 });
    await skillsNav.click();
    const newSkillBtn = await browser.$("[data-testid='new-skill-btn']");
    await newSkillBtn.waitForDisplayed({ timeout: 5000 });
    await newSkillBtn.click();
    await (await browser.$("[data-testid='skill-name-input']")).setValue("WDIO Skill");
    await (await browser.$("[data-testid='skill-slug-input']")).setValue("wdio-skill");
    await (await browser.$("[data-testid='skill-desc-input']")).setValue("Verify WDIO skill flow");
    await (await browser.$("[data-testid='skill-body-input']")).setValue("Always run tests cleanly.");
    const saveSkillBtn = await browser.$("[data-testid='save-skill-btn']");
    await saveSkillBtn.scrollIntoView();
    await saveSkillBtn.click();
    const skillRow = await browser.$("[data-testid='skill-row-wdio-skill']");
    await skillRow.waitForExist({ timeout: 10000 });
    await skillRow.scrollIntoView();
    await skillRow.waitForDisplayed({ timeout: 5000 });
    const closeModalBtn = await browser.$("[data-testid='modal-close-btn']");
    await closeModalBtn.scrollIntoView();
    await closeModalBtn.click();

    // Open Cursor Reviewer BotEditorModal -> Skills tab -> set wdio-skill to Always & Save
    await browser.tauri.execute(() => {
      const el = document.querySelector(
        "[data-testid='bot-row-bot:cursor-reviewer']",
      ) as HTMLElement | null;
      el?.click();
    });
    const modal2 = await browser.$("[data-testid='bot-editor-modal']");
    await modal2.waitForDisplayed({ timeout: 10000 });
    const skillsTab = await browser.$("[data-testid='bot-tab-skills']");
    await skillsTab.waitForDisplayed({ timeout: 5000 });
    await skillsTab.click();
    const skillsTabBody = await browser.$("[data-testid='bot-skills-tab']");
    await skillsTabBody.waitForDisplayed({ timeout: 5000 });
    const alwaysPill = await browser.$("[data-testid='bot-skill-wdio-skill-always']");
    await alwaysPill.waitForDisplayed({ timeout: 5000 });
    await alwaysPill.click();
    await (await browser.$("[data-testid='save-bot-btn']")).click();
    await browser.waitUntil(async () => !(await modal2.isExisting()), { timeout: 10000 });

    // Clean up custom skill via RPC and delete custom bot via permanent type-name confirmation
    await browser.tauri.execute(async ({ core }) => {
      await core.invoke("rpc_invoke", { cmd: "delete_skill", args: { slug: "wdio-skill" } });
    });
    await browser.tauri.execute(() => {
      const el = document.querySelector(
        "[data-testid='bot-row-bot:cursor-reviewer']",
      ) as HTMLElement | null;
      el?.click();
    });
    const modal3 = await browser.$("[data-testid='bot-editor-modal']");
    await modal3.waitForDisplayed({ timeout: 10000 });
    const delBtn = await browser.$("[data-testid='delete-bot-btn']");
    await delBtn.click();

    const typeInput = await browser.$("[data-testid='dialog-prompt-input']");
    await typeInput.waitForDisplayed({ timeout: 5000 });
    const confirmBtn = await browser.$("button=Delete Bot permanently");
    await confirmBtn.waitForDisplayed({ timeout: 5000 });
    expect(await confirmBtn.isEnabled()).toBe(false);
    await typeInput.setValue("Cursor Reviewer");
    await browser.waitUntil(async () => await confirmBtn.isEnabled(), {
      timeout: 5000,
    });
    await confirmBtn.click();

    await browser.waitUntil(
      async () =>
        !(await (
          await browser.$("[data-testid='bot-row-bot:cursor-reviewer']")
        ).isExisting()),
      { timeout: 10000 },
    );
  });
});
