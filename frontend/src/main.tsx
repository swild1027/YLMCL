import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";
import "./components/action-hints.css";
import "./components/client-controls.css";
import { installActionHints } from "./lib/actionHints";

installActionHints();
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
