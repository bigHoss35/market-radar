import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import story from "../config/claim-illustration.json";
import covers from "../config/covers.json";
import { illustratedSource } from "./ClaimFlowSculpture";
import { Splash } from "./Splash";

describe("source claims become a projected view, not verified facts", () => {
  it("keeps the fictional presentation policy complete and source colors distinct", () => {
    expect(story.fictional).toBe(true);
    expect(story.steps.map((step) => step.id)).toEqual(["claims", "policy", "projection"]);
    expect(new Set(story.sources.map((source) => source.id)).size).toBe(story.sources.length);
    expect(new Set(story.sources.map((source) => source.shape)).size).toBe(story.sources.length);
    expect(new Set(story.sourcePriority)).toEqual(new Set(story.sources.map((source) => source.id)));
    expect(illustratedSource.id).toBe(story.sourcePriority[0]);
    for (const cover of covers.styles) {
      const colors = story.sources.map((source) => cover.tokens[source.color as keyof typeof cover.tokens]);
      expect(colors.every((color) => /^#[0-9a-f]{6}$/i.test(color))).toBe(true);
      expect(new Set(colors).size).toBe(story.sources.length);
    }
  });

  it("only advances on request and retains every source after projection", () => {
    const onEnter = vi.fn(); const onExplore = vi.fn();
    const before = JSON.stringify(story);
    const { container } = render(<Splash cover="smoke" onEnter={onEnter} onExplore={onExplore} onAppearance={vi.fn()} />);
    const machine = container.querySelector(".hidden-machine")!;
    const walls = [...container.querySelectorAll(".vessel-wall")].map((node) => node.outerHTML);
    expect(machine).toHaveAttribute("data-stage", "claims");
    expect(screen.queryByText(/Company name: Aster Industries/)).not.toBeInTheDocument();
    const advance = screen.getByRole("button", { name: "Follow a claim" });
    advance.focus(); fireEvent.click(advance);
    expect(machine).toHaveAttribute("data-stage", "policy");
    expect(screen.getByRole("button", { name: "See the projection" })).toHaveFocus();
    expect(screen.getByText("Name priority: B → A → C")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "See the projection" }));
    expect(machine).toHaveAttribute("data-stage", "projection");
    expect(screen.getByText("Company name: Aster Industries · B")).toBeInTheDocument();
    expect(screen.getByText("Other claims kept.")).toBeInTheDocument();
    const sources = within(screen.getByRole("list", { name: "Illustrative source claims" }));
    for (const source of story.sources) expect(sources.getByText(source.value)).toBeInTheDocument();
    expect([...container.querySelectorAll(".vessel-wall")].map((node) => node.outerHTML)).toEqual(walls);
    expect(JSON.stringify(story)).toBe(before);
    expect(onEnter).not.toHaveBeenCalled(); expect(onExplore).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Start again" }));
    expect(machine).toHaveAttribute("data-stage", "claims");
    fireEvent.click(screen.getByRole("button", { name: "Look beneath" }));
    expect(onExplore).toHaveBeenCalledTimes(1);
  });
});
