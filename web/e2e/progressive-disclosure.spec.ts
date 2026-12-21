import { expect, test } from "@playwright/test";
import axe from "axe-core";
import { openTool, chooseCompany } from "./exploration-helpers";

test.beforeEach(async ({ page }) => { await page.clock.setFixedTime(new Date("2026-12-20T14:45:00Z")); });

test("reveals a company, its price, replay, then the evidence", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await expect(page.getByRole("heading", { name: "Start with a company." })).toBeVisible();
  await expect(page.getByRole("img")).toHaveCount(0);
  await expect(page.getByRole("slider")).toHaveCount(0);
  await expect(page.getByText("Fictional data · no real trades")).toHaveCount(1);
  await chooseCompany(page);
  await expect(page.getByRole("slider")).toHaveCount(0);
  await page.getByRole("button", { name: "Replay this day" }).click();
  const playhead = page.getByRole("slider", { name: "Replay playhead" });
  await page.getByRole("button", { name: "Go to first observation" }).click();
  await expect(playhead).toHaveValue("0");
  await page.getByRole("button", { name: "Read this moment" }).click();
  await expect(playhead).toHaveCount(0);
  await expect(page.getByText(/Initialized as Range-bound/)).toBeVisible();
  await expect(page.getByRole("heading", { name: "What this symbol means" })).toBeVisible();
  await expect(page.getByText("One source. Not a verified fact.")).toBeVisible();
  await page.goBack();
  await page.getByRole("button", { name: "Play replay" }).click();
  await expect(playhead).not.toHaveValue("0");
});

