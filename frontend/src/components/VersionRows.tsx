import {
  defaultRangeExtractor,
  measureElement,
  useVirtualizer,
} from "@tanstack/react-virtual";
import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

/** The page remains the only scroller; groups, filters and the toolbar keep their normal layout. */
export default function VersionRows<T>({
  items,
  itemKey,
  render,
}: {
  items: readonly T[];
  itemKey: (row: T) => string;
  render: (row: T) => ReactNode;
}) {
  return items.length > 80 ? (
    <WindowedRows items={items} itemKey={itemKey} render={render} />
  ) : (
    <>{items.map(render)}</>
  );
}

function WindowedRows<T>({
  items,
  itemKey,
  render,
}: {
  items: readonly T[];
  itemKey: (row: T) => string;
  render: (row: T) => ReactNode;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [offset, setOffset] = useState(0);
  const [focused, setFocused] = useState<string>();
  const focusIndex =
    focused === undefined
      ? -1
      : items.findIndex((row) => itemKey(row) === focused);
  const scrollElement = () =>
    host.current?.closest<HTMLElement>(".main-content") ?? null;
  useLayoutEffect(() => {
    const el = host.current;
    const pane = scrollElement();
    if (!el || !pane) return;
    const measure = () => {
      if (el.getClientRects().length)
        setOffset(
          el.getBoundingClientRect().top -
            pane.getBoundingClientRect().top +
            pane.scrollTop,
        );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane);
    const page = el.closest(".version-library");
    if (page) observer.observe(page);
    pane.addEventListener("toggle", measure, true);
    return () => {
      observer.disconnect();
      pane.removeEventListener("toggle", measure, true);
    };
  }, []);
  const list = useVirtualizer({
    count: items.length,
    getScrollElement: scrollElement,
    scrollMargin: offset,
    estimateSize: () => 58,
    measureElement(element, entry, instance) {
      const size = measureElement(element, entry, instance);
      if (size > 0) return size;
      // The library stays mounted behind the editor. A collapsed group or hidden
      // workspace reports zero; that is not a new row height.
      const index = instance.indexFromElement(element);
      return (
        instance.itemSizeCache.get(instance.options.getItemKey(index)) ??
        instance.options.estimateSize(index)
      );
    },
    overscan: 5,
    getItemKey: (i) => itemKey(items[i]),
    rangeExtractor(range) {
      const indexes = defaultRangeExtractor(range);
      if (focusIndex >= 0 && !indexes.includes(focusIndex))
        return [...indexes, focusIndex].sort((a, b) => a - b);
      return indexes;
    },
  });
  function crossWindow(event: KeyboardEvent<HTMLDivElement>, index: number) {
    if (event.key !== "Tab" || event.ctrlKey || event.metaKey || event.altKey)
      return;
    const buttons = [
      ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
        "button:not(:disabled)",
      ),
    ].filter((el) => el.getClientRects().length > 0);
    const next = index + (event.shiftKey ? -1 : 1);
    if (
      next < 0 ||
      next >= items.length ||
      event.target !== buttons[event.shiftKey ? 0 : buttons.length - 1]
    )
      return;
    if (host.current?.querySelector('[data-index="' + next + '"]')) return;
    event.preventDefault();
    list.scrollToIndex(next, { align: "auto" });
    const backwards = event.shiftKey;
    requestAnimationFrame(() => {
      const targets = host.current?.querySelectorAll<HTMLButtonElement>(
        '[data-index="' + next + '"] button:not(:disabled)',
      );
      targets?.[backwards ? targets.length - 1 : 0]?.focus({
        preventScroll: true,
      });
    });
  }
  return (
    <div
      ref={host}
      style={{ height: list.getTotalSize(), position: "relative" }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null))
          setFocused(undefined);
      }}
    >
      {list.getVirtualItems().map((row) => (
        <div
          key={row.key}
          ref={list.measureElement}
          data-index={row.index}
          onFocus={() => setFocused(itemKey(items[row.index]))}
          onKeyDown={(e) => crossWindow(e, row.index)}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            width: "100%",
            transform: `translateY(${row.start - offset}px)`,
          }}
        >
          {render(items[row.index])}
        </div>
      ))}
    </div>
  );
}
