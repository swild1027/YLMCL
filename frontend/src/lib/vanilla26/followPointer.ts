import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "../../window";

type Point = { x: number; y: number };
type Pixels = [number, number];

export function followInventoryPointer(draw: (point: Point | null) => void) {
  const compact = matchMedia("(max-width:540px)");
  const native = isDesktop();
  const active = () =>
    !compact.matches && !document.hidden && document.hasFocus();

  let mode: "probe" | "outside" | null = null;
  let generation = 0;
  let reading = false;
  let frame: number | undefined;
  let retry: number | undefined;
  let previous: Pixels | null = null;
  let retryDelay = 150;

  function release() {
    mode = null;
    ++generation;
    if (frame !== undefined) cancelAnimationFrame(frame);
    clearTimeout(retry);
    frame = retry = undefined;
    previous = null;
    retryDelay = 150;
  }
  function reset() {
    release();
    draw(null);
  }

  async function sample() {
    if (reading || !mode || !active()) return;
    const turn = generation;
    reading = true;
    try {
      // An unchanged position holds this single native request briefly instead of
      // sending one identical WebView message per frame while the mouse is still.
      const point = await invoke<Pixels | null>("foreground_cursor", {
        previous,
      });
      if (turn !== generation || !active()) return;
      // Null means the native foreground/visibility gate is closed. Wait for
      // focus or visibility to return, even if the WebView missed its blur.
      if (point === null) {
        reset();
        return;
      }
      if (!point || !Number.isFinite(point[0]) || !Number.isFinite(point[1])) {
        recover();
        return;
      }
      previous = point;
      retryDelay = 150;
      const x = point[0] / devicePixelRatio;
      const y = point[1] / devicePixelRatio;
      draw({ x, y });
      // Only a startup/focus probe uses coordinates to decide ownership. After
      // pointerout even a last in-bounds pixel is not evidence of DOM re-entry.
      if (
        mode === "probe" &&
        x >= 0 &&
        y >= 0 &&
        x < innerWidth &&
        y < innerHeight
      ) {
        release();
      } else {
        mode = "outside";
        frame = requestAnimationFrame(() => {
          frame = undefined;
          void sample();
        });
      }
    } catch {
      if (turn === generation && active()) recover();
    } finally {
      reading = false;
      // Crossing in and out during a read invalidates its reply, not the new session.
      if (turn !== generation && mode && active()) void sample();
    }
  }

  function recover() {
    // A transient miss must not reset the pose or strand a foreground window.
    // Win32 checks foreground ownership before it reads any cursor position.
    retry = window.setTimeout(() => {
      retry = undefined;
      void sample();
    }, retryDelay);
    retryDelay = Math.min(retryDelay * 2, 1000);
  }
  function begin(next: "probe" | "outside") {
    if (!native || !active()) {
      reset();
      return;
    }
    if (next === "outside" && mode === next) return;
    release();
    mode = next;
    void sample();
  }
  function local(e: PointerEvent) {
    if (e.pointerType !== "mouse" && e.pointerType !== "pen") return;
    if (!active()) return;
    if (mode) release();
    draw({ x: e.clientX, y: e.clientY });
  }
  function enter(e: PointerEvent) {
    if (e.relatedTarget === null) local(e);
  }
  function leave(e: PointerEvent) {
    if (
      e.relatedTarget === null &&
      (e.pointerType === "mouse" || e.pointerType === "pen")
    )
      begin("outside");
  }
  const probe = () => begin("probe");
  window.addEventListener("pointermove", local, {
    passive: true,
    capture: true,
  });
  window.addEventListener("pointerover", enter, true);
  window.addEventListener("pointerout", leave, true);
  window.addEventListener("blur", reset);
  window.addEventListener("focus", probe);
  document.addEventListener("visibilitychange", probe);
  compact.addEventListener("change", probe);
  probe();
  return () => {
    window.removeEventListener("pointermove", local, true);
    window.removeEventListener("pointerover", enter, true);
    window.removeEventListener("pointerout", leave, true);
    window.removeEventListener("blur", reset);
    window.removeEventListener("focus", probe);
    document.removeEventListener("visibilitychange", probe);
    compact.removeEventListener("change", probe);
    reset();
  };
}