test("keeps simulation a deliberate whole-portfolio branch", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await chooseCompany(page);
  await expect(page.getByText("Follow the move", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Explore a simulation" }).click();
  await expect(page.getByRole("heading", { name: "A day of testing ideas" })).toBeVisible();
  await expect(page.getByText("Simulated money · whole portfolio")).toBeVisible();
  await expect(page.getByText("Follow the move", { exact: true })).toBeVisible();
  await expect(page.getByText("Avoid wild swings", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Day summary" })).toBeVisible();
});

test("walks from a simple answer to a verifiable audit", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Trace a result");
  await expect(
    page.getByRole("heading", { name: "What did the system know?" })
  ).toBeVisible();
  await expect(page.getByText("Show technical fingerprints")).toHaveCount(0);

  await page.getByRole("button", { name: "Show me why" }).click();
  await expect(
    page.getByRole("heading", { name: "Why did the state change?" })
  ).toBeVisible();

  await page.getByRole("button", { name: "How were sources combined?" }).click();
  await expect(page.getByText("Selected by policy")).toBeVisible();

  await page.getByRole("button", { name: "Verify the audit trail" }).click();
  await expect(page.getByText("Show technical fingerprints")).toBeVisible();
});

test("reviews a runtime policy before activating it", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Trace a result");
  await openTool(page, "Settings");
  const dialog = page.locator(".embedded-panel");
  const radioFirst = dialog.getByLabel(/Radio mention first/);
  const useRadioFirst = !(await radioFirst.isChecked());
  if (useRadioFirst) {
    await radioFirst.check();
  } else {
    await dialog.getByLabel(/Company filing first/).check();
  }
  await dialog.getByRole("button", { name: "Review changes" }).click();
  await expect(dialog.getByText("Passed")).toHaveCount(2);
  await expect(
    dialog.getByRole("button", { name: "Activate for this session" })
  ).toBeEnabled();
  await dialog.getByRole("button", { name: "Activate for this session" }).click();
  await expect(
    dialog.getByText(
      /Updated in this browser preview|active, durable|active for this server session/
    )
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await openTool(page, "Trace a result");
  await page.getByRole("button", { name: "Show me why" }).click();
  await page.getByRole("button", { name: "How were sources combined?" }).click();
  const selectedValue = useRadioFirst ? "Rumored pause" : "Operating";
  await expect(
    page.locator(".fusion-answer").getByText(selectedValue, { exact: true })
  ).toBeVisible();
  await expect(
    page.getByText(
      useRadioFirst
        ? /considered the radio mention first/
        : /considered the company filing first/
    )
  ).toBeVisible();
});

test("stores a reviewed fictional observation without changing sealed replay", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Add test data");
  const dialog = page.locator(".embedded-panel");
  await dialog.getByRole("button", { name: /Market change/ }).click();
  await dialog.getByLabel("Observed value").fill("10.08");
  await dialog.getByRole("button", { name: "Review intake" }).click();
  await expect(dialog.getByText(/server-timestamped receipt/)).toBeVisible();
  await dialog.getByRole("button", { name: "Store observation" }).click();
  await expect(
    dialog.getByRole("heading", { name: "The observation is in the intake inbox" })
  ).toBeVisible();
  await expect(dialog.getByText(/sealed replay is unchanged/i)).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(
    page.getByRole("heading", { name: "Saved data", exact: true })
  ).toBeVisible();
});

for (const viewport of [
  { name: "desktop", width: 1280, height: 720, snapshot: "calm-overview.png" },
  { name: "wide", width: 1504, height: 781, snapshot: "splash-wide.png" },
  { name: "mobile", width: 390, height: 844, snapshot: "splash-mobile.png" }
]) {
  test(`keeps the welcome readable at ${viewport.name} size`, async ({ page }) => {
    await page.setViewportSize({ width: viewport.width, height: viewport.height });
    await page.goto("/");
    await expect(page.getByRole("button", { name: "Open workspace" })).toBeInViewport();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(viewport.width);
    await expect(page).toHaveScreenshot(viewport.snapshot, {
      fullPage: true,
      animations: "disabled",
      maxDiffPixels: 80
    });
  });
}

test("exploration has one layer at a time and a browser-history trail", async ({ page }) => {
  await page.setViewportSize({ width: 667, height: 763 });
  await page.goto("/");
  await page.getByRole("button", { name: "Open workspace" }).click();
  await page.getByRole("button", { name: "Explore", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Start at the source." })).toBeVisible();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Open saved data" })).toHaveCount(0);
  await page.getByRole("button", { name: /Next: Companies/ }).click();
  await expect(page.getByRole("heading", { name: "Put a name to it." })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("heading", { name: "Start at the source." })).toBeVisible();
  await page.goForward();
  await expect(page.getByRole("heading", { name: "Put a name to it." })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Put a name to it." })).toBeVisible();
  await page.getByRole("link", { name: "Skip to main content" }).focus();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#explore\/companies$/);
  await expect(page.getByRole("main")).toBeFocused();
});

test("reveals automated intake health and tier details progressively", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Saved data");
  const dialog = page.locator(".embedded-panel");
  await expect(dialog.getByText("Every available change is safely stored")).toBeVisible();
  await expect(dialog.getByText(/Cursor \d+ of \d+/)).toHaveCount(0);
  await dialog.getByRole("button", { name: "Where it lives" }).click();
  await dialog.getByRole("button", { name: /Hot Ready for the screen/ }).click();
  await expect(dialog.getByText(/\d+ objects · 7 day window/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: /Warm/ })).toHaveCount(0);
  await dialog.getByRole("button", { name: "Storage layers" }).click();
  await expect(dialog.getByRole("button", { name: /Hot Ready for the screen/ })).toBeFocused();
  await dialog.getByRole("button", { name: "Saved data paths" }).click();
  await expect(dialog.getByRole("button", { name: "Where it lives" })).toBeFocused();
  await dialog.getByRole("button", { name: "Collection progress" }).click();
  await expect(dialog.getByText(/Cursor \d+ of \d+/)).toBeVisible();
});

