import { useId, useRef, useState } from "react";
import { Check, ChevronDown, Search, X } from "lucide-react";

type Option = { value: string; label: string };
type Props = {
  label: string;
  value: string;
  versions: string[];
  otherVersions?: string[];
  first?: Option;
  last?: Option;
  disabled?: boolean;
  onChange(value: string): void;
};

/** Short menus stay native. Long release histories get a searchable, modal picker
 * shared by the player and the sandboxed operator UI (no portal or IPC needed). */
export default function VersionChoice({
  label,
  value,
  versions,
  otherVersions = [],
  first,
  last,
  disabled,
  onChange,
}: Props) {
  const title = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const modal = useRef<HTMLDialogElement>(null);
  const [opened, setOpened] = useState(false);
  const [query, setQuery] = useState("");
  const groups = [versions, otherVersions];
  const display =
    [first, last].find((item) => item?.value === value)?.label ||
    value ||
    "选择版本";
  if (versions.length + otherVersions.length <= 14) {
    return (
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      >
        {first && <option value={first.value}>{first.label}</option>}
        {versions.map((v) => (
          <option key={v}>{v}</option>
        ))}
        {otherVersions.length > 0 && (
          <optgroup label="按其他游戏版本查询">
            {otherVersions.map((v) => (
              <option key={v}>{v}</option>
            ))}
          </optgroup>
        )}
        {last && <option value={last.value}>{last.label}</option>}
      </select>
    );
  }
  const needle = query.trim().toLowerCase();
  const visible = opened
    ? groups.map((group) =>
        group.filter((v) => v.toLowerCase().includes(needle)),
      )
    : [];
  const choose = (v: string) => {
    modal.current?.close();
    onChange(v);
  };
  const option = (v: string, text: string) => (
    <button
      type="button"
      key={v}
      aria-pressed={v === value}
      onClick={() => choose(v)}
    >
      {text}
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
        onClick={() => {
          setQuery("");
          setOpened(true);
          modal.current?.showModal();
          modal.current?.querySelector("input")?.focus();
        }}
      >
        {display}
        <ChevronDown size={15} />
      </button>
      <dialog
        ref={modal}
        className="version-picker"
        aria-labelledby={title}
        onClose={() => {
          if (!modal.current?.open) {
            setOpened(false);
            trigger.current?.focus({ preventScroll: true });
          }
        }}
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          if (
            e.target === e.currentTarget &&
            (e.clientX < box.left ||
              e.clientX > box.right ||
              e.clientY < box.top ||
              e.clientY > box.bottom)
          )
            e.currentTarget.close();
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "Escape") {
            e.preventDefault();
            e.currentTarget.close();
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
            if (e.target instanceof HTMLInputElement && rows.length) {
              e.preventDefault();
              rows[0].click();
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
        <header>
          <h2 id={title}>{label}</h2>
          <button
            type="button"
            aria-label="关闭版本选择"
            onClick={() => modal.current?.close()}
          >
            <X size={18} />
          </button>
        </header>
        <div className="version-query">
          <Search size={17} />
          <input
            type="search"
            aria-label="查找版本号"
            placeholder="查找版本号，如 1.20.1"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              const list = modal.current?.querySelector(".version-options");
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
      </dialog>
    </>
  );
}
