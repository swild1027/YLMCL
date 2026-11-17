import { useEffect, useRef, type ReactNode } from "react";
import { Download } from "lucide-react";
import {
  startTaskObservation,
  useDownloadTaskObservation,
  useNativeTransferActivity,
} from "../lib/nativeTransferActivity";
import { taskPhase } from "../lib/downloadStages";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import ErrorBoundary from "./ErrorBoundary";

export function NativeInstallProvider({ children }: { children: ReactNode }) {
  const { tasks, latest_finished } = useDownloadTaskObservation();
  const targets = tasks
    .map(
      (task) =>
        `${task.task_id}:${task.execution_id}:${task.instance_id}:${task.state}`,
    )
    .sort()
    .join("|") + (latest_finished?.execution_id ?? "");
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    void nativeInstanceStore.refresh().catch(() => {});
  }, [targets]);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    return startTaskObservation();
  }, []);
  return <ErrorBoundary>{children}</ErrorBoundary>;
}

export function NativeDownloadIndicator({
  busy,
  onOpen,
}: {
  busy: boolean;
  onOpen: () => void;
}) {
  const transfer = useNativeTransferActivity();
  const { latest_finished } = useDownloadTaskObservation();
  const target = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const flights = new Set<HTMLElement>();
    const start = (event: Event) => {
      const origin = (event as CustomEvent<{ x: number; y: number }>).detail;
      requestAnimationFrame(() => {
        const button = target.current;
        if (!button) return;
        const reduce =
          matchMedia("(prefers-reduced-motion: reduce)").matches ||
          document.documentElement.dataset.reduceMotion === "true";
        if (reduce || !origin) {
          button.animate([{ opacity: 0.55 }, { opacity: 1 }], {
            duration: 180,
          });
          return;
        }
        const bounds = button.getBoundingClientRect();
        const flight = document.createElement("span");
        flight.className = "download-flight";
        flight.style.left = `${origin.x - 18}px`;
        flight.style.top = `${origin.y - 18}px`;
        const icon = button.querySelector("svg");
        if (icon) flight.append(icon.cloneNode(true));
        document.body.append(flight);
        flights.add(flight);
        const dx = bounds.x + 28 - origin.x;
        const dy = bounds.y + bounds.height / 2 - origin.y;
        const animation = flight.animate(
          [
            { transform: "translate(0, 0) scale(1)", opacity: 1 },
            {
              transform: `translate(${dx * 0.45}px, ${dy * 0.25 - 24}px) scale(.9)`,
              opacity: 1,
              offset: 0.45,
            },
            { transform: `translate(${dx}px, ${dy}px) scale(.35)`, opacity: 0 },
          ],
          { duration: 280, easing: "cubic-bezier(.22,.61,.36,1)" },
        );
        const cleanup = () => {
          flight.remove();
          flights.delete(flight);
        };
        animation.onfinish = cleanup;
        animation.oncancel = cleanup;
      });
    };
    window.addEventListener("native-download-start", start);
    return () => {
      window.removeEventListener("native-download-start", start);
      flights.forEach((flight) => flight.remove());
    };
  }, []);
  if (!transfer && !latest_finished && !busy) return null;
  return (
    <button
      type="button"
      ref={target}
      className="native-download-float page-enter"
      aria-label="查看下载任务"
      onClick={onOpen}
    >
      <Download size={19} aria-hidden="true" />
      <span>
        <strong>下载与安装</strong>
        <small>
          {transfer
            ? taskPhase(transfer)
            : latest_finished ? taskPhase(latest_finished) : "查看任务"}
        </small>
      </span>
    </button>
  );
}
