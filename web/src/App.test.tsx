import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import axe from "axe-core";
import { describe, expect, it } from "vitest";
import App from "./App";
import exploration from "./config/exploration.json";
import { isWorkspacePath } from "./navigation";
import { resolveAppearance } from "./appearance";

async function openTool(name: string) {
  fireEvent.click(await screen.findByRole("button", { name: "Explore" }));
  const target = name === "Add test data" || name === "Trace a result" ? "Saved data" : name;
  const index = exploration.layers.findIndex((layer) => layer.label === target);
  for (let i = 1; i <= index; i++) {
    fireEvent.click(screen.getByRole("button", { name: new RegExp(`^Next: ${exploration.layers[i]!.label}`) }));
  }
  fireEvent.click(screen.getByRole("button", { name: exploration.layers[index]!.action }));
  if (target !== name) fireEvent.click(await screen.findByRole("button", { name }));
}


describe("human-friendly progressive disclosure", () => {
  it("starts with one invitation and no financial dashboard clutter", async () => {
    render(<App />);
    expect(screen.getByText("Seeker")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    const navigation = within(screen.getByRole("navigation", { name: "Main navigation" }));
    expect(screen.getByRole("button", { name: "Return to Seeker welcome" })).toBeInTheDocument();
    expect(navigation.getAllByRole("button").map((button) => button.textContent)).toEqual(["Stocks", "Explore"]);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(screen.queryByRole("slider")).not.toBeInTheDocument();
    expect(screen.getAllByText("Fictional data · no real trades")).toHaveLength(1);
    expect(screen.queryByRole("heading", { name: "A day of testing ideas" })).not.toBeInTheDocument();
    fireEvent.click(navigation.getByRole("button", { name: "Explore" }));
    expect(screen.getByRole("heading", { name: "Start at the source." })).toBeInTheDocument();
    expect(screen.queryByText("Alpaca keys")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open saved data" })).not.toBeInTheDocument();
  });

  it("reveals price, then replay, then evidence in separate steps", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    fireEvent.click(await screen.findByRole("button", { name: /Aster Industries/ }));
    expect(await screen.findByRole("heading", { name: "Aster Industries" })).toBeInTheDocument();
    expect(screen.queryByRole("slider", { name: "Replay playhead" })).not.toBeInTheDocument();
    expect(screen.queryByText("What this symbol means")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Replay this day" }));
    expect(await screen.findByRole("slider", { name: "Replay playhead" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Read this moment" }));
    expect(screen.queryByRole("slider", { name: "Replay playhead" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "What this symbol means" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Where this came from" })).toBeInTheDocument();
    expect(screen.getByText("One source. Not a verified fact.")).toBeInTheDocument();
  });

  it("starts with a plain answer and reveals one deeper layer at a time", async () => {
    render(<App />);

    expect(
      screen.getByRole("heading", { name: "Seeker" })
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Trace a result");

    expect(
      await screen.findByRole("heading", { name: "What did the system know?" })
    ).toBeInTheDocument();
    expect(screen.getByText("Market activity was observed")).toBeInTheDocument();
    expect(screen.queryByText("Show technical fingerprints")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Show me why" }));
    expect(
      await screen.findByRole("heading", { name: "Why did the state change?" })
    ).toBeInTheDocument();
    expect(screen.getByText("Company filing", { selector: "h3" })).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "How were sources combined?" })
    );
    expect(
      await screen.findByRole("heading", {
        name: "What happened when sources disagreed?"
      })
    ).toBeInTheDocument();
    expect(screen.getByText("Selected by policy")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Verify the audit trail" }));
    expect(
      await screen.findByRole("heading", { name: "Can this result be reproduced?" })
    ).toBeInTheDocument();
    expect(screen.getByText("Show technical fingerprints")).toBeInTheDocument();
  });

  it("supports friendly runtime setting review before activation", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Trace a result");
    await screen.findByRole("heading", { name: "What did the system know?" });

    await openTool("Settings");
    expect(
      screen.getByRole("heading", { name: "Settings" })
    ).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText(/Radio mention first/));
    fireEvent.click(screen.getByRole("button", { name: "Review changes" }));

    await waitFor(() => {
      expect(screen.getAllByText("Passed")).toHaveLength(2);
    });
    expect(
      screen.getByText(/current evidence will stay intact/i)
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Activate for this session" })
    ).toBeEnabled();
  });

  it("guides a fictional observation through review and receipt-first storage", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Add test data");
    expect(
      screen.getByRole("heading", { name: "Add test data" })
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Radio or transcript/ }));
    expect(
      screen.getByRole("heading", { name: "Describe what the source observed" })
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Review intake" }));
    expect(
      screen.getByText(/Raw bytes and a server-timestamped receipt/)
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Store observation" }));

    expect(
      await screen.findByRole("heading", {
        name: "The observation is in the intake inbox"
      })
    ).toBeInTheDocument();
    expect(screen.getByText(/sealed replay is unchanged/i)).toBeInTheDocument();
    expect(screen.getByText(/quality checks/)).toBeInTheDocument();
  });

  it("has no automatically detectable accessibility violations on first view", async () => {
    const { container } = render(<App />);
    expect(
      screen.getByRole("heading", { name: "Seeker" })
    ).toBeInTheDocument();
    const result = await axe.run(container, {
      rules: {
        // jsdom has no canvas-backed color computation; Playwright covers the
        // rendered browser experience separately.
        "color-contrast": { enabled: false }
      }
    });
    expect(result.violations).toEqual([]);
  });

  it("explains automated CDC and storage without exposing everything at once", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Saved data");
    expect(
      await screen.findByRole("heading", { name: "Saved data" })
    ).toBeInTheDocument();
    expect(await screen.findByText("Every available change is safely stored")).toBeInTheDocument();
    expect(screen.queryByText("Cursor 5 of 5")).not.toBeInTheDocument();
    expect(screen.getByText("Where it lives")).toBeInTheDocument();
    expect(screen.queryByText(/5 objects · 7 day window/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Where it lives" }));
    fireEvent.click(screen.getByRole("button", { name: /Hot Ready for the screen/ }));
    expect(screen.getByText(/5 objects · 7 day window/)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Saved data paths" }));
    expect(screen.getByRole("button", { name: "Where it lives" })).toHaveFocus();
    fireEvent.click(screen.getByRole("button", { name: "Collection progress" }));
    expect(screen.getByText("Cursor 5 of 5")).toBeInTheDocument();
  });

  it("explores company, security, listing, and ticker as separate identities", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Companies");

    expect(
      await screen.findByRole("heading", { name: "Companies" })
    ).toBeInTheDocument();
    const dialog = within(screen.getByRole("main"));
    expect(dialog.getByText("Practice companies")).toBeInTheDocument();
    expect(dialog.getByText("associations").closest("span")).toHaveTextContent("4 associations");
    fireEvent.click(dialog.getByRole("button", { name: /Aster Industries/ }));
    const entry = within(dialog.getByRole("region", { name: "Aster Industries" }));
    expect(entry.getByText("Company claim")).toBeInTheDocument();
    expect(entry.getByText("Projected security")).toBeInTheDocument();
    expect(entry.getByText(/not been promoted to canonical truth/i)).toBeInTheDocument();

    fireEvent.change(dialog.getByLabelText("Find a company or symbol"), {
      target: { value: "XYZF" }
    });
    fireEvent.click(dialog.getByRole("button", { name: "Search" }));
    expect(
      await dialog.findByRole("heading", { name: "XYZF has one supported path" })
    ).toBeInTheDocument();
    expect(dialog.getByText("Provisional projection")).toBeInTheDocument();
    expect(dialog.getByText(/original market observation keeps its own provider identity/i)).toBeInTheDocument();
    expect(dialog.getByRole("heading", { name: "Our current view" })).toBeInTheDocument();
    expect(dialog.getAllByText("One source").length).toBeGreaterThan(0);
    expect(dialog.getByText("Company name")).toBeInTheDocument();
    fireEvent.click(dialog.getByText("Why did the resolver say this?"));
    expect(dialog.getByText("Observation stays at")).toBeInTheDocument();
    expect(dialog.getByText("listing:provider-projection:alpaca:XYZF")).toBeInTheDocument();
  });

  it("introduces live observation without exposing trading or credentials", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Collection");
    const operations = within(screen.getByRole("main"));
    await operations.findByRole("heading", {
      name: "Get ready"
    });
    fireEvent.click(operations.getByRole("button", { name: "Connect Alpaca" }));

    const dialog = within(screen.getByRole("main"));
    expect(
      dialog.getByRole("heading", { name: "Connection" })
    ).toBeInTheDocument();
    expect(dialog.getByText("No trades")).toBeInTheDocument();
    expect(await dialog.findByText("Credentials are not configured")).toBeInTheDocument();
    expect(dialog.queryByText("Daily collection is paused")).not.toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "Daily schedule" }));
    expect(dialog.getByText("Daily collection is paused")).toBeInTheDocument();
    expect(dialog.getByText("Identity first")).toBeInTheDocument();
    expect(dialog.getByText("Record and seal")).toBeInTheDocument();
    expect(dialog.getByText("Build training data")).toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "Setup" }));
    expect(dialog.getByLabelText("Alpaca API key ID")).toHaveValue("");
    expect(dialog.getByLabelText("Alpaca secret key")).toHaveAttribute("type", "password");
  });

  it("reveals one session action before operational evidence", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Collection");

    const dialog = within(screen.getByRole("main"));
    expect(
      await dialog.findByRole("heading", {
        name: "Get ready"
      })
    ).toBeInTheDocument();
    expect(dialog.getByText("No trades")).toBeInTheDocument();
    expect(dialog.getByRole("button", { name: "Connect Alpaca" })).toBeInTheDocument();
    expect(dialog.queryByText("Alpaca keys")).not.toBeInTheDocument();
    expect(dialog.queryByText("Live data")).not.toBeInTheDocument();

    fireEvent.click(dialog.getByRole("button", { name: "See checks" }));
    expect(dialog.getByText("Alpaca keys")).toBeInTheDocument();
    expect(dialog.getByText("Live data")).toBeInTheDocument();
    expect(dialog.getByText("Connection history")).toBeInTheDocument();
  });

  it("reveals a pooled fictional model and its evaluation one layer at a time", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Start with a company." });
    await openTool("Models");

    const dialog = within(screen.getByRole("main"));
    expect(
      await dialog.findByRole("heading", { name: "Prediction lab" })
    ).toBeInTheDocument();
    expect(dialog.getByText("Fictional model")).toBeInTheDocument();
    expect(dialog.getByText("No orders")).toBeInTheDocument();
    expect(dialog.getByText(/One shared model · 4 fictional stocks/)).toBeInTheDocument();
    expect(dialog.queryByText("Pooled baseline error")).not.toBeInTheDocument();

    fireEvent.click(dialog.getByText("Tuning"));
    expect(dialog.getByText(/5 allowed settings were compared across 3 expanding time folds/)).toBeVisible();
    expect(dialog.getByText("Sealed holdout not used for tuning")).toBeVisible();

    fireEvent.click(dialog.getByRole("button", { name: "All topics" }));
    fireEvent.click(dialog.getByText("Evaluation"));
    expect(dialog.getByText("Pooled baseline error")).toBeVisible();
    expect(dialog.getByText(/does not estimate profit/i)).toBeVisible();

    fireEvent.click(dialog.getByRole("button", { name: "All topics" }));
    fireEvent.click(dialog.getByText("Training data"));
    expect(await dialog.findByText("Waiting for a sealed replay")).toBeVisible();
    expect(dialog.getByText(/features partition by UTC knowledge date/i)).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Build latest private data product" })
    ).toBeDisabled();
  });

  it("persists appearance without changing the data or route", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: "Change the mood" }));
    fireEvent.click(screen.getByRole("button", { name: /Ultraviolet/ }));
    expect(document.documentElement.dataset.appearance).toBe("ultraviolet");
    expect(window.localStorage.getItem("market-radar.mood")).toBe("ultraviolet");
    expect(document.documentElement.style.getPropertyValue("--font-heading")).toContain("Georgia");
    expect(window.location.hash).toBe("");
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    expect(await screen.findByRole("heading", { name: "Start with a company." })).toBeInTheDocument();
    expect(document.documentElement.dataset.appearance).toBe("ultraviolet");
    expect(resolveAppearance("obsolete").id).toBe("smoke");
  });

  it("allowlists navigation without interpreting unknown routes as actions", () => {
    for (const path of ["", "stocks", "stocks/XYZF/replay", "explore/models/open", "explore/saved/trace"]) {
      expect(isWorkspacePath(path)).toBe(true);
    }
    for (const path of ["stocks/XYZF/buy", "explore/unknown", "explore/collection/start", "https://example.com", "main-content"]) {
      expect(isWorkspacePath(path)).toBe(false);
    }
  });
});
