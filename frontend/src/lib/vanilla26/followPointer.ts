import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "../../window";

type Point = { x: number; y: number };

export function followInventoryPointer(draw: (point: Point | null) => void) {
  const compact = matchMedia("(max-width:540px)");
  const native = isDesktop();
  const active = () =>
    !compact.matches && !document.hidden && document.hasFocus();
  let generation = 0;
  let timer: number | undefined;
  const stop = () => {
    ++generation;
    window.clearTimeout(timer);
  };
  const reset = () => {
    stop();
    draw(null);
  };
  const sampleOutside = () => {
    stop();
    if (!native || !active()) {
      draw(null);
      return;
    }
    const session = generation;
    async function sample() {
      if (session !== generation || !active()) return;
      const position = await invoke<[number, number] | null>(
        "foreground_cursor",
      ).catch(() => null);
      if (session !== generation || !active()) return;
      if (
        !position ||
        !Number.isFinite(position[0]) ||
        !Number.isFinite(position[1])
      ) {
        draw(null);
        return;
      }
      // Win32 client pixels share the WebView's origin, not its CSS scale.
      const x = position[0] / devicePixelRatio,
        y = position[1] / devicePixelRatio;
      draw({ x, y });
      if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight)
        timer = window.setTimeout(sample, 40);
    }
    void sample();
  };
  function local(e: PointerEvent) {
    if (e.pointerType !== "mouse" && e.pointerType !== "pen") return;
    stop();
    if (active()) draw({ x: e.clientX, y: e.clientY });
  }
  function leave(e: PointerEvent) {
    if (
      !e.relatedTarget &&
      (e.pointerType === "mouse" || e.pointerType === "pen")
    )
      sampleOutside();
  }
  window.addEventListener("pointermove", local, {
    passive: true,
    capture: true,
  });
  window.addEventListener("pointerout", leave);
  window.addEventListener("blur", reset);
  window.addEventListener("focus", sampleOutside);
  document.addEventListener("visibilitychange", sampleOutside);
  compact.addEventListener("change", sampleOutside);
  sampleOutside();
  return () => {
    window.removeEventListener("pointermove", local, true);
    window.removeEventListener("pointerout", leave);
    window.removeEventListener("blur", reset);
    window.removeEventListener("focus", sampleOutside);
    document.removeEventListener("visibilitychange", sampleOutside);
    compact.removeEventListener("change", sampleOutside);
    reset();
  };
}
