// The signed suite uses the framework-independent engine underlying react-virtual.
// Small lists keep their native layout. Text selection temporarily pins all log rows.
let releaseList;
function viewportRows(
  viewport,
  container,
  rowHeight,
  makeRow,
  selectable = false,
) {
  let rows = [];
  let pinned = false;
  let mounted = new Map();
  const before = el("div"),
    after = el("div");
  before.setAttribute("aria-hidden", "true");
  after.setAttribute("aria-hidden", "true");
  const options = {
    count: 0,
    getScrollElement: () => viewport,
    estimateSize: () => rowHeight,
    overscan: 8,
    observeElementRect: SuiteVirtual.observeElementRect,
    observeElementOffset: SuiteVirtual.observeElementOffset,
    scrollToFn: SuiteVirtual.elementScroll,
    onChange: () => paint(),
  };
  const virtualizer = new SuiteVirtual.Virtualizer(options);
  function paint() {
    if (!container.isConnected) return;
    const virtual = rows.length > 100 && !pinned;
    const window = virtual ? virtualizer.getVirtualItems() : [];
    const start = window[0]?.index ?? 0;
    const end = virtual
      ? (window.at(-1)?.index ?? Math.min(24, rows.length - 1)) + 1
      : rows.length;
    const next = new Map();
    for (let index = start; index < end; ++index) {
      const data = rows[index];
      if (!data) continue;
      next.set(data, mounted.get(data) ?? makeRow(data));
    }
    for (const [data, node] of mounted) if (!next.has(data)) node.remove();
    if (virtual) {
      if (!before.parentNode) container.prepend(before);
      if (!after.parentNode) container.append(after);
      before.style.height = start * rowHeight + "px";
      after.style.height = (rows.length - end) * rowHeight + "px";
    } else {
      before.remove();
      after.remove();
    }
    let previous = virtual ? before : null;
    for (const node of next.values()) {
      const position = previous ? previous.nextSibling : container.firstChild;
      if (position !== node) container.insertBefore(node, position);
      previous = node;
    }
    mounted = next;
  }
  const detach = virtualizer._didMount();
  const pin = () => {
    if (rows.length > 100) {
      pinned = true;
      paint();
    }
  };
  const unpin = () => {
    if (!pinned) return;
    const selection = document.getSelection();
    if (!selection?.isCollapsed && container.contains(selection?.anchorNode))
      return;
    pinned = false;
    paint();
  };
  if (selectable) {
    viewport.addEventListener("pointerdown", pin);
    document.addEventListener("pointerup", unpin);
    document.addEventListener("selectionchange", unpin);
  }
  releaseList = () => {
    detach();
    viewport.removeEventListener("pointerdown", pin);
    document.removeEventListener("pointerup", unpin);
    document.removeEventListener("selectionchange", unpin);
  };
  return {
    update(items) {
      rows = items;
      virtualizer.setOptions({
        ...options,
        enabled: items.length > 100,
        count: items.length,
      });
      virtualizer._willUpdate();
      paint();
    },
    get pinned() {
      return pinned;
    },
  };
}
