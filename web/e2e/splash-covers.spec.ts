import { expect, test, type Page } from "@playwright/test";
import axe from "axe-core";
import covers from "../src/config/covers.json" with { type: "json" };

async function accessible(page: Page) {
  await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
  await page.addScriptTag({ content: axe.source });
  const violations = await page.evaluate(async () => {
    const result = await (window as unknown as { axe: typeof axe }).axe.run();
    return result.violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) }));
  });
  expect(violations).toEqual([]);
}

for (const viewport of [{ width: 1280, height: 720 }, { width: 390, height: 844 }]) {
  for (const cover of covers.styles) {
    test(`${cover.id} cover at ${viewport.width}px works with every mood`, async ({ page }) => {
      await page.clock.setFixedTime(new Date("2026-12-20T15:00:00Z"));
      await page.setViewportSize(viewport);
      await page.goto("/");
      const opener = page.getByRole("button", { name: "Change the cover" });
      await opener.click();
      const chooser = page.getByRole("dialog", { name: "Choose a cover" });
      await expect(chooser.getByRole("button", { pressed: true })).toHaveCount(1);
      await accessible(page);
      if (cover.id === covers.default) {
        await expect(chooser).toHaveScreenshot(`cover-picker-${viewport.width}.png`, { animations: "disabled" });
      }
      await page.keyboard.press("Tab");
      expect(await chooser.evaluate((element) => element.contains(document.activeElement))).toBe(true);
      await page.keyboard.press("Escape");
      await expect(opener).toBeFocused();
      await opener.click();
      await chooser.getByRole("button", { name: new RegExp(cover.label) }).click();
      await expect(chooser).toHaveCount(0);
      await expect(opener).toBeFocused();
      await expect(page.getByRole("main")).toHaveAttribute("data-cover", cover.id);
      await expect(page.getByRole("heading", { name: "Seeker", level: 1 })).toBeVisible();
      await expect(page.getByText(/Trading, with context|Watch stocks|I know data/i)).toHaveCount(0);
      await expect(page.getByRole("button", { name: "Open workspace" })).toBeInViewport();
      await expect(page.getByRole("button", { name: "Change the mood" })).toBeInViewport();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(viewport.width);
      await expect(page).toHaveScreenshot(`cover-${cover.id}-${viewport.width}.png`, { fullPage: true, animations: "disabled" });
      await accessible(page);
      for (const mood of ["Sea glass", "Plum & paper"]) {
        await page.getByRole("button", { name: "Change the mood" }).click();
        await page.getByRole("button", { name: new RegExp(mood) }).click();
        await page.getByRole("button", { name: "Keep this mood" }).click();
        await expect(page.getByRole("main")).toHaveAttribute("data-cover", cover.id);
        await accessible(page);
      }
      await page.reload();
      await expect(page.getByRole("main")).toHaveAttribute("data-cover", cover.id);
      await expect(page.locator("html")).toHaveAttribute("data-appearance", "plum");
      await page.getByRole("button", { name: "Open workspace" }).click();
      await expect(page.getByRole("heading", { name: "Start with a company." })).toBeVisible();
      await page.getByRole("button", { name: "Return to Seeker welcome" }).click();
      await expect(page.getByRole("main")).toHaveAttribute("data-cover", cover.id);
    });
  }
}

test("the cover remains usable in a compact window", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto("/");
  await expect(page.getByRole("button", { name: "Open workspace" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
  await page.getByRole("button", { name: "Change the cover" }).click();
  await expect(page.getByRole("button", { name: /Ultraviolet/ })).toBeInViewport();
  await accessible(page);
});
