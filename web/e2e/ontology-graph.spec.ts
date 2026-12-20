import { expect, test, type Page } from "@playwright/test";
import axe from "axe-core";

async function accessible(page: Page) {
  await page.addScriptTag({ content: axe.source });
  expect(await page.evaluate(async () => (await (window as unknown as { axe: typeof axe }).axe.run()).violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })))).toEqual([]);
}

for (const width of [1280, 390]) {
  test(`follows the glass surface into the actual ontology at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    const mutations: string[] = [];
    page.on("request", (request) => { if (!["GET", "HEAD"].includes(request.method())) mutations.push(request.url()); });
    await page.goto("/");
    await page.getByRole("button", { name: "Look beneath", exact: true }).click();
    await expect(page).toHaveURL(/#explore\/companies\/map$/);
    await expect(page.getByRole("heading", { name: "company", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Explore legal entity", exact: true }).click();
    await expect(page.getByRole("heading", { name: "legal entity", exact: true })).toBeFocused();
    const node = page.getByRole("button", { name: "Explore company", exact: true });
    const position = await node.getAttribute("style");
    await page.getByRole("button", { name: "Rotate right", exact: true }).click();
    await expect(node).not.toHaveAttribute("style", position!);
    await page.getByRole("button", { name: "Tilt up", exact: true }).click();
    await page.getByRole("button", { name: "Zoom in", exact: true }).click();
    await page.getByRole("button", { name: "Reset view", exact: true }).click();
    await expect(node).toHaveAttribute("style", position!);
    const stage = page.locator(".ontology-stage");
    const box = (await stage.boundingBox())!;
    await page.mouse.move(box.x + 20, box.y + 20);
    await page.mouse.down();
    await page.mouse.move(box.x + 90, box.y + 55, { steps: 4 });
    await page.mouse.up();
    await expect(node).not.toHaveAttribute("style", position!);
    await page.getByRole("button", { name: "Reset view", exact: true }).click();
    await page.getByRole("button", { name: "Identity & source", exact: true }).click();
    await expect(page.getByText("https://example.org/market-radar/security-master#LegalEntity", { exact: true })).toBeVisible();
    await accessible(page);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    await page.evaluate(() => window.scrollTo(0, 0));
    await expect(page).toHaveScreenshot(`ontology-${width}.png`, { fullPage: true, animations: "disabled" });
    await page.getByRole("button", { name: "Follow a connection", exact: true }).click();
    await expect(page.locator(".ontology-relations")).toBeVisible();
    await page.locator(".ontology-relations").getByRole("button", { name: "← is a kind of company", exact: true }).click();
    await expect(page.getByRole("heading", { name: "company", exact: true })).toBeFocused();
    await page.getByRole("searchbox", { name: "Find a concept" }).fill("common stock");
    await page.getByRole("button", { name: "common stock Type", exact: true }).click();
    await expect(page.getByRole("heading", { name: "common stock", exact: true })).toBeFocused();
    await page.getByRole("button", { name: "How to read this" }).click();
    await accessible(page);
    await page.reload();
    await expect(page.getByRole("heading", { name: "company", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "← Back to companies" }).click();
    await page.getByRole("button", { name: "Explore the data model ↗" }).click();
    await expect(page.getByRole("heading", { name: "Under the surface" })).toBeVisible();
    expect(mutations).toEqual([]);
  });
}

test("reduced motion and keyboard entry do not require hover", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  const beneath = page.getByRole("button", { name: "Look beneath", exact: true });
  await beneath.focus();
  await expect(page.locator(".machine-detail")).toHaveCSS("opacity", "1");
  await beneath.press("Enter");
  await page.getByRole("button", { name: "Explore legal entity", exact: true }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "legal entity", exact: true })).toBeFocused();
  await accessible(page);
});

test("the mist reveal is pointer-driven, bounded and reset on leaving", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  const surface = page.locator(".hidden-machine");
  const box = (await surface.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await expect(surface).toHaveAttribute("data-hover", "true");
  await expect(page.locator(".machine-detail")).toHaveCSS("opacity", "1");
  await page.mouse.move(5, 5);
  await expect(surface).toHaveAttribute("data-hover", "false");
  await expect(page.locator(".machine-detail")).toHaveCSS("opacity", "0");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await expect(surface).toHaveAttribute("data-hover", "false");
});
