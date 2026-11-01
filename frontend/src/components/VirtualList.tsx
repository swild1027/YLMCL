import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

interface Props<T> {
  items: T[];
  rowHeight?: number;
  maxVisibleRows?: number;
  renderItem: (item: T, index: number) => ReactNode;
  className?: string;
  ariaLabel?: string;
}

/** Only visible rows plus a small overscan exist in the DOM. The viewport owns scrolling. */
export function VirtualList<T>({
  items,
  rowHeight = 96,
  maxVisibleRows,
  renderItem,
  className = "",
  ariaLabel = "列表",
}: Props<T>) {
  const ref = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState({ top: 0, height: 480 });
  useLayoutEffect(() => {
    const element = ref.current!;
    element.scrollTop = 0;
    const update = () =>
      setViewport({ top: element.scrollTop, height: element.clientHeight });
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [items.length, rowHeight]);
  const start = Math.max(0, Math.floor(viewport.top / rowHeight) - 3);
  const end = Math.min(
    items.length,
    Math.ceil((viewport.top + viewport.height) / rowHeight) + 3,
  );
  return (
    <div
      ref={ref}
      className={`virtual-list ${className}`}
      style={
        maxVisibleRows
          ? {
              height:
                Math.max(1, Math.min(items.length, maxVisibleRows)) * rowHeight,
              minHeight: 0,
            }
          : undefined
      }
      aria-label={ariaLabel}
      role="list"
      tabIndex={0}
      onScroll={(e) =>
        setViewport({
          top: e.currentTarget.scrollTop,
          height: e.currentTarget.clientHeight,
        })
      }
    >
      <div style={{ height: items.length * rowHeight, position: "relative" }}>
        {items.slice(start, end).map((item, offset) => (
          <div
            key={(item as { id?: string }).id ?? start + offset}
            role="listitem"
            aria-posinset={start + offset + 1}
            aria-setsize={items.length}
            style={{
              position: "absolute",
              top: (start + offset) * rowHeight,
              left: 0,
              right: 0,
              height: rowHeight,
            }}
          >
            {renderItem(item, start + offset)}
          </div>
        ))}
      </div>
    </div>
  );
}
export default VirtualList;
