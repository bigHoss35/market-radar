import { expect, test, type Page } from "@playwright/test";
import axe from "axe-core";
import { openTool, chooseCompany } from "./exploration-helpers";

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
    await expect(page).toHaveTitle("Seeker");
    await page.getByRole("button", { name: "Open workspace" }).click();
    await expect(page.getByRole("heading", { name: "Start with a company." })).toBeVisible();
    await checkAccessibility(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await expect(page).toHaveScreenshot(`workspace-${width}.png`, { fullPage: true, animations: "disabled" });

    for (const tool of ["Companies", "Collection", "Saved data", "Add test data", "Models", "Settings"]) {
      await openTool(page, tool);
      const dialog = page.locator(".embedded-panel");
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
      // Tools are normal pages now: no focus-trapping modal or hidden navigation.
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await page.getByRole("navigation", { name: "Your path" }).getByRole("button").click();
      if (tool !== "Add test data") await expect(dialog).toHaveCount(0);
      await expect(page.locator(".exploration-stage")).toBeFocused();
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
  // Chromium can rasterize the small × glyph a few pixels differently across workers.
  await expect(dialog).toHaveScreenshot("glossary-definition-mobile.png", { animations: "disabled", maxDiffPixels: 20 });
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
  await chooseCompany(page);
  await page.getByRole("button", { name: "Replay this day" }).click();
  await checkAccessibility(page);
  await page.getByRole("button", { name: "Read this moment" }).click();
  await checkAccessibility(page);

  await openTool(page, "Trace a result");
  await checkAccessibility(page);
  for (const action of ["Show me why", "How were sources combined?", "Verify the audit trail"]) {
    await page.getByRole("button", { name: action }).click();
    await checkAccessibility(page);
  }

  await openTool(page, "Models");
  for (const topic of ["Model & inputs", "Tuning", "Evaluation", "Trace a prediction", "Training data"]) {
    await page.locator(".embedded-panel").getByRole("button", { name: topic, exact: true }).click();
    await checkAccessibility(page);
    await page.locator(".embedded-panel").getByRole("button", { name: "All topics" }).click();
    await expect(page.locator(".embedded-panel").getByRole("button", { name: topic, exact: true })).toBeFocused();
  }
  await openTool(page, "Collection");
  await page.getByRole("button", { name: "Connect Alpaca" }).click();
  for (const section of ["Setup", "Daily schedule", "Saved evidence"]) {
    await page.locator(".embedded-panel").getByRole("button", { name: section, exact: true }).click();
    await checkAccessibility(page);
    await expect(page.locator(".embedded-panel")).toHaveScreenshot(`connection-${section.toLowerCase().replaceAll(" ", "-")}.png`, { animations: "disabled" });
  }
});

for (const [id, label] of [["smoke", "Smoke"], ["opal", "Opal"], ["ultraviolet", "Ultraviolet"]]) {
  test(`appearance ${id} stays readable and survives navigation and reload`, async ({ page }) => {
    await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/");
    const opener = page.getByRole("button", { name: "Change the mood" });
    await opener.click();
    const dialog = page.getByRole("dialog", { name: "Change the mood" });
    await dialog.getByRole("button", { name: new RegExp(label) }).click();
    await expect(page.locator("html")).toHaveAttribute("data-appearance", id!);
    await expect(dialog).toHaveCount(0);
    await expect(opener).toBeFocused();
    await opener.click();
    await expect(dialog.getByRole("button", { pressed: true })).toHaveCount(1);
    await checkAccessibility(page);
    await page.keyboard.press("Tab");
    expect(await dialog.evaluate((element) => element.contains(document.activeElement))).toBe(true);
    await page.keyboard.press("Escape");
    await expect(opener).toBeFocused();
    await checkAccessibility(page);
    await page.getByRole("button", { name: "Open workspace" }).click();
    await expect(page.getByRole("heading", { name: "Start with a company." })).toBeVisible();
    await checkAccessibility(page);
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-appearance", id!);
    await chooseCompany(page);
    await checkAccessibility(page);
    await page.evaluate(() => window.scrollTo(0, 0));
    await expect(page).toHaveScreenshot(`mood-${id}-mobile.png`, { fullPage: true, animations: "disabled" });
    await openTool(page, "Models");
    await expect(page.getByText("Fictional model", { exact: true })).toBeVisible();
    await checkAccessibility(page);
    for (const tool of ["Companies", "Collection", "Saved data", "Add test data", "Settings"]) {
      await openTool(page, tool);
      await expect(page.locator(".embedded-panel")).toBeVisible();
      if (tool === "Companies") await expect(page.getByText("Practice companies")).toBeVisible();
      if (tool === "Collection") await expect(page.getByRole("button", { name: "Connect Alpaca" })).toBeVisible();
      if (tool === "Saved data") await expect(page.getByText("Every available change is safely stored")).toBeVisible();
      await checkAccessibility(page);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
    }
  });
}

