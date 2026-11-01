// A diagnostic event, never a source of business state. Disabled in normal runs.
let reported = false;
export function scheduleStartupProbe(): () => void {
  if (!__YLMCL_NATIVE__ || !window.__YLMCL_STARTUP_PROBE__ || reported)
    return () => {};
  let frame = requestAnimationFrame(() => {
    frame = requestAnimationFrame(() => {
      reported = true;
      void import("@tauri-apps/api/event")
        .then(({ emit }) => emit("ylmcl://instance-view-ready"))
        .catch((error) => console.warn("Startup measurement failed", error));
    });
  });
  return () => cancelAnimationFrame(frame);
}
