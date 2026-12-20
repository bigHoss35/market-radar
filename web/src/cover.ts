import { useEffect, useState } from "react";
import covers from "./config/covers.json";

export function resolveCover(id: string | null) {
  return covers.styles.find((style) => style.id === id)
    ?? covers.styles.find((style) => style.id === covers.default)!;
}

/** Independent visual preference; selecting a cover cannot affect market data. */
export function useCover() {
  const [cover, setCover] = useState(() => {
    try { return resolveCover(window.localStorage.getItem("market-radar.cover")); }
    catch { return resolveCover(null); }
  });
  useEffect(() => {
    try { window.localStorage.setItem("market-radar.cover", cover.id); }
    catch { /* Private browsing or disabled storage does not block the UI. */ }
  }, [cover]);
  return { cover, setCover: (id: string) => setCover(resolveCover(id)) };
}
