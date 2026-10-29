export const isDesktop = () => "__TAURI_INTERNALS__" in window;
export async function interceptClose(
  behavior: "minimize" | "exit",
): Promise<() => void> {
  if (!isDesktop()) return () => {};
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const native = getCurrentWindow();
  return native.onCloseRequested(async (event) => {
    if (behavior === "minimize") {
      event.preventDefault();
      await native.minimize();
    }
  });
}
export async function windowAction(
  action: "minimize" | "maximize" | "close" | "drag",
  closeBehavior: "minimize" | "exit" = "exit",
) {
  if (!isDesktop()) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const native = getCurrentWindow();
  if (
    action === "minimize" ||
    (action === "close" && closeBehavior === "minimize")
  )
    await native.minimize();
  else if (action === "maximize") await native.toggleMaximize();
  else if (action === "close") await native.close();
  else await native.startDragging();
}
