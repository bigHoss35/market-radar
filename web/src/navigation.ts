import { useEffect, useState } from "react";
import exploration from "./config/exploration.json";

export function isWorkspacePath(path: string): boolean {
  if (path === "" || path === "stocks" || /^stocks\/[A-Z0-9.-]{1,12}(?:\/(?:replay|evidence|simulation))?$/.test(path)) return true;
  return exploration.layers.some(({ id }) => path === `explore/${id}` || path === `explore/${id}/open`)
    || ["explore/collection/connection", "explore/companies/map", "explore/saved/trace", "explore/saved/intake"].includes(path);
}

function locationPath(): string {
  const path = window.location.hash.slice(1);
  return isWorkspacePath(path) ? path : "";
}

/** Only allowlisted UI destinations; browser Back/Forward retraces exploration. */
export function useWorkspaceNavigation() {
  const [path, setPath] = useState(locationPath);
  useEffect(() => {
    const sync = () => setPath(locationPath());
    window.addEventListener("popstate", sync);
    window.addEventListener("hashchange", sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("hashchange", sync);
    };
  }, []);

  function go(next: string) {
    if (!isWorkspacePath(next)) throw new Error("Unknown workspace destination");
    if (next === path) return;
    window.history.pushState(null, "", next ? `#${next}` : window.location.pathname);
    setPath(next);
  }
  return { path, go };
}
