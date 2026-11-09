import {
  createContext,
  useContext,
  useLayoutEffect,
  useEffect,
  useRef,
  type ReactNode,
} from "react";
import { Download } from "lucide-react";
import {
  installPhase,
  useNativeInstallActivity,
} from "../lib/nativeInstallActivity";
import {
  finishBoundPack,
  useNativeTransferActivity,
  useNativeTransfers,
} from "../lib/nativeTransferActivity";
import ErrorBoundary from "./ErrorBoundary";

const InstallContext = createContext<
  ReturnType<typeof useNativeInstallActivity>
>(null!);

export function NativeInstallProvider({
  jobId,
  children,
}: {
  jobId: string;
  children: ReactNode;
}) {
  const job = useNativeInstallActivity(jobId);
  useLayoutEffect(() => finishBoundPack(jobId), [jobId]);
  return (
    <InstallContext.Provider value={job}>
      <ErrorBoundary>{children}</ErrorBoundary>
    </InstallContext.Provider>
  );
}

export function useInstallJob() {
  return useContext(InstallContext);
}

export function NativeDownloadIndicator({
  busy,
  onOpen,
}: {
  busy: boolean;
  onOpen: () => void;
}) {
  const { jobId, snapshot, error } = useInstallJob();
  const transfer = useNativeTransferActivity();
  const transfers = useNativeTransfers();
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
  if (!transfers.length && !busy && !jobId) return null;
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
          {transfer?.state === "paused"
            ? "任务已暂停"
            : (transfer?.message ??
              (error
                ? "查看任务状态"
                : jobId
                  ? installPhase(snapshot)
                  : `${transfers.length} 个任务 · 查看结果`))}
        </small>
      </span>
    </button>
  );
}
