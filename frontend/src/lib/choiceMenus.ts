import { positionChoice } from "./popupMotion";

const eligible = "select:not([multiple]):is(:not([size]),[size='1'])";

function trigger(target: EventTarget | null) {
  return target instanceof HTMLSelectElement &&
    target.matches(eligible) &&
    !target.matches(":disabled")
    ? target
    : null;
}

/**
 * Keep each actual select as the focusable control and owner of its form value.
 * One delegated, themed list per document replaces only the platform popup.
 * Works for React and for console code that populates selects imperatively.
 */
export function installChoiceMenus() {
  const panel = document.createElement("div");
  panel.id = "launcher-choice-list";
  panel.className = "choice-menu";
  panel.role = "listbox";
  const topLayer = typeof panel.showPopover === "function";
  if (topLayer) panel.popover = "manual";
  else panel.hidden = true;

  let select: HTMLSelectElement | null = null;
  let entries: { option: HTMLOptionElement; row: HTMLElement }[] = [];
  let active = -1;
  let search = "";
  let typedAt = 0;
  const observer = new MutationObserver(() => {
    if (!select?.isConnected || select.matches(":disabled")) close();
    else render();
  });

  function setActive(index: number, scroll = true) {
    const target = entries[index];
    if (!select || !target || target.option.matches(":disabled")) return;
    entries[active]?.row.removeAttribute("data-active");
    active = index;
    target.row.dataset.active = "";
    select.setAttribute("aria-activedescendant", target.row.id);
    if (scroll) {
      if (target.row.offsetTop < panel.scrollTop)
        panel.scrollTop = target.row.offsetTop;
      else if (
        target.row.offsetTop + target.row.offsetHeight >
        panel.scrollTop + panel.clientHeight
      )
        panel.scrollTop =
          target.row.offsetTop + target.row.offsetHeight - panel.clientHeight;
    }
  }

  function render() {
    if (!select) return;
    const selected = select.selectedOptions[0];
    panel.replaceChildren();
    entries = [];
    active = -1;
    select.removeAttribute("aria-activedescendant");
    const groupFor = new Map<HTMLOptGroupElement, HTMLElement>();
    for (const option of select.options) {
      const group = option.parentElement;
      if (option.hidden || group?.hidden) continue;
      const row = document.createElement("div");
      row.className = "choice-option";
      row.role = "option";
      row.id = panel.id + "-" + entries.length;
      row.dataset.index = String(entries.length);
      row.textContent = option.label;
      row.setAttribute("aria-selected", String(option === selected));
      if (option.matches(":disabled"))
        row.setAttribute("aria-disabled", "true");
      entries.push({ option, row });
      if (group instanceof HTMLOptGroupElement) {
        let holder = groupFor.get(group);
        if (!holder) {
          holder = document.createElement("div");
          holder.role = "group";
          holder.setAttribute("aria-label", group.label);
          const heading = document.createElement("div");
          heading.className = "choice-group-label";
          heading.textContent = group.label;
          heading.setAttribute("aria-hidden", "true");
          holder.append(heading);
          panel.append(holder);
          groupFor.set(group, holder);
        }
        holder.append(row);
      } else panel.append(row);
    }
    const selectedIndex = entries.findIndex(
      ({ option }) => option === selected && !option.matches(":disabled"),
    );
    setActive(
      selectedIndex >= 0
        ? selectedIndex
        : entries.findIndex(({ option }) => !option.matches(":disabled")),
    );
  }

  function close() {
    if (!select) return;
    observer.disconnect();
    select.setAttribute("aria-expanded", "false");
    select.removeAttribute("aria-activedescendant");
    select.removeAttribute("aria-controls");
    select = null;
    panel.setAttribute("aria-hidden", "true");
    panel.removeAttribute("aria-label");
    if (topLayer && panel.matches(":popover-open")) panel.hidePopover();
    if (!topLayer) panel.hidden = true;
  }

  function open(next: HTMLSelectElement) {
    close();
    select = next;
    search = "";
    typedAt = 0;
    // Keep the list inside the active dialog's accessible subtree if there is one.
    const parent = next.closest("dialog, [popover]") ?? document.body;
    if (panel.parentElement !== parent) parent.append(panel);
    if (!positionChoice(panel, next, 156)) {
      close();
      return;
    }
    next.focus({ preventScroll: true });
    const label =
      next.getAttribute("aria-label") ??
      Array.from(next.labels ?? [])
        .map((label) =>
          Array.from(label.childNodes)
            .filter((node) => node !== next)
            .map((node) => node.textContent)
            .join("")
            .trim(),
        )
        .filter(Boolean)
        .join(" ");
    panel.setAttribute("aria-label", label || "可选项");
    next.setAttribute("aria-expanded", "true");
    next.setAttribute("aria-controls", panel.id);
    panel.removeAttribute("aria-hidden");
    panel.hidden = false;
    if (topLayer) panel.showPopover();
    panel.scrollTop = 0;
    render();
    observer.observe(next, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["disabled", "label", "hidden", "selected", "value"],
    });
  }

  function choose(index: number) {
    const entry = entries[index];
    const owner = select;
    if (
      !owner ||
      !entry ||
      entry.option.closest("select") !== owner ||
      owner.matches(":disabled") ||
      entry.option.matches(":disabled")
    )
      return;
    const changed = owner.selectedIndex !== entry.option.index;
    close();
    if (!changed) return;
    owner.selectedIndex = entry.option.index;
    owner.dispatchEvent(new Event("input", { bubbles: true }));
    owner.dispatchEvent(new Event("change", { bubbles: true }));
  }

  document.addEventListener(
    "pointerdown",
    (e) => {
      if (select && !panel.contains(e.target as Node) && e.target !== select)
        close();
      if (e.button === 0 && trigger(e.target)) e.preventDefault();
    },
    true,
  );
  // Some mouse implementations synthesize an independent mousedown.
  document.addEventListener(
    "mousedown",
    (e) => {
      if (
        e.button === 0 &&
        (trigger(e.target) || panel.contains(e.target as Node))
      )
        e.preventDefault();
    },
    true,
  );
  document.addEventListener(
    "click",
    (e) => {
      const target = trigger(e.target);
      if (!target) return;
      e.preventDefault();
      if (select === target) close();
      else open(target);
    },
    true,
  );
  panel.addEventListener("pointerover", (e) => {
    const row = (e.target as HTMLElement).closest<HTMLElement>(
      ".choice-option",
    );
    if (row) setActive(Number(row.dataset.index), false);
  });
  panel.addEventListener("click", (e) => {
    const row = (e.target as HTMLElement).closest<HTMLElement>(
      ".choice-option",
    );
    if (row) choose(Number(row.dataset.index));
  });
  document.addEventListener("focusin", (e) => {
    if (select && e.target !== select) close();
  });
  document.addEventListener("change", (e) => {
    if (select && e.target === select) render();
  });
  document.addEventListener(
    "keydown",
    (e) => {
      const target = trigger(e.target);
      if (!target || e.isComposing) return;
      const directional = ["ArrowUp", "ArrowDown", "Home", "End"].includes(
        e.key,
      );
      const printable =
        e.key.length === 1 &&
        e.key !== " " &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.metaKey;
      if (!select) {
        if (
          e.key !== "Enter" &&
          e.key !== " " &&
          !directional &&
          !printable &&
          e.key !== "F4"
        )
          return;
        e.preventDefault();
        open(target);
        if (!printable) return;
      }
      if (select !== target) return;
      if (e.key === "Tab") {
        close();
        return;
      }
      if (
        e.key === "Escape" ||
        e.key === "F4" ||
        (e.altKey && e.key === "ArrowUp")
      ) {
        e.preventDefault();
        e.stopPropagation();
        close();
        return;
      }
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        e.stopPropagation();
        choose(active);
        return;
      }
      if (directional || printable) {
        e.preventDefault();
        if (directional) {
          const step = e.key === "ArrowUp" || e.key === "End" ? -1 : 1;
          let index =
            e.key === "Home"
              ? 0
              : e.key === "End"
                ? entries.length - 1
                : active + step;
          while (entries[index]?.option.matches(":disabled")) index += step;
          setActive(index);
        } else {
          const now = performance.now();
          search = (now - typedAt > 550 ? "" : search) + e.key.toLowerCase();
          typedAt = now;
          const index = entries.findIndex(
            ({ option }) =>
              !option.matches(":disabled") &&
              option.label.toLowerCase().startsWith(search),
          );
          if (index >= 0) setActive(index);
        }
      }
    },
    true,
  );

  function follow(event: Event) {
    if (event.target instanceof Node && panel.contains(event.target)) return;
    if (select && !positionChoice(panel, select, 156)) close();
  }
  window.addEventListener("scroll", follow, true);
  window.addEventListener("resize", follow);
  window.addEventListener("blur", close);
  window.addEventListener("hashchange", close);
  document.addEventListener(
    "close",
    (e) => {
      if (select && (e.target as HTMLElement).contains(select)) close();
    },
    true,
  );
}
