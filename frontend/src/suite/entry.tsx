import { CreationTasks } from "./CreationTasks";
import { InstalledExtensions } from "./InstalledExtensions";
import { DownloadCenter } from "./catalog/DownloadCenter";
import ErrorBoundary from "../components/ErrorBoundary";
import { createRoot } from "react-dom/client";
import { Startup } from "./Startup";
import { WorldPoints } from "./WorldPoints";
import type { PageContext } from "./contract";
export { backupSize } from "./pointPresentation";

export function mount(
  where: HTMLElement,
  page: "startup" | "points" | "downloads" | "plugins" | "creationTasks",
  ctx: PageContext,
) {
  const root = createRoot(where);
  root.render(
    <ErrorBoundary fallback={<p role="alert">这页未能显示；可以通过侧栏打开其他页面，再返回重试。</p>}>
      {page === "creationTasks" ? (
      <CreationTasks ctx={ctx} />
    ) : page === "plugins" ? (
      <InstalledExtensions ctx={ctx} />
    ) : page === "downloads" ? (
      <DownloadCenter ctx={ctx} />
    ) : page === "startup" ? (
      <Startup ctx={ctx} />
    ) : (
      <WorldPoints ctx={ctx} />
    )}
    </ErrorBoundary>,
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

export { mountPackProjects } from "./catalog/PackProjects";
export { reserveScrollRoom } from "./catalog/scrollRoom";

export { releaseType, publishedDate } from "../components/VersionFacts";

export { installChoiceMenus } from "../lib/choiceMenus";

export { installControlPress } from "../lib/controlPress";
