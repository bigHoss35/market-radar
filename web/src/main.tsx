import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import brand from "./config/brand.json";
import "./styles.css";
import "./exploration.css";
import "./machinery.css";
import "./workspace-design.css";

if ("scrollRestoration" in window.history) {
  window.history.scrollRestoration = "manual";
}

document.title = brand.name;

// Keep the accessibility shortcut separate from hash-based workspace routing.
document.querySelector(".skip-link")?.addEventListener("click", (event) => {
  event.preventDefault();
  const main = document.getElementById("main-content");
  main?.setAttribute("tabindex", "-1");
  main?.focus();
});

const root = document.getElementById("root");

if (!root) {
  throw new Error(`${brand.name} could not find its application root.`);
}

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>
);
