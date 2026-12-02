// The React player shell and the independently packaged operator UI opt in per control.
export function actionHint(description: string) {
  return { "data-action-hint": "", "aria-description": description };
}

export function installActionHints() {
  const selector = "[data-action-hint][aria-description]";
  const tip = document.createElement("div");
  tip.className = "action-hint-popup";
  tip.popover = "manual";
  tip.setAttribute("role", "tooltip");
  // The control already carries the description, including before hover.
  tip.setAttribute("aria-hidden", "true");
  let owner: HTMLElement | null = null;
  let timer: number | undefined;
  let keyboard = true;
  const observer = new MutationObserver(() => {
    if (!owner?.getClientRects().length || !tip.isConnected) dismiss();
    else if (tip.textContent !== owner.ariaDescription) dismiss();
  });
  function dismiss() {
    clearTimeout(timer);
    observer.disconnect();
    owner = null;
    tip.remove();
  }
  function controlAt(target: EventTarget | null) {
    if (!(target instanceof Element)) return null;
    // A radio's caption is a larger and more natural hover target than its dot.
    const labelControl = target.closest("label")?.control;
    return target.closest<HTMLElement>(selector) ||
      (labelControl?.matches(selector) ? labelControl : null);
  }
  function reveal(control: HTMLElement) {
    if (!control.getClientRects().length || !control.ariaDescription) return dismiss();
    tip.textContent = control.ariaDescription;
    const dialog = control.closest("dialog[open]");
    (dialog || document.body).append(tip);
    tip.showPopover();
    const anchor = control.getBoundingClientRect();
    const box = tip.getBoundingClientRect();
    const inset = 8;
    const below = anchor.bottom + inset;
    const above = anchor.top - box.height - inset;
    // In a confirmation, keep the action row underneath the field reachable.
    const placeAbove = (dialog && above >= inset) || below + box.height > innerHeight - inset;
    const top = placeAbove ? above : below;
    tip.style.left = Math.max(inset, Math.min(anchor.left, innerWidth - box.width - inset)) + "px";
    tip.style.top = Math.max(inset, Math.min(top, innerHeight - box.height - inset)) + "px";
    observer.observe(document.body, { subtree: true, childList: true, attributes: true,
      attributeFilter: ["aria-description", "hidden", "open"] });
  }
  function enter(control: HTMLElement, delay: number) {
    clearTimeout(timer);
    if (control === owner && tip.isConnected) return;
    dismiss();
    owner = control;
    if (delay) timer = window.setTimeout(() => reveal(control), delay);
    else reveal(control);
  }
  document.addEventListener("pointerover", (e) => {
    if (e.pointerType === "touch") return;
    if (e.target === tip) return clearTimeout(timer);
    const control = controlAt(e.target);
    if (control && control !== controlAt(e.relatedTarget)) enter(control, 550);
  });
  document.addEventListener("pointerout", (e) => {
    if (!owner || e.pointerType === "touch") return;
    if (e.target !== tip && controlAt(e.target) !== owner) return;
    if (e.relatedTarget === tip || controlAt(e.relatedTarget) === owner) return;
    if (keyboard && owner.matches(":focus-visible") && e.relatedTarget) return;
    clearTimeout(timer);
    // Enough time to cross the small gap and read the popup under the pointer.
    if (tip.isConnected) timer = window.setTimeout(dismiss, 160);
    else dismiss();
  });
  document.addEventListener("focusin", (e) => {
    const control = controlAt(e.target);
    if (keyboard && control?.matches(":focus-visible")) enter(control, 0);
  });
  document.addEventListener("focusout", (e) => {
    if (owner && controlAt(e.target) === owner) dismiss();
  });
  document.addEventListener("keydown", (e) => {
    keyboard = true;
    if (e.key === "Escape" && tip.isConnected) {
      // First Escape dismisses help, not the confirmation dialog underneath.
      e.preventDefault();
      e.stopImmediatePropagation();
    }
    dismiss();
  }, true);
  document.addEventListener("pointerdown", () => {
    keyboard = false;
    dismiss();
  }, true);
  function reposition() {
    const control = owner;
    if (!control) return;
    const label = control.closest("label");
    const hovered = control.matches(":hover") || (label?.control === control && label.matches(":hover"));
    dismiss();
    // A final scroll event can follow pointerover. Restart the dwell if the
    // pointer really stayed on the same field; never leave a floating stale tip.
    if (keyboard && control.matches(":focus-visible")) enter(control, 0);
    else if (hovered) enter(control, 550);
  }
  document.addEventListener("scroll", reposition, true);
  window.addEventListener("resize", reposition);
  window.addEventListener("blur", dismiss);
  return dismiss;
}
