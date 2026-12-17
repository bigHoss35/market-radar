import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";

if ("scrollRestoration" in window.history) {
  window.history.scrollRestoration = "manual";
}

const root = document.getElementById("root");

if (!root) {
  throw new Error("Market Radar could not find its application root.");
}

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>
);
