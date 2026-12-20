import { expect, type Page } from "@playwright/test";
import exploration from "../src/config/exploration.json" with { type: "json" };

export async function openTool(page: Page, name: string) {
  await page.getByRole("button", { name: "Explore", exact: true }).click();
  const target = name === "Add test data" || name === "Trace a result" ? "Saved data" : name;
  const index = exploration.layers.findIndex((layer) => layer.label === target);
  for (let i = 1; i <= index; i++) {
    await page.getByRole("button", { name: new RegExp(`^Next: ${exploration.layers[i]!.label}`) }).click();
  }
  await page.getByRole("button", { name: exploration.layers[index]!.action }).click();
  if (target !== name) await page.getByRole("button", { name, exact: true }).click();
}

export async function chooseCompany(page: Page) {
  await page.getByRole("button", { name: /Aster Industries/ }).click();
  await expect(page.getByRole("heading", { name: "Aster Industries" })).toBeVisible();
}
