import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import ErrorBoundary from "./components/ErrorBoundary";
import "./styles.css";
import "./components/action-hints.css";
import "./components/client-controls.css";
import "./design/reading.css";
import "./design/workbench-polish.css";
import "./design/control-feedback.css";
import "./design/control-press.css";
import "./design/disclosure.css";
import { installControlPress } from "./lib/controlPress";
import { installActionHints } from "./lib/actionHints";

import { installChoiceMenus } from "./lib/choiceMenus";

installActionHints();
installChoiceMenus();
installControlPress();
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary><App /></ErrorBoundary>
  </StrictMode>,
);
