import { expect, test, type Page } from "@playwright/test";
import axe from "axe-core";
import evidencePath from "../src/config/evidence-path.json" with { type: "json" };
const evidenceSteps = evidencePath.steps;

async function accessible(page: Page, width: number) {
  await page.addScriptTag({ content: axe.source });
  expect(await page.evaluate(async () => (await (window as unknown as { axe: typeof axe }).axe.run()).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })))).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
}

for (const width of [1280, 390]) {
  test(`connects definitions to their evidence tools at ${width}px`, async ({ page }) => {
    await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
    await page.setViewportSize({ width, height: 844 });
    const mutations: string[] = [];
    page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
    await page.goto("/#explore/companies/map");
    await page.getByRole("button", { name: "Follow the evidence →", exact: true }).click();
    for (const [index, step] of evidenceSteps.entries()) {
      await expect(page.getByRole("heading", { name: step.title, exact: true })).toBeFocused();
      await expect(page.getByRole("region", { name: "Follow the evidence", exact: true })).toHaveCount(1);
      await page.getByRole("button", { name: "A little deeper", exact: true }).click();
      await expect(page.getByText(step.detail, { exact: true })).toBeVisible();
      await accessible(page, width);
      await page.getByRole("button", { name: "A little deeper", exact: true }).click();
      if (step.id === "projection") {
        for (const mood of ["Smoke", "Opal", "Ultraviolet"]) {
          await page.getByRole("button", { name: "Change the mood", exact: true }).click();
          await page.getByRole("button", { name: new RegExp(`^${mood}`) }).click();
          await expect(page.getByRole("heading", { name: step.title, exact: true })).toBeVisible();
          await accessible(page, width);
          await page.evaluate(() => window.scrollTo(0, 0));
          if (mood === "Smoke") await expect(page).toHaveScreenshot(`evidence-path-${width}.png`, { fullPage: true, animations: "disabled" });
        }
      }
      if (index < evidenceSteps.length - 1) await page.getByRole("button", { name: "Continue →", exact: true }).click();
    }
    await page.getByRole("button", { name: "Inspect models & training data", exact: true }).click();
    await expect(page).toHaveURL(/#explore\/models\/open$/);
    await expect(page.getByText("Fictional model", { exact: true })).toBeVisible();
    await page.goBack();
    await page.getByRole("button", { name: "Follow the evidence →", exact: true }).click();
    for (let i = 0; i < 3; i++) await page.getByRole("button", { name: "Continue →", exact: true }).click();
    await page.getByRole("button", { name: "Inspect a fictional disagreement", exact: true }).click();
    await expect(page).toHaveURL(/#explore\/saved\/trace$/);
    await expect(page.getByRole("heading", { name: "What happened when sources disagreed?", exact: true })).toBeVisible();
    await expect(page.getByText("A fictional Aster example, from observation to evidence.")).toBeVisible();
    expect(mutations).toEqual([]);
  });

  test(`follows a projected field to its source and policy at ${width}px`, async ({ page }) => {
    await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z"));
    await page.setViewportSize({ width, height: 844 });
    const mutations: string[] = [];
    page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
    await page.goto("/#explore/companies/map");
    await page.getByRole("button", { name: "Inspect saved company claims ↗", exact: true }).click();
    await page.getByLabel("Find a company or symbol").fill("XYZF");
    await page.getByRole("button", { name: "Search", exact: true }).click();
    await page.getByRole("button", { name: /Company name One source/ }).click();
    await expect(page.getByRole("heading", { name: "Company name", exact: true })).toBeFocused();
    await expect(page.getByText(/Selected by policy, not proven true/)).toBeVisible();
    await page.getByRole("button", { name: "Compare source claims", exact: true }).click();
    await accessible(page, width);
    await page.getByRole("button", { name: /Fictional demo Supports selected value/ }).click();
    await expect(page.getByRole("heading", { name: "Where this claim came from", exact: true })).toBeFocused();
    await expect(page.getByText("Not supplied", { exact: true })).toBeVisible();
    await accessible(page, width);
    await page.getByRole("button", { name: "← Source claims", exact: true }).click();
    await page.getByRole("button", { name: "← Company name", exact: true }).click();
    await page.getByRole("button", { name: "See the selection rule", exact: true }).click();
    await expect(page.getByText("Policy fingerprint", { exact: true })).toBeVisible();
    await accessible(page, width);
    await expect(page.locator(".identity-evidence")).toHaveScreenshot(`field-policy-${width}.png`, { animations: "disabled" });
    // A new query must not leave the previous entity's field/receipt visible.
    await page.getByLabel("Find a company or symbol").fill("NOMATCH");
    await page.getByRole("button", { name: "Search", exact: true }).click();
    await expect(page.getByRole("heading", { name: "NOMATCH has no identity claim yet", exact: true })).toBeVisible();
    await expect(page.locator(".identity-evidence")).toHaveCount(0);
    expect(mutations).toEqual([]);
  });
}
