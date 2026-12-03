import { actionHint } from "../lib/actionHints";
import { useId, useRef, useState } from "react";
import { Box, Check, ChevronDown, Folder } from "lucide-react";
import Reveal from "./Reveal";

type Pool = {
  id: string;
  name: string;
  root?: string;
  count: number;
};

export default function VersionPoolPicker({
  pools,
  current,
  onSelect,
}: {
  pools: readonly Pool[];
  current: Pool;
  onSelect: (id: string) => void;
}) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const Icon = current.root ? Folder : Box;

  function close() {
    setOpen(false);
  }

  return (
    <div
      className="version-pool-picker"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) close();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open) {
          event.preventDefault();
          close();
          trigger.current?.focus();
        }
      }}
    >
      <button
        ref={trigger}
        type="button"
        className="version-pool-trigger"
        aria-expanded={open}
        aria-controls={id}
        aria-label={"版本池：" + current.name}
        {...actionHint("只查看某个游戏目录中的实例。切换范围不会移动游戏或存档。" + (current.root ? " 当前目录：" + current.root : ""))}
        onClick={() => {
          setOpen(!open);
        }}
      >
        <Icon size={20} aria-hidden="true" />
        <span className="version-pool-copy">
          <small>版本池</small>
          <strong>{current.name}</strong>
          {current.root && <small>{current.root}</small>}
        </span>
        <ChevronDown size={16} aria-hidden="true" />
      </button>
      <Reveal id={id} open={open} className="version-pool-menu">
        <div
          className="version-pool-options"
          role="group"
          aria-label="切换版本池"
        >
          {pools.map((pool) => {
            const selected = current.id === pool.id;
            const PoolIcon = pool.root ? Folder : Box;
            return (
              <button
                type="button"
                key={pool.id}
                className="version-pool-option"
                aria-pressed={selected}
                title={pool.root}
                onClick={() => {
                  onSelect(pool.id);
                  close();
                  trigger.current?.focus({ preventScroll: true });
                }}
              >
                <PoolIcon size={17} aria-hidden="true" />
                <span className="version-pool-copy">
                  <strong>{pool.name}</strong>
                  {pool.root && <small>{pool.root}</small>}
                </span>
                <span className="version-pool-count">{pool.count}</span>
                {selected ? <Check size={16} aria-hidden="true" /> : <span />}
              </button>
            );
          })}
        </div>
      </Reveal>
    </div>
  );
}