test("keeps the ticker universe claim-based and progressively disclosed", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Companies");
  const dialog = page.locator(".embedded-panel");
  await expect(
    dialog.getByRole("heading", { name: "Companies" })
  ).toBeVisible();
  await expect(dialog.getByText(/claims are being compared|One external source is loaded|Practice companies/)).toBeVisible();
  await dialog.getByRole("button", { name: /Aster Industries/ }).click();
  const firstCompany = dialog.getByRole("region", { name: "Aster Industries" });
  await expect(firstCompany.getByText("Projected security")).toBeVisible();
  await expect(firstCompany.getByText(/not been promoted to canonical truth/i)).toBeVisible();
  await dialog.getByLabel("Find a company or symbol").fill("XYZF");
  await dialog.getByRole("button", { name: "Search", exact: true }).click();
  await expect(
    dialog.getByRole("heading", { name: "XYZF has one supported path" })
  ).toBeVisible();
  await expect(dialog.getByText("Provisional projection")).toBeVisible();
  await expect(dialog.getByRole("heading", { name: "Our current view" })).toBeVisible();
  await expect(dialog.getByText("Company name")).toBeVisible();
  await dialog.getByText("Why did the resolver say this?").click();
  await expect(dialog.getByText("listing:provider-projection:alpaca:XYZF")).toBeVisible();
});

test("keeps live observation read-only and credentials progressively disclosed", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Collection");
  await page.locator(".embedded-panel").getByRole("button", { name: "Connect Alpaca" }).click();
  const dialog = page.locator(".embedded-panel");
  await expect(
    dialog.getByRole("heading", { name: "Connection" })
  ).toBeVisible();
  await expect(dialog.getByText("No trades")).toBeVisible();
  await expect(dialog.getByText("Automatic daily workflow")).not.toBeVisible();
  await dialog.getByRole("button", { name: "Daily schedule" }).click();
  await expect(dialog.getByText("Automatic daily workflow")).toBeVisible();
  await expect(dialog.getByText("Identity first", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Record and seal", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Build training data", { exact: true })).toBeVisible();
  await expect(dialog.getByText("See lineage and safeguards")).toBeVisible();
  await expect(dialog.getByText("Credentials are not configured")).toBeVisible();
  await dialog.getByRole("button", { name: "Setup", exact: true }).click();
  await expect(dialog.getByLabel("Alpaca secret key")).toHaveAttribute("type", "password");
  await dialog.getByRole("button", { name: "Get ready" }).click();
  await expect(
    page.locator(".embedded-panel").getByRole("heading", {
      name: "Get ready"
    })
  ).toBeVisible();
});

test("shows one next session action before progressively disclosed evidence", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Collection");
  const dialog = page.locator(".embedded-panel");
  await expect(
    dialog.getByRole("heading", {
      name: "Get ready"
    })
  ).toBeVisible();
  await expect(dialog.getByText("No trades")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Connect Alpaca" })).toBeVisible();
  await expect(dialog.getByText("Alpaca keys")).not.toBeVisible();
  await expect(dialog.getByText("Live data")).not.toBeVisible();

  await dialog.getByRole("button", { name: "See checks" }).click();
  await expect(dialog.getByText("Alpaca keys")).toBeVisible();
  await expect(dialog.getByText("Live data")).toBeVisible();
  await expect(dialog.getByText("Connection history")).toBeVisible();
});

test("opens the fingerprinted prediction lab without exposing an action path", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^Open/ }).click();
  await openTool(page, "Models");
  const dialog = page.locator(".embedded-panel");
  await expect(
    dialog.getByRole("heading", { name: "Prediction lab" })
  ).toBeVisible();
  await expect(dialog.getByText("Fictional model")).toBeVisible();
  await expect(dialog.getByText("No orders")).toBeVisible();
  await dialog.getByText("Tuning").click();
  await expect(dialog.getByText(/5 allowed settings were compared across 3 expanding time folds/)).toBeVisible();
  await dialog.getByRole("button", { name: "All topics" }).click();
  await dialog.getByText("Trace a prediction").click();
  await expect(dialog.getByText("Feature row", { exact: true })).toBeVisible();
  await expect(dialog.getByText(/cannot promote itself/i)).toBeVisible();
});

test("has no automated accessibility violations in the rendered overview", async ({
  page
}) => {
  await page.goto("/");
  await page.addScriptTag({ content: axe.source });
  const violations = await page.evaluate(async () => {
    const axeApi = (
      window as unknown as {
        axe: {
          run: () => Promise<{
            violations: Array<{ id: string; impact: string | null }>;
          }>;
        };
      }
    ).axe;
    const result = await axeApi.run();
    return result.violations.map(({ id, impact }) => ({ id, impact }));
  });
  expect(violations).toEqual([]);
});
