import { createPreviewGateway } from "./gateway";
import { createNativeLauncherGateway } from "./tauriGateway";

export function selectGateway(mode: string) {
  if (mode === "preview") return createPreviewGateway();
  if (mode === "native") return createNativeLauncherGateway();
  throw new Error("未知 Gateway 模式：" + mode);
}
// Build-time choice; an IPC failure never selects preview.
export const gateway = selectGateway(
  typeof __YLMCL_NATIVE__ !== "undefined" && __YLMCL_NATIVE__
    ? "native"
    : "preview",
);
