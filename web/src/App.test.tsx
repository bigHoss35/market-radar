import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import axe from "axe-core";
import { describe, expect, it } from "vitest";
import App from "./App";

describe("human-friendly progressive disclosure", () => {
  it("gives every top-level job one clear home", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Trading" });

    const navigation = within(screen.getByRole("navigation", { name: "Main navigation" }));
    for (const destination of ["Trading", "Why?", "System"]) {
      expect(navigation.getByRole("button", { name: new RegExp(`^${destination}`) })).toBeInTheDocument();
    }
    expect(navigation.queryByRole("button", { name: "Operations" })).not.toBeInTheDocument();
    expect(navigation.queryByRole("button", { name: "Models" })).not.toBeInTheDocument();
    expect(navigation.queryByRole("button", { name: "Settings" })).not.toBeInTheDocument();

    fireEvent.click(navigation.getByRole("button", { name: /System/ }));
    const menu = within(screen.getByRole("menu", { name: "System tools" }));
    for (const tool of ["Companies", "Collection", "Saved data", "Add test data", "Models", "Settings"]) {
      expect(menu.getByRole("menuitem", { name: tool })).toBeInTheDocument();
    }
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("menu", { name: "System tools" })).not.toBeInTheDocument();
  });

  it("opens a calm updating market view and reveals identity and feed context", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));

    expect(await screen.findByRole("heading", { name: "Trading" })).toBeInTheDocument();
    expect((await screen.findAllByText("Preview")).length).toBeGreaterThan(0);
    expect(screen.queryByRole("slider", { name: "Replay playhead" })).not.toBeInTheDocument();
    expect(await screen.findByRole("button", { name: /XYZF/ })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    expect(screen.queryByText("A company, a security, and a listing")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Replay" }));
    expect(await screen.findByRole("slider", { name: "Replay playhead" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Company" }));
    expect(
      screen.getByRole("heading", { name: "What this symbol means" })
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Where this came from" })).toBeInTheDocument();
    expect(screen.getByText("One source. Not a verified fact.")).toBeInTheDocument();
  });

  it("starts with a plain answer and reveals one deeper layer at a time", async () => {
    render(<App />);

    expect(
      screen.getByRole("heading", { name: "Trading, with context." })
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(
      within(screen.getByRole("navigation", { name: "Main navigation" })).getByRole(
        "button",
        { name: "Why?" }
      )
    );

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
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(
      within(screen.getByRole("navigation", { name: "Main navigation" })).getByRole(
        "button",
        { name: "Why?" }
      )
    );
    await screen.findByRole("heading", { name: "What did the system know?" });

    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings" }));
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
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Add test data" }));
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
      screen.getByRole("heading", { name: "Trading, with context." })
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
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Saved data" }));
    expect(
      await screen.findByRole("heading", { name: "Saved data" })
    ).toBeInTheDocument();
    expect(await screen.findByText("Every available change is safely stored")).toBeInTheDocument();
    expect(screen.getByText("Cursor 5 of 5")).toBeInTheDocument();
    expect(screen.getByText("Where it lives")).toBeInTheDocument();
    expect(screen.queryByText(/5 objects · 7 day window/)).not.toBeVisible();
    fireEvent.click(screen.getByText("Hot"));
    expect(screen.getByText(/5 objects · 7 day window/)).toBeVisible();
  });

  it("explores company, security, listing, and ticker as separate identities", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Companies" }));

    expect(
      await screen.findByRole("heading", { name: "Companies" })
    ).toBeInTheDocument();
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByText("Practice companies")).toBeInTheDocument();
    expect(dialog.getByText("associations").closest("span")).toHaveTextContent("4 associations");
    const firstEntry = dialog.getByText("Aster Industries").closest("details");
    expect(firstEntry).not.toBeNull();
    fireEvent.click(dialog.getByText("Aster Industries"));
    const entry = within(firstEntry!);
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
    fireEvent.click(dialog.getByText("How the sources fit together"));
    expect(dialog.getAllByText("one source").length).toBeGreaterThan(0);
    expect(dialog.getByText("Company name")).toBeInTheDocument();
    fireEvent.click(dialog.getByText("Why did the resolver say this?"));
    expect(dialog.getByText("Observation stays at")).toBeInTheDocument();
    expect(dialog.getByText("listing:provider-projection:alpaca:XYZF")).toBeInTheDocument();
  });

  it("introduces live observation without exposing trading or credentials", async () => {
    render(<App />);
    fireEvent.click(screen.getByRole("button", { name: /^Open/ }));
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Collection" }));
    const operations = within(screen.getByRole("dialog"));
    await operations.findByRole("heading", {
      name: "Get ready"
    });
    fireEvent.click(operations.getByRole("button", { name: "Connect Alpaca" }));

    const dialog = within(screen.getByRole("dialog"));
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
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Collection" }));

    const dialog = within(screen.getByRole("dialog"));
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
    await screen.findByRole("heading", { name: "Trading" });
    fireEvent.click(screen.getByRole("button", { name: /System/ }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Models" }));

    const dialog = within(screen.getByRole("dialog"));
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
});
