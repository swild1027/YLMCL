// Keep a short loading/empty panel from clamping its parent's scrollTop.
// Reserve only the old panel height still needed at this reading position.
export function reserveScrollRoom(panel: HTMLElement | null) {
  const pane = panel?.closest("main");
  if (!panel || !pane) return;
  const remaining = pane.scrollHeight - pane.clientHeight - pane.scrollTop;
  const needed =
    pane.scrollTop > 0
      ? Math.ceil(panel.getBoundingClientRect().height - remaining)
      : 0;
  panel.style.minHeight =
    needed > 0 ? `min(${needed}px, ${pane.clientHeight}px, 100dvh)` : "";
}
