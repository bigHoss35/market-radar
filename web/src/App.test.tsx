import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import { describe, expect, it } from "vitest";
import App from "./App";

describe("human-friendly progressive disclosure", () => {
  it("starts with a plain answer and reveals one deeper layer at a time", async () => {
    render(<App />);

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
    await screen.findByRole("heading", { name: "What did the system know?" });

    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(
      screen.getByRole("heading", { name: "Adjust the demo gently" })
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
    await screen.findByRole("heading", { name: "What did the system know?" });

    fireEvent.click(screen.getByRole("button", { name: "Bring in data" }));
    expect(
      screen.getByRole("heading", { name: "Bring data in safely" })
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
    await screen.findByRole("heading", { name: "What did the system know?" });
    const result = await axe.run(container, {
      rules: {
        // jsdom has no canvas-backed color computation; Playwright covers the
        // rendered browser experience separately.
        "color-contrast": { enabled: false }
      }
    });
    expect(result.violations).toEqual([]);
  });
});
