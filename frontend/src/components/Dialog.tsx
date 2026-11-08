import { useEffect, useId, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

export default function Dialog({
  title,
  onClose,
  children,
  wide = false,
  dismissible = true,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
  dismissible?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const closing = useRef<Animation | null>(null);

  function dismiss() {
    if (!dismissible || closing.current) return;
    const dialog = ref.current!;
    if (getComputedStyle(dialog).animationName === "none") {
      onClose();
      return;
    }
    const current = getComputedStyle(dialog);
    dialog.dataset.closing = "true";
    const animation = dialog.animate(
      [
        { opacity: current.opacity, transform: current.transform },
        { opacity: 0, transform: "translateY(5px) scale(0.99)" },
      ],
      { duration: 120, easing: "ease-in", fill: "forwards" },
    );
    closing.current = animation;
    void animation.finished.then(onClose, () => {});
  }
  useEffect(() => {
    const target = document.activeElement as HTMLElement;
    const dialog = ref.current!;
    dialog.showModal();
    return () => {
      closing.current?.cancel();
      dialog.close();
      target?.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={`dialog ${wide ? "dialog-wide" : ""}`}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
      onClick={(e) => {
        if (dismissible && e.target === e.currentTarget) {
          const r = e.currentTarget.getBoundingClientRect();
          if (
            e.clientX < r.left ||
            e.clientX > r.right ||
            e.clientY < r.top ||
            e.clientY > r.bottom
          )
            dismiss();
        }
      }}
    >
      <header className="dialog-heading">
        <h2 id={titleId}>{title}</h2>
        <button
          className="icon-button"
          onClick={dismiss}
          disabled={!dismissible}
          aria-label="关闭对话框"
        >
          <X size={18} />
        </button>
      </header>
      {children}
    </dialog>
  );
}
