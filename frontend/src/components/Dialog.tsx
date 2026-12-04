import { motionAllowed } from "../lib/popupMotion";
import { useEffect, useId, useRef, type MouseEvent, type ReactNode } from "react";
import { X } from "lucide-react";

export default function Dialog({
  title,
  onClose,
  onDismiss,
  children,
  wide = false,
  initialFocus,
  drawer = false,
  busy = false,
  className = "",
}: {
  title: string;
  onClose: () => void;
  onDismiss?: () => void;
  children: ReactNode;
  wide?: boolean;
  initialFocus?: string;
  drawer?: boolean;
  busy?: boolean;
  className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const closing = useRef<Animation | null>(null);
  const backdropPressed = useRef(false);

  function dismiss() {
    if (busy || closing.current) return;
    onDismiss?.();
    const dialog = ref.current!;
    if (!motionAllowed() || getComputedStyle(dialog).animationName === "none") {
      onClose();
      return;
    }
    const current = getComputedStyle(dialog);
    dialog.dataset.closing = "true";
    const animation = dialog.animate(
      [
        { opacity: current.opacity, transform: current.transform },
        { opacity: 0, transform: drawer ? "translateX(18px)" : "translateY(4px) scale(0.995)" },
      ],
      { duration: drawer ? 145 : 110, easing: "cubic-bezier(.4,0,1,1)", fill: "forwards" },
    );
    closing.current = animation;
    void animation.finished.then(onClose, () => {});
  }
  useEffect(() => {
    const target = document.activeElement as HTMLElement;
    const dialog = ref.current!;
    dialog.showModal();
    if (initialFocus) dialog.querySelector<HTMLElement>(initialFocus)?.focus();
    return () => {
      closing.current?.cancel();
      dialog.close();
      if (target?.isConnected) target.focus({ preventScroll: true });
    };
  }, [initialFocus]);
  function isBackdrop(event: MouseEvent<HTMLDialogElement>) {
    if (event.target !== event.currentTarget) return false;
    const bounds = event.currentTarget.getBoundingClientRect();
    return (
      event.clientX < bounds.left ||
      event.clientX > bounds.right ||
      event.clientY < bounds.top ||
      event.clientY > bounds.bottom
    );
  }
  return (
    <dialog
      ref={ref}
      className={`dialog ${className} ${drawer ? "extension-drawer" : wide ? "dialog-wide" : ""}`}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
      onPointerDown={(event) => {
        backdropPressed.current = isBackdrop(event);
      }}
      onClick={(event) => {
        if (backdropPressed.current && isBackdrop(event)) dismiss();
        backdropPressed.current = false;
      }}
    >
      <header className="dialog-heading">
        <h2 id={titleId}>{title}</h2>
        <button
          className="icon-button"
          onClick={dismiss}
          aria-label="关闭对话框"
          disabled={busy}
        >
          <X size={18} />
        </button>
      </header>
      {children}
    </dialog>
  );
}
