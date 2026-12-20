import { expect, test } from "@playwright/test";
import axe from "axe-core";

test("shows an updating stock dashboard with progressive identity context", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await expect(page.getByRole("heading", { name: "Market now" })).toBeVisible();
  await expect(page.getByText(/Spoofed live feed|Fictional preview/)).toBeVisible();
  const playhead = page.getByRole("slider", { name: "Replay playhead" });
  await expect(playhead).toHaveCount(0);
  await page.getByRole("button", { name: "Replay session" }).click();
  await expect(playhead).toBeVisible();
  await page.getByRole("button", { name: "Go to first observation" }).click();
  await expect(playhead).toHaveValue("0");
  await expect(page.getByText("Initial state", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Inspect stock" }).click();
  await expect(page.getByText(/Initialized as Range-bound/)).toBeVisible();
  await page.getByRole("button", { name: "Play replay" }).click();
  await expect(playhead).not.toHaveValue("0");
  await expect(
    page.getByRole("heading", { name: "Company → security → listing" })
  ).toBeVisible();
  await expect(page.getByText("Local fictional session; not exchange data")).toBeVisible();
});

test("keeps the strategy lab simulation-only and reveals its roles gently", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await expect(
    page.getByRole("heading", { name: "Strategy lab" })
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Open simulation" })).toBeVisible();
  await expect(page.getByText("Momentum", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Open simulation" }).click();
  await expect(page.getByText("Momentum", { exact: true })).toBeVisible();
  await expect(page.getByText("Volatility Avoidance", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "End-of-day review" })).toBeVisible();
});

test("walks from a simple answer to a verifiable audit", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: "Explain", exact: true }).click();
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
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: "Explain", exact: true }).click();
  await page.getByRole("button", { name: "Config" }).click();
  const dialog = page.getByRole("dialog");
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
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: /Data/ }).click();
  await page.getByRole("menuitem", { name: /Add an observation/ }).click();
  const dialog = page.getByRole("dialog");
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
    page.getByRole("heading", { name: "Market now" })
  ).toBeVisible();
});

test("keeps the initial view visually calm", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveScreenshot("calm-overview.png", {
    fullPage: true,
    animations: "disabled",
    maxDiffPixels: 80
  });
});

test("keeps the task menu usable in a narrow browser", async ({ page }) => {
  await page.setViewportSize({ width: 667, height: 763 });
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: /Data/ }).click();
  const menu = page.getByRole("menu", { name: "Data tasks" });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: /Find an entity/ })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: /Add an observation/ })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: /Check the pipeline/ })).toBeVisible();
});

test("reveals automated intake health and tier details progressively", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: /Data/ }).click();
  await page.getByRole("menuitem", { name: /Check the pipeline/ }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Every available change is safely stored")).toBeVisible();
  await expect(dialog.getByText(/Cursor \d+ of \d+/)).toBeVisible();
  await dialog.getByText("Hot", { exact: true }).click();
  await expect(dialog.getByText(/\d+ objects · 7 day window/)).toBeVisible();
});

test("keeps the ticker universe claim-based and progressively disclosed", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: /Data/ }).click();
  await page.getByRole("menuitem", { name: /Find an entity/ }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "Find an entity" })
  ).toBeVisible();
  await expect(dialog.getByText(/claims are being compared|One external source is loaded|Fictional seed universe/)).toBeVisible();
  const firstCompany = dialog.locator(".universe-entry").first();
  await firstCompany.locator("summary").click();
  await expect(firstCompany.getByText("Projected security")).toBeVisible();
  await expect(firstCompany.getByText(/not been promoted to canonical truth/i)).toBeVisible();
  await dialog.getByLabel("Find a company, ticker, or CIK").fill("XYZF");
  await dialog.getByRole("button", { name: "Search", exact: true }).click();
  await expect(
    dialog.getByRole("heading", { name: "XYZF has one supported path" })
  ).toBeVisible();
  await expect(dialog.getByText("Provisional projection")).toBeVisible();
  const fusion = dialog.getByText(/How the sources (fit together|disagree)/);
  await expect(fusion).toBeVisible();
  if ((await fusion.textContent())?.includes("fit together")) {
    await fusion.click();
  }
  await expect(dialog.getByText("Company name")).toBeVisible();
  await dialog.getByText("Why did the resolver say this?").click();
  await expect(dialog.getByText("listing:provider-projection:alpaca:XYZF")).toBeVisible();
});

test("keeps live observation read-only and credentials progressively disclosed", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: "Operations" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Open market data setup" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "Market data" })
  ).toBeVisible();
  await expect(dialog.getByText("Observation only")).toBeVisible();
  await expect(dialog.getByText(/No broker or order path/i)).toBeVisible();
  await expect(dialog.getByText("Automatic daily workflow")).toBeVisible();
  await expect(dialog.getByText("Identity first", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Record and seal", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Build training data", { exact: true })).toBeVisible();
  await expect(dialog.getByText("See lineage and safeguards")).toBeVisible();
  await expect(dialog.getByText("Credentials are not configured")).toBeVisible();
  await expect(dialog.getByLabel("Alpaca secret key")).toHaveAttribute("type", "password");
  await dialog.getByRole("button", { name: "Operations" }).click();
  await expect(
    page.getByRole("dialog").getByRole("heading", {
      name: "Prepare next session"
    })
  ).toBeVisible();
});

test("shows one next session action before progressively disclosed evidence", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: "Operations" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", {
      name: "Prepare next session"
    })
  ).toBeVisible();
  await expect(dialog.getByText("Observation only · no orders")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Open market data setup" })).toBeVisible();
  await expect(dialog.getByText("Credentials")).not.toBeVisible();
  await expect(dialog.getByText("Observed stream proof")).not.toBeVisible();

  await dialog.getByRole("button", { name: "Review checks" }).click();
  await expect(dialog.getByText("Credentials")).toBeVisible();
  await expect(dialog.getByText("Observed stream proof")).toBeVisible();
  await expect(dialog.getByText("Heartbeat and recovery")).toBeVisible();
});

test("opens the fingerprinted prediction lab without exposing an action path", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Explore the market/ }).click();
  await page.getByRole("button", { name: "Models" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "Prediction lab" })
  ).toBeVisible();
  await expect(dialog.getByText("Experimental fictional challenger")).toBeVisible();
  await expect(dialog.getByText("No orders")).toBeVisible();
  await dialog.getByText("How autotuning stays honest").click();
  await expect(dialog.getByText(/5 allowed settings were compared across 3 expanding time folds/)).toBeVisible();
  await dialog.getByText("Trace one prediction").click();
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
