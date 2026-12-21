import { expect, test } from "@playwright/test";
import axe from "axe-core";
import covers from "../src/config/covers.json" with { type: "json" };

for (const width of [1280, 390]) {
  for (const cover of covers.styles) {
    test(`claim containers and field projection in ${cover.id} at ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: 844 });
      await page.emulateMedia({ reducedMotion: "reduce" });
      const mutations: string[] = [];
      page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
      await page.goto("/");
      await page.getByRole("button", { name: "Change the mood" }).click();
      await page.getByRole("dialog").getByRole("button", { name: new RegExp(cover.label) }).click();
      const machine = page.locator(".hidden-machine");
      await expect(machine).toHaveAttribute("data-stage", "claims");
      const identity = await machine.locator(".entity-vessel .vessel-wall").first().evaluate((element) => element.outerHTML);
      await page.getByRole("button", { name: "Follow a claim" }).focus();
      await page.keyboard.press("Enter");
      await expect(machine).toHaveAttribute("data-stage", "policy");
      await expect(page.getByRole("button", { name: "See the projection" })).toBeFocused();
      await expect(page.getByText("Name priority: B → A → C")).toBeVisible();
      await expect(machine.locator(".projected-content").first()).toHaveCSS("opacity", "0");
      await page.keyboard.press("Enter");
      await expect(machine).toHaveAttribute("data-stage", "projection");
      await expect(page.getByText("Company name: Aster Industries · B")).toBeVisible();
      await expect(page.getByRole("list", { name: "Illustrative source claims" }).getByRole("listitem")).toHaveCount(3);
      await expect(page.getByText("Other claims kept.")).toBeVisible();
      expect(await machine.locator(".entity-vessel .vessel-wall").first().evaluate((element) => element.outerHTML)).toBe(identity);
      await expect(machine.locator(".projected-content").first()).toHaveCSS("opacity", "1");
      expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
      await page.addScriptTag({ content: axe.source });
      expect(await page.evaluate(async () => (await (window as unknown as { axe: typeof axe }).axe.run()).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })))).toEqual([]);
      await expect(page).toHaveScreenshot(`claim-projection-${cover.id}-${width}.png`, { fullPage: true, animations: "disabled" });
      await page.getByRole("button", { name: "Start again" }).click();
      await expect(machine).toHaveAttribute("data-stage", "claims");
      expect(mutations).toEqual([]);
    });
  }
}

test("motion is finite and starts only after an explicit step", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  expect(await page.locator(".claim-drawing").first().evaluate((element) => element.getAnimations({ subtree: true }).length)).toBe(0);
  await page.getByRole("button", { name: "Follow a claim" }).click();
  const animations = await page.locator(".claim-drawing").first().evaluate((element) => element.getAnimations({ subtree: true }).map((animation) => animation.effect!.getTiming().iterations));
  expect(animations.length).toBeGreaterThan(0);
  expect(animations.every((iterations) => iterations === 1)).toBe(true);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(page.locator(".claim-travel").first()).toHaveCSS("animation-name", "none");
  await page.getByRole("button", { name: "See the projection" }).click();
  await expect(page.locator(".projected-content").first()).toHaveCSS("opacity", "1");
});
