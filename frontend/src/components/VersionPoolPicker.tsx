import { useId, useRef, useState } from "react";
import { Box, Check, ChevronDown, Folder } from "lucide-react";
import Reveal from "./Reveal";

type Pool = {
  id: string;
  name: string;
  root?: string;
  versions: readonly unknown[];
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
  const [hovered, setHovered] = useState(false);
  const [pinned, setPinned] = useState(false);
  const open = hovered || pinned;
  const Icon = current.root ? Folder : Box;

  function close() {
    setHovered(false);
    setPinned(false);
  }

  return (
    <div
      className="version-pool-picker"
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") setHovered(true);
      }}
      onPointerLeave={() => setHovered(false)}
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
        title={current.root}
        onClick={() => {
          if (open) close();
          else setPinned(true);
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
                <span className="version-pool-count">
                  {pool.versions.length}
                </span>
                {selected ? <Check size={16} aria-hidden="true" /> : <span />}
              </button>
            );
          })}
        </div>
      </Reveal>
    </div>
  );
}
