import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import VirtualList from "./VirtualList";

interface Props<T> {
  items: T[];
  renderItem: (item: T, index: number) => ReactNode;
  minColumnWidth?: number;
  rowHeight?: number;
  gap?: number;
  className?: string;
  ariaLabel?: string;
}

/** Row indexes are cheap; only visible rows and their cards become DOM nodes.
 * Nested lists explicitly distinguish virtual rows from the instances in each row.
 */
export default function VirtualGrid<T>({
  items,
  renderItem,
  minColumnWidth = 230,
  rowHeight = 240,
  gap = 16,
  className = "",
  ariaLabel = "网格",
}: Props<T>) {
  const ref = useRef<HTMLDivElement>(null);
  const [columns, setColumns] = useState(1);

  useLayoutEffect(() => {
    const container = ref.current!;
    const measure = () => {
      const width =
        container.firstElementChild?.clientWidth ?? container.clientWidth;
      const count = Math.max(
        1,
        Math.floor((width + gap) / (minColumnWidth + gap)),
      );
      setColumns((current) => (current === count ? current : count));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    return () => observer.disconnect();
  }, [minColumnWidth, gap]);

  const rows = useMemo(
    () =>
      Array.from({ length: Math.ceil(items.length / columns) }, (_, index) => ({
        id: `row-${index}`,
        start: index * columns,
      })),
    [items.length, columns],
  );

  return (
    <div
      ref={ref}
      className={`virtual-grid ${className}`}
      style={{ minWidth: 0 }}
    >
      <VirtualList
        key={columns}
        items={rows}
        rowHeight={rowHeight}
        ariaLabel={`${ariaLabel}，共 ${items.length} 个，按行浏览`}
        renderItem={(row, rowIndex) => (
          <div
            role="list"
            aria-label={`第 ${rowIndex + 1} 行`}
            style={{
              display: "grid",
              gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
              gap,
              height: rowHeight - gap,
            }}
          >
            {items.slice(row.start, row.start + columns).map((item, offset) => (
              <div
                key={(item as { id?: string }).id ?? row.start + offset}
                role="listitem"
                aria-label={`第 ${row.start + offset + 1} 个`}
                style={{ minWidth: 0, height: "100%" }}
              >
                {renderItem(item, row.start + offset)}
              </div>
            ))}
          </div>
        )}
      />
    </div>
  );
}
