import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import glossary from "../config/glossary.json";
import { GlossaryPanel } from "./GlossaryPanel";

describe("plain-English glossary", () => {
  it("uses complete, uniquely addressable terms and reviewed HTTPS reading links", () => {
    expect(new Set(glossary.terms.map((term) => term.id)).size).toBe(glossary.terms.length);
    for (const term of glossary.terms) {
      expect(glossary.categories).toContain(term.category);
      expect(term.meaning.trim().length).toBeGreaterThan(0);
      expect(term.example.trim().length).toBeGreaterThan(0);
      if (term.source) {
        const source = new URL(term.source);
        expect(source.protocol).toBe("https:");
        expect(source.hostname).toBe("www.investor.gov");
      }
    }
  });

  it("reveals definitions only on request and searches everyday words across categories", () => {
    render(<GlossaryPanel onClose={() => undefined} />);
    expect(screen.queryByText(/A stock represents ownership/)).not.toBeInTheDocument();
    fireEvent.change(screen.getByRole("searchbox", { name: "Find a word" }), { target: { value: "  WILD  " } });
    expect(screen.getByRole("status")).toHaveTextContent("1 word");
    fireEvent.click(screen.getByRole("button", { name: "Volatility" }));
    expect(screen.getByText(/describes movement, not direction/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "All words" }));
    expect(screen.getByRole("searchbox")).toHaveValue("  WILD  ");
    expect(screen.getByRole("button", { name: "Volatility" })).toHaveFocus();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "not-a-real-term" } });
    expect(screen.getByRole("status")).toHaveTextContent("No match");
    fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
    fireEvent.click(screen.getByRole("button", { name: "Under the hood" }));
    fireEvent.click(screen.getByRole("button", { name: "Provenance / lineage" }));
    expect(screen.getByText(/fingerprint identifies exact content; it does not prove/)).toBeInTheDocument();
  });
});
