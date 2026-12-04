import { motionAllowed } from "./popupMotion";

const targetSelector = [
  "button",
  "summary",
  "a[href]",
  "select",
  "input:is([type=checkbox],[type=radio],[type=button],[type=submit],[type=reset])",
  "[role=button]",
  "[role=tab]",
  "[role=switch]",
  "[role=option]",
  "[data-control-press]",
].join(",");
const blocked = ":disabled,[aria-disabled=true],[inert]";
const minimumPaint = 74;

function controlFrom(node: EventTarget | null): HTMLElement | null {
  if (!(node instanceof Element)) return null;
  const control =
    node.closest(targetSelector) ?? node.closest("label")?.control;
  return control instanceof HTMLElement &&
    control.matches(targetSelector) &&
    !control.closest(blocked)
    ? control
    : null;
}

type Press = {
  control: HTMLElement;
  pointer?: number;
  key?: string;
  began: number;
  release?: number;
};

/** Visual-only input feedback. No event is cancelled or replayed, and the
 * visual press can outlast a quick click without deferring its action. */
export function installControlPress() {
  let active: Press | undefined;

  function clear() {
    if (!active) return;
    window.clearTimeout(active.release);
    active.control.removeAttribute("data-control-down");
    active = undefined;
  }

  function start(
    control: HTMLElement,
    input: { pointer?: number; key?: string },
  ) {
    if (active?.control !== control) clear();
    else if (active) window.clearTimeout(active.release);
    active = { control, ...input, began: performance.now() };
    control.setAttribute("data-control-down", "");
  }

  function release() {
    if (!active) return;
    const remaining = minimumPaint - (performance.now() - active.began);
    if (remaining <= 0 || !motionAllowed()) clear();
    else if (!active.release)
      active.release = window.setTimeout(clear, remaining);
  }

  document.addEventListener(
    "pointerdown",
    (e) => {
      if (e.button !== 0 || !e.isPrimary) return;
      const control = controlFrom(e.target);
      if (control) start(control, { pointer: e.pointerId });
      else clear();
    },
    true,
  );
  document.addEventListener(
    "pointerup",
    (e) => {
      if (active?.pointer === e.pointerId) release();
    },
    true,
  );
  document.addEventListener(
    "pointercancel",
    (e) => {
      if (active?.pointer === e.pointerId) clear();
    },
    true,
  );
  document.addEventListener("dragstart", clear, true);
  document.addEventListener(
    "keydown",
    (e) => {
      if (e.repeat || e.isComposing || e.altKey || e.ctrlKey || e.metaKey)
        return;
      if (e.key !== " " && e.key !== "Enter") return;
      const control = controlFrom(e.target);
      if (
        !control ||
        (e.key === " " && control.matches("a[href]")) ||
        (e.key === "Enter" &&
          control.matches("input:is([type=checkbox],[type=radio])"))
      )
        return;
      start(control, { key: e.key });
    },
    true,
  );
  document.addEventListener(
    "keyup",
    (e) => {
      if (active?.key === e.key) release();
    },
    true,
  );
  document.addEventListener(
    "focusout",
    (e) => {
      if (active?.key && active.control === e.target) release();
    },
    true,
  );
  // Keyboard and accessibility activation can dispatch click without down/up.
  document.addEventListener(
    "click",
    (e) => {
      if (!e.isTrusted || e.detail !== 0) return;
      const control = controlFrom(e.target);
      if (!control || active?.control === control) return;
      start(control, {});
      release();
    },
    true,
  );
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) clear();
  });
  window.addEventListener("blur", clear);
}
