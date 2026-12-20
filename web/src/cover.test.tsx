import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import App from "./App";
import covers from "./config/covers.json";
import { readAppearance, resolveAppearance } from "./appearance";

describe("one mood across the welcome and workspace", () => {
  it("offers three covers with no rejected tagline or replacement pitch", () => {
    render(<App />);
    expect(screen.getByRole("heading", { name: "Seeker", level: 1 })).toBeInTheDocument();
    expect(screen.queryByText(/Trading, with context|Watch stocks|I know data/i)).not.toBeInTheDocument();
    for (const cover of covers.styles) {
      fireEvent.click(screen.getByRole("button", { name: "Change the mood" }));
      expect(screen.getAllByRole("button", { pressed: true })).toHaveLength(1);
      fireEvent.click(screen.getByRole("button", { name: new RegExp(cover.label) }));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", cover.id);
      expect(window.localStorage.getItem("market-radar.mood")).toBe(cover.id);
      expect(document.documentElement.dataset.appearance).toBe(cover.id);
      expect(window.location.hash).toBe("");
    }
  });

  it("migrates the approved cover ahead of the old independent workspace mood", () => {
    window.localStorage.setItem("market-radar.appearance", "plum");
    window.localStorage.setItem("market-radar.cover", "opal");
    render(<App />);
    expect(screen.getByRole("main")).toHaveAttribute("data-cover", "opal");
    expect(document.documentElement.dataset.appearance).toBe("opal");
    fireEvent.click(screen.getByRole("button", { name: "Change the mood" }));
    fireEvent.click(screen.getByRole("button", { name: /Ultraviolet/ }));
    expect(document.documentElement.dataset.appearance).toBe("ultraviolet");
    expect(window.localStorage.getItem("market-radar.mood")).toBe("ultraviolet");
    // Old preferences are retained for compatibility; only the new allowlisted ID is written.
    expect(window.localStorage.getItem("market-radar.appearance")).toBe("plum");
  });

  it("falls back safely for unknown or inaccessible preferences", () => {
    expect(resolveAppearance("obsolete").id).toBe(covers.default);
    expect(resolveAppearance("specimen").id).toBe(covers.default);
    expect(resolveAppearance(null).id).toBe(covers.default);
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => { throw new Error("Storage disabled"); });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("Storage disabled"); });
    try {
      render(<App />);
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", covers.default);
      fireEvent.click(screen.getByRole("button", { name: "Change the mood" }));
      fireEvent.click(screen.getByRole("button", { name: /Opal/ }));
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", "opal");
    } finally { get.mockRestore(); set.mockRestore(); }
  });

  it("migrates legacy moods only when no current cover was selected", () => {
    for (const [previous, current] of [["ember", "smoke"], ["sea-glass", "opal"], ["plum", "ultraviolet"]]) {
      window.localStorage.setItem("market-radar.appearance", previous!);
      expect(readAppearance().id).toBe(current);
    }
    window.localStorage.setItem("market-radar.mood", "opal");
    window.localStorage.setItem("market-radar.cover", "ultraviolet");
    expect(readAppearance().id).toBe("opal");
    window.localStorage.setItem("market-radar.mood", "unknown");
    expect(readAppearance().id).toBe("smoke");
  });

  it("defines complete, matching token sets with readable semantic colors", () => {
    function luminance(hex: string) {
      const rgb = hex.slice(1).match(/../g)!.map((channel) => parseInt(channel, 16) / 255)
        .map((channel) => channel <= .04045 ? channel / 12.92 : ((channel + .055) / 1.055) ** 2.4);
      return rgb[0]! * .2126 + rgb[1]! * .7152 + rgb[2]! * .0722;
    }
    function contrast(a: string, b: string) {
      const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
      return (high! + .05) / (low! + .05);
    }
    for (const { tokens } of covers.styles) {
      expect(tokens.canvas).toBe(tokens["veil-canvas"]);
      expect(tokens.ink).toBe(tokens["veil-ink"]);
      expect(Object.keys(tokens).sort()).toEqual(Object.keys(covers.styles[0]!.tokens).sort());
      for (const surface of [tokens.canvas, tokens.surface, tokens["surface-soft"]]) {
        for (const ink of [tokens.ink, tokens.muted, tokens.accent, tokens.positive, tokens.negative, tokens.amber]) {
          expect(contrast(ink, surface)).toBeGreaterThanOrEqual(4.5);
        }
        expect(contrast(tokens["control-line"], surface)).toBeGreaterThanOrEqual(3);
      }
      expect(contrast(tokens["on-accent"], tokens.accent)).toBeGreaterThanOrEqual(4.5);
      for (const [ink, surface] of [[tokens.negative, tokens["negative-soft"]], [tokens.positive, tokens["positive-soft"]], [tokens.amber, tokens["amber-pale"]]]) {
        expect(contrast(ink!, surface!)).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});
