import { useLayoutEffect, useState } from "react";
import appearance from "./config/appearance.json";

const preferenceKey = "market-radar.appearance";

export function resolveAppearance(id: string | null) {
  return appearance.styles.find((style) => style.id === id)
    ?? appearance.styles.find((style) => style.id === appearance.default)!;
}

/** A local visual preference only. No credentials or market records are stored. */
export function useAppearance() {
  const [style, setStyle] = useState(() => {
    try { return resolveAppearance(window.localStorage.getItem(preferenceKey)); }
    catch { return resolveAppearance(appearance.default); }
  });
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
