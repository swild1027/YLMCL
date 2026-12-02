import { createRoot } from "react-dom/client";
import { Startup } from "./Startup";
import { WorldPoints } from "./WorldPoints";
import type { PageContext } from "./contract";
export { backupSize } from "./pointPresentation";

export function mount(
  where: HTMLElement,
  page: "startup" | "points",
  ctx: PageContext,
) {
  const root = createRoot(where);
  root.render(
    page === "startup" ? <Startup ctx={ctx} /> : <WorldPoints ctx={ctx} />,
  );
  return () => root.unmount();
}

export { actionHint, installActionHints } from "../lib/actionHints";
export {
  Virtualizer,
  observeElementRect,
  observeElementOffset,
  elementScroll,
} from "@tanstack/virtual-core";
export { parseDocument, isMap, isSeq, isScalar } from "yaml";
