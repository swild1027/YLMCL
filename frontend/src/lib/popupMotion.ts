/** Geometry shared by short choices and searchable version history. */
export function positionChoice(
  panel: HTMLElement,
  anchor: HTMLElement,
  minWidth: number,
) {
  const rect = anchor.getBoundingClientRect();
  const viewport = document.documentElement;
  if (
    !anchor.getClientRects().length ||
    rect.bottom <= 0 ||
    rect.top >= viewport.clientHeight
  )
    return false;
  const width = Math.min(
    viewport.clientWidth - 16,
    Math.max(minWidth, rect.width),
  );
  const below = viewport.clientHeight - rect.bottom - 12;
  const above = rect.top - 12;
  const down = below >= 230 || below >= above;
  panel.dataset.side = down ? "below" : "above";
  panel.style.inlineSize = width + "px";
  panel.style.left =
    Math.max(
      8,
      Math.min(rect.right - width, viewport.clientWidth - width - 8),
    ) + "px";
  panel.style.top = down ? rect.bottom + 6 + "px" : "auto";
  panel.style.bottom = down
    ? "auto"
    : viewport.clientHeight - rect.top + 6 + "px";
  panel.style.maxBlockSize = Math.min(320, down ? below : above) + "px";
  return true;
}
let reducedMotion: MediaQueryList | undefined;
export function motionAllowed() {
  return (
    document.documentElement.dataset.reduceMotion !== "true" &&
    !(reducedMotion ??= matchMedia("(prefers-reduced-motion: reduce)")).matches
  );
}
