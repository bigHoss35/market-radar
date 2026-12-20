import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import App from "./App";
import covers from "./config/covers.json";
import { resolveCover } from "./cover";

describe("independent splash composition", () => {
  it("offers three covers with no rejected tagline or replacement pitch", () => {
    render(<App />);
    expect(screen.getByRole("heading", { name: "Seeker", level: 1 })).toBeInTheDocument();
    expect(screen.queryByText(/Trading, with context|Watch stocks|I know data/i)).not.toBeInTheDocument();
    for (const cover of covers.styles) {
      fireEvent.click(screen.getByRole("button", { name: "Change the cover" }));
      expect(screen.getAllByRole("button", { pressed: true })).toHaveLength(1);
      fireEvent.click(screen.getByRole("button", { name: new RegExp(cover.label) }));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", cover.id);
      expect(window.localStorage.getItem("market-radar.cover")).toBe(cover.id);
      expect(window.location.hash).toBe("");
    }
  });

  it("preserves the selected mood while changing covers", () => {
    window.localStorage.setItem("market-radar.appearance", "plum");
    window.localStorage.setItem("market-radar.cover", "opal");
    render(<App />);
    expect(screen.getByRole("main")).toHaveAttribute("data-cover", "opal");
    fireEvent.click(screen.getByRole("button", { name: "Change the cover" }));
    fireEvent.click(screen.getByRole("button", { name: /Ultraviolet/ }));
    expect(document.documentElement.dataset.appearance).toBe("plum");
    expect(window.localStorage.getItem("market-radar.appearance")).toBe("plum");
  });

  it("falls back safely for unknown or inaccessible preferences", () => {
    expect(resolveCover("obsolete").id).toBe(covers.default);
    expect(resolveCover("specimen").id).toBe(covers.default);
    expect(resolveCover(null).id).toBe(covers.default);
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => { throw new Error("Storage disabled"); });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("Storage disabled"); });
    try {
      render(<App />);
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", covers.default);
      fireEvent.click(screen.getByRole("button", { name: "Change the cover" }));
      fireEvent.click(screen.getByRole("button", { name: /Opal/ }));
      expect(screen.getByRole("main")).toHaveAttribute("data-cover", "opal");
    } finally { get.mockRestore(); set.mockRestore(); }
  });
});
