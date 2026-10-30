export const isDesktop = () => "__TAURI_INTERNALS__" in window;
export async function interceptClose(
  behavior: "minimize" | "exit",
): Promise<() => void> {
  // Leave exit to the native default. onCloseRequested intercepts that default
  // and the SDK then calls destroy(), which requires a separate permission.
  if (!isDesktop() || behavior === "exit") return () => {};
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const native = getCurrentWindow();
  return native.onCloseRequested(async (event) => {
    event.preventDefault();
    await native.minimize();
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
