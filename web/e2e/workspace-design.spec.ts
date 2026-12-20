import { expect, test, type Page } from "@playwright/test";
import axe from "axe-core";

async function checkAccessibility(page: Page) {
  // Audit the rendered state, including style invalidation after a step unlocks.
  await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
  await page.addScriptTag({ content: axe.source });
  const violations = await page.evaluate(async () => {
    const result = await (window as unknown as { axe: typeof axe }).axe.run();
    return result.violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => ({ target: node.target, issue: node.failureSummary })) }));
  });
  expect(violations).toEqual([]);
}

for (const width of [1280, 390]) {
  test(`workspace and all system tools remain readable at ${width}px`, async ({ page }) => {
    // Fictional preview timestamps use Date.now; keep visual evidence repeatable.
    await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/");
    await page.getByRole("button", { name: "Open workspace" }).click();
    await expect(page.getByRole("heading", { name: "Aster Industries" })).toBeVisible();
    await checkAccessibility(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await expect(page).toHaveScreenshot(`workspace-${width}.png`, { fullPage: true, animations: "disabled" });

    for (const tool of ["Companies", "Collection", "Saved data", "Add test data", "Models", "Settings"]) {
      await page.getByRole("button", { name: /System/ }).click();
      await page.getByRole("menuitem", { name: tool }).click();
      const dialog = page.getByRole("dialog");
      await expect(dialog).toBeVisible();
      // These tools load asynchronously; wait for their public content, not a timer.
      if (tool === "Companies") await expect(dialog.getByText("Practice companies")).toBeVisible();
      if (tool === "Collection") await expect(dialog.getByRole("button", { name: "Connect Alpaca" })).toBeVisible();
      if (tool === "Saved data") await expect(dialog.getByText("Every available change is safely stored")).toBeVisible();
      if (tool === "Models") await expect(dialog.getByText("Fictional model", { exact: true })).toBeVisible();
      await checkAccessibility(page);
      expect(await dialog.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
      const box = await dialog.boundingBox();
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(width);
      await expect(dialog).toHaveScreenshot(`${tool.toLowerCase().replaceAll(" ", "-")}-${width}.png`, { animations: "disabled" });
      // Native dialog must hold keyboard focus and restore it on Escape.
      await page.keyboard.press("Tab");
      expect(await dialog.evaluate((element) => element.contains(document.activeElement))).toBe(true);
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      await expect(page.getByRole("button", { name: /System/ })).toBeFocused();
    }
  });
}

test("glossary searches everyday aliases and returns without losing the place", async ({ page }) => {
  await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await page.getByRole("button", { name: "Glossary", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "In plain English" })).toBeVisible();
  await expect(dialog.getByText(/A stock represents ownership/)).toHaveCount(0);
  await dialog.getByRole("searchbox", { name: "Find a word" }).fill("buyer offers");
  await dialog.getByRole("button", { name: "Bid", exact: true }).click();
  await expect(dialog.getByText(/highest displayed price a buyer/)).toBeVisible();
  await checkAccessibility(page);
  await expect(dialog).toHaveScreenshot("glossary-definition-mobile.png", { animations: "disabled" });
  await dialog.getByRole("button", { name: "All words" }).click();
  await expect(dialog.getByRole("searchbox")).toHaveValue("buyer offers");
  await expect(dialog.getByRole("button", { name: "Bid", exact: true })).toBeFocused();
  await dialog.getByRole("searchbox").fill("zzzznotaword");
  await expect(dialog.getByText(/No match/)).toBeVisible();
  await dialog.getByRole("button", { name: "Clear search" }).click();
  await expect(dialog.getByRole("button", { name: "Stock / share" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Glossary", exact: true })).toBeFocused();
});

test("deeper inspection stays accessible without running external actions", async ({ page }) => {
  await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await page.getByRole("button", { name: "New to stocks?" }).click();
  await expect(page.getByText("A small ownership share in a company.")).toBeVisible();
  await page.getByRole("button", { name: "Close guide" }).click();
  await page.getByRole("button", { name: "Replay", exact: true }).click();
  await page.getByRole("button", { name: "Company", exact: true }).click();
  await page.getByRole("button", { name: "Open", exact: true }).click();
  await checkAccessibility(page);

  await page.getByRole("navigation", { name: "Main navigation" }).getByRole("button", { name: "Why?", exact: true }).click();
  await checkAccessibility(page);
  for (const action of ["Show me why", "How were sources combined?", "Verify the audit trail"]) {
    await page.getByRole("button", { name: action }).click();
    await checkAccessibility(page);
  }

  await page.getByRole("button", { name: /System/ }).click();
  await page.getByRole("menuitem", { name: "Models" }).click();
  for (const topic of ["Model & inputs", "Tuning", "Evaluation", "Trace a prediction", "Training data"]) {
    await page.getByRole("dialog").getByRole("button", { name: topic, exact: true }).click();
    await checkAccessibility(page);
    await page.getByRole("dialog").getByRole("button", { name: "All topics" }).click();
    await expect(page.getByRole("dialog").getByRole("button", { name: topic, exact: true })).toBeFocused();
  }
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /System/ }).click();
  await page.getByRole("menuitem", { name: "Collection" }).click();
  await page.getByRole("button", { name: "Connect Alpaca" }).click();
  for (const section of ["Setup", "Daily schedule", "Saved evidence"]) {
    await page.getByRole("dialog").getByRole("button", { name: section, exact: true }).click();
    await checkAccessibility(page);
    await expect(page.getByRole("dialog")).toHaveScreenshot(`connection-${section.toLowerCase().replaceAll(" ", "-")}.png`, { animations: "disabled" });
  }
});
