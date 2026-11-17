import { useId, useRef, useState } from "react";
import { ArrowUpRight, Search, type LucideIcon } from "lucide-react";
import Dialog from "./Dialog";

export type LauncherCommand = {
  id: string;
  label: string;
  icon: LucideIcon;
  keywords?: string;
  shortcut?: string;
  run: () => void;
};

export default function QuickNavigate({
  commands,
  onClose,
}: {
  commands: LauncherCommand[];
  onClose: () => void;
}) {
  const listId = useId();
  const rows = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const words = query.trim().toLocaleLowerCase().split(/\s+/);
  const matches = commands.filter(({ id, label, keywords }) => {
    const searchText = `${label} ${id} ${keywords ?? ""}`.toLocaleLowerCase();
    return words.every((word) => searchText.includes(word));
  });
  const current = matches[index];
  const optionId = (id: string) => `${listId}-${id}`;

  function move(delta: number) {
    const next = (index + delta + matches.length) % matches.length;
    setIndex(next);
    rows.current?.children[next]?.scrollIntoView({ block: "nearest" });
  }

  return (
    <Dialog title="快速前往" onClose={onClose} initialFocus="input">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          current?.run();
        }}
      >
        <div className="command-search">
          <Search size={18} aria-hidden="true" />
          <input
            role="combobox"
            aria-controls={listId}
            aria-expanded="true"
            aria-activedescendant={current && optionId(current.id)}
            autoComplete="off"
            placeholder="搜索页面或操作…"
            aria-label="搜索页面或操作"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setIndex(0);
              rows.current?.scrollTo(0, 0);
            }}
            onKeyDown={(event) => {
              if (
                event.nativeEvent.isComposing ||
                !matches.length ||
                (event.key !== "ArrowDown" && event.key !== "ArrowUp")
              ) return;
              event.preventDefault();
              move(event.key === "ArrowDown" ? 1 : -1);
            }}
          />
        </div>
        <div
          id={listId}
          className="command-results"
          role="listbox"
          aria-label="可用页面和操作"
          ref={rows}
        >
          {matches.map(({ id, label, icon: Icon, shortcut, run }, position) => (
            <button
              type="button"
              key={id}
              id={optionId(id)}
              role="option"
              tabIndex={-1}
              aria-selected={position === index}
              onClick={run}
            >
              <Icon size={17} aria-hidden="true" />
              <span>{label}</span>
              {shortcut ? (
                <kbd>{shortcut}</kbd>
              ) : (
                <ArrowUpRight size={14} aria-hidden="true" />
              )}
            </button>
          ))}
        </div>
        {!matches.length && (
          <p className="command-empty" role="status">没有匹配的页面或操作。</p>
        )}
        <p className="command-footer">方向键选择 · Enter 打开 · Esc 关闭</p>
      </form>
    </Dialog>
  );
}
