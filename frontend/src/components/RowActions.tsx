import { useId, useRef, type ReactNode } from "react";
import { MoreHorizontal } from "lucide-react";
import "./row-actions.css";

export default function RowActions({
  name,
  children,
}: {
  name: string;
  children: ReactNode;
}) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={trigger}
        type="button"
        className="version-icon-button"
        popoverTarget={id}
        aria-label={`更多操作：${name}`}
        title="更多操作"
      >
        <MoreHorizontal size={18} />
      </button>
      <div
        id={id}
        popover="auto"
        className="row-actions-popup"
        onToggle={(event) => {
          if (event.newState !== "open" || !trigger.current) return;
          const panel = event.currentTarget;
          const rect = trigger.current.getBoundingClientRect();
          panel.style.left = Math.max(8, rect.right - panel.offsetWidth) + "px";
          panel.style.top =
            (rect.bottom + panel.offsetHeight + 8 <= innerHeight
              ? rect.bottom + 4
              : Math.max(8, rect.top - panel.offsetHeight - 4)) + "px";
        }}
        onClickCapture={(event) => {
          if (
            !(event.target instanceof Element) ||
            !event.target.closest("button")
          )
            return;
          event.currentTarget.hidePopover();
          trigger.current?.focus({ preventScroll: true });
        }}
      >
        {children}
      </div>
    </>
  );
}
