import { useLayoutEffect, useState } from "react";
import appearance from "./config/covers.json";

const preferenceKey = "market-radar.mood";

export function resolveAppearance(id: string | null) {
  return appearance.styles.find((style) => style.id === id)
    ?? appearance.styles.find((style) => style.id === appearance.default)!;
}

/** Keep the approved cover when migrating the former independent preferences. */
export function readAppearance() {
  try {
    const saved = window.localStorage.getItem(preferenceKey);
    if (saved !== null) return resolveAppearance(saved);
    const cover = window.localStorage.getItem("market-radar.cover");
    if (appearance.styles.some((style) => style.id === cover)) return resolveAppearance(cover);
    const legacy: Record<string, string> = { ember: "smoke", "sea-glass": "opal", plum: "ultraviolet" };
    return resolveAppearance(legacy[window.localStorage.getItem("market-radar.appearance") ?? ""] ?? null);
  } catch { return resolveAppearance(null); }
}

/** A local visual preference only. No credentials or market records are stored. */
export function useAppearance() {
  const [style, setStyle] = useState(readAppearance);
  useLayoutEffect(() => {
    for (const [token, value] of Object.entries(style.tokens)) {
      document.documentElement.style.setProperty(`--${token}`, value);
    }
    document.documentElement.dataset.appearance = style.id;
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", style.tokens.canvas);
    try { window.localStorage.setItem(preferenceKey, style.id); } catch { /* Preference is optional. */ }
  }, [style]);
  return { appearance: style, setAppearance: (id: string) => setStyle(resolveAppearance(id)) };
}
