import { positionChoice } from "../lib/popupMotion";
import { useId, useRef, useState, useEffect } from "react";
import VersionFacts, { releaseType, publishedDate } from "./VersionFacts";
import { Check, ChevronDown, Search } from "lucide-react";

type Option = { value: string; label: string };
type Props = {
  label: string;
  value: string;
  versions: string[];
  facts?: ReadonlyMap<string, { channel?: string; published?: string }>;
  otherVersions?: string[];
  first?: Option;
  last?: Option;
  disabled?: boolean;
  onChange(value: string): void;
};

/** Short menus keep native form semantics and share the document choice panel. Long release histories get a searchable, anchored picker
 * shared by the player and the sandboxed operator UI (no portal or IPC needed). */
export default function VersionChoice({
  label,
  value,
  versions,
  facts,
  otherVersions = [],
  first,
  last,
  disabled,
  onChange,
}: Props) {
  const title = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [opened, setOpened] = useState(false);
  const [visited, setVisited] = useState(false);
  const [query, setQuery] = useState("");
  const groups = [versions, otherVersions];
  const display =
    [first, last].find((item) => item?.value === value)?.label ||
    value ||
    "选择版本";
  function close(restoreFocus: boolean) {
    if (menu.current?.matches(":popover-open")) menu.current.hidePopover();
    setOpened(false);
    if (restoreFocus) trigger.current?.focus({ preventScroll: true });
  }
  useEffect(() => {
    if (!opened) return;
    function follow(event: Event) {
      const panel = menu.current;
      const anchor = trigger.current;
      if (!panel?.matches(":popover-open") || !anchor) return;
      if (event.target instanceof Node && panel.contains(event.target)) return;
      if (!positionChoice(panel,anchor,270)) panel.hidePopover();
    }
    window.addEventListener("resize", follow);
    window.addEventListener("scroll", follow, true);
    return () => {
      window.removeEventListener("resize", follow);
      window.removeEventListener("scroll", follow, true);
    };
  }, [opened]);
  function describe(version: string) {
    const info = facts?.get(version);
    return releaseType(info?.channel) + " · " + publishedDate(info?.published);
  }
  function nativeOption(version: string) {
    return <option key={version} value={version}>{version}{facts && " · " + describe(version)}</option>;
  }
  if (
    versions.length + otherVersions.length <= 14 ||
    !("showPopover" in HTMLElement.prototype)
  ) {
    return (
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      >
        {first && <option value={first.value}>{first.label}</option>}
        {versions.map(nativeOption)}
        {otherVersions.length > 0 && (
          <optgroup label="按其他游戏版本查询">
            {otherVersions.map(nativeOption)}
          </optgroup>
        )}
        {last && <option value={last.value}>{last.label}</option>}
      </select>
    );
  }
  const needle = query.trim().toLowerCase();
  const visible = visited
    ? groups.map((group) => {
        const matches = group.filter(v => v.toLowerCase().includes(needle));
        if (!needle) return matches;
        // Keep exact versions first even when the displayed history is newest-first.
        return [...matches.filter(v => v.toLowerCase() === needle),
          ...matches.filter(v => v.toLowerCase() !== needle)];
      })
    : [];
  const choose = (v: string) => {
    close(true);
    onChange(v);
  };
  const option = (v: string, text: string) => (
    <button
      type="button"
      key={v}
      aria-pressed={v === value}
      aria-label={text}
      aria-description={facts && v !== first?.value && v !== last?.value ? describe(v) : undefined}
      onClick={() => choose(v)}
    >
      <span>{text}{facts && v !== first?.value && v !== last?.value && <VersionFacts channel={facts.get(v)?.channel} published={facts.get(v)?.published} />}</span>
      {value === v && <Check size={16} />}
    </button>
  );
  return (
    <>
      <button
        ref={trigger}
        className="version-trigger"
        type="button"
        disabled={disabled}
        aria-label={label + "：" + display}
        aria-haspopup="dialog"
        aria-expanded={opened}
        aria-controls={title}
        popoverTarget={title}
        onClick={(e) => {
          e.preventDefault();
          const panel = menu.current;
          if (!panel) return;
          if (panel.matches(":popover-open")) {
            close(true);
            return;
          }
          if (!positionChoice(panel, e.currentTarget,270)) return;
          setVisited(true);
          setQuery("");
          setOpened(true);
          panel.showPopover();
          panel.querySelector("input")?.focus({ preventScroll: true });
        }}
      >
        {display}
        <ChevronDown size={15} aria-hidden="true" />
      </button>
      <div
        ref={menu}
        id={title}
        popover="auto"
        role="dialog"
        aria-label={label}
        className="version-picker"
        onToggle={(e) => setOpened(e.currentTarget.matches(":popover-open"))}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            close(true);
            return;
          }
          if (!["ArrowDown", "ArrowUp", "Enter"].includes(e.key)) return;
          const rows = [
            ...e.currentTarget.querySelectorAll<HTMLButtonElement>(
              ".version-options button",
            ),
          ];
          const index = rows.indexOf(
            document.activeElement as HTMLButtonElement,
          );
          if (e.key === "Enter") {
            if (e.target instanceof HTMLInputElement) {
              e.preventDefault();
              (rows.find(row=>row.getAttribute("aria-label")?.toLowerCase() === needle) ?? rows[0])?.click();
            }
          } else if (rows.length) {
            e.preventDefault();
            rows[
              Math.max(
                0,
                Math.min(
                  rows.length - 1,
                  index + (e.key === "ArrowDown" ? 1 : -1),
                ),
              )
            ].focus();
          }
        }}
      >
        <div className="version-query">
          <Search size={17} />
          <input
            type="search"
            aria-label="查找版本号"
            placeholder="查找版本号，如 1.20.1"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              const list = menu.current?.querySelector(".version-options");
              if (list) list.scrollTop = 0;
            }}
          />
        </div>
        <div className="version-options">
          {!needle && first && option(first.value, first.label)}
          {visible.map(
            (group, i) =>
              group.length > 0 && (
                <div key={i}>
                  {i === 1 && <p>按其他游戏版本查询</p>}
                  {group.map((v) => option(v, v))}
                </div>
              ),
          )}
          {needle && !visible.some((v) => v.length) && (
            <p role="status">没有匹配的版本</p>
          )}
          {last && option(last.value, last.label)}
        </div>
      </div>
    </>
  );
}