test("the surface stays minimal while deeper instruments share the same mood", async ({ page }) => {
  await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
  await page.setViewportSize({ width: 1280, height: 844 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  const mutations: string[] = [];
  page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await expect(page.getByRole("img")).toHaveCount(0);
  await expect(page.getByRole("slider")).toHaveCount(0);
  await chooseCompany(page);
  await page.getByRole("button", { name: "Replay this day" }).click();
  await page.getByRole("button", { name: "Go to first observation" }).click();
  await page.getByRole("button", { name: "Next observation" }).click();
  await page.getByRole("button", { name: "Change the mood" }).click();
  await page.getByRole("button", { name: /Opal Pale mist/ }).click();
  await expect(page).toHaveURL(/#stocks\/XYZF\/replay$/);
  await expect(page.getByRole("slider", { name: "Replay playhead" })).toHaveValue("1");
  await page.getByRole("button", { name: "Change the mood" }).click();
  await page.getByRole("button", { name: /Smoke Smoked glass/ }).click();
  await expect(page.getByRole("slider", { name: "Replay playhead" })).toHaveValue("1");
  await checkAccessibility(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(page).toHaveScreenshot("instrument-replay.png", { fullPage: true, animations: "disabled" });
  await page.getByRole("button", { name: "Read this moment" }).click();
  await checkAccessibility(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(page).toHaveScreenshot("instrument-evidence.png", { fullPage: true, animations: "disabled" });
  await page.getByRole("button", { name: "← Replay", exact: true }).click();
  await page.getByRole("button", { name: "← Aster Industries", exact: true }).click();
  await page.getByRole("button", { name: "Explore a simulation" }).click();
  await checkAccessibility(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(page).toHaveScreenshot("instrument-simulation.png", { fullPage: true, animations: "disabled" });
  await page.getByRole("button", { name: "Explore", exact: true }).click();
  await checkAccessibility(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(page).toHaveScreenshot("exploration-threshold.png", { fullPage: true, animations: "disabled" });
  await openTool(page, "Models");
  await page.getByRole("button", { name: "Trace a prediction", exact: true }).click();
  await checkAccessibility(page);
  await expect(page.locator(".embedded-panel")).toHaveScreenshot("instrument-model-lineage.png", { animations: "disabled" });
  await openTool(page, "Trace a result");
  for (const action of ["Show me why", "How were sources combined?", "Verify the audit trail"]) {
    await page.getByRole("button", { name: action }).click();
  }
  await page.getByText("Show technical fingerprints", { exact: true }).click();
  await checkAccessibility(page);
  await expect(page.locator(".story-panel")).toHaveScreenshot("instrument-audit.png", { animations: "disabled" });
  expect(mutations).toEqual([]);
});

test("unknown links recover without selecting a company or performing an action", async ({ page }) => {
  await page.goto("/#explore/collection/start");
  await expect(page.getByRole("heading", { name: "Seeker" })).toBeVisible();
  await page.getByRole("button", { name: "Open workspace" }).click();
  await expect(page.getByRole("heading", { name: "Start with a company." })).toBeVisible();
  await expect(page.getByRole("slider")).toHaveCount(0);
});

for (const width of [1280, 390]) {
  test(`quiet paths reveal one record at a time at ${width}px`, async ({ page }) => {
    await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
    await page.setViewportSize({ width, height: 844 });
    const mutations: string[] = [];
    page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
    await page.goto("/");
    await page.getByRole("button", { name: "Open workspace" }).click();
    await page.getByRole("button", { name: "Explore", exact: true }).click();
    await checkAccessibility(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await expect(page).toHaveScreenshot(`quiet-threshold-${width}.png`, { fullPage: true, animations: "disabled" });
    await openTool(page, "Companies");
    await page.getByRole("button", { name: /Aster Industries/ }).click();
    await expect(page.getByRole("heading", { name: "Aster Industries" })).toBeFocused();
    await expect(page.getByRole("button", { name: /Nimbus Cloudworks/ })).toHaveCount(0);
    expect(await page.locator(".universe-results").evaluate((element) => element.scrollHeight <= element.clientHeight)).toBe(true);
    await checkAccessibility(page);
    await expect(page.getByText("symbol-assignment:fictional:XYZF", { exact: true })).toBeVisible();
    await page.evaluate(() => window.scrollTo(0, 0));
    await expect(page).toHaveScreenshot(`company-record-${width}.png`, { fullPage: true, animations: "disabled" });
    await page.getByRole("button", { name: "All companies" }).click();
    await expect(page.getByRole("button", { name: /Aster Industries/ })).toBeFocused();
    await openTool(page, "Saved data");
    await page.getByRole("button", { name: "Where it lives" }).click();
    await page.getByRole("button", { name: /Hot Ready for the screen/ }).click();
    await checkAccessibility(page);
    await expect(page.locator(".embedded-panel")).toHaveScreenshot(`storage-record-${width}.png`, { animations: "disabled" });
    await page.getByRole("button", { name: "Saved data paths" }).click();
    await page.getByRole("button", { name: "Checkpoint & format" }).click();
    await checkAccessibility(page);
    await expect(page.getByText("UTC partition clock")).toBeVisible();
    expect(mutations).toEqual([]);
  });
}
