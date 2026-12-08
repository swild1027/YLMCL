import { useEffect, type ReactNode } from "react";
import { useShallow } from "zustand/react/shallow";
import { ArrowDownToLine } from "lucide-react";
import {
  startTaskObservation,
  useDownloadTaskObservation,
} from "../lib/nativeTransferActivity";
import { taskPhase } from "../lib/downloadStages";
import type { DownloadTaskObservation } from "../lib/nativeDownloadTasks";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import ErrorBoundary from "./ErrorBoundary";

export function NativeInstallProvider({ children }: { children: ReactNode }) {
  const instanceRevision = useDownloadTaskObservation(state => state.instanceRevision);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    void nativeInstanceStore.refresh().catch(() => {});
  }, [instanceRevision]);
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    return startTaskObservation();
  }, []);
  return <ErrorBoundary>{children}</ErrorBoundary>;
}

function selectIndicator({ tasks, latest_finished }: DownloadTaskObservation) {
  const attention = latest_finished?.state === "failed" || latest_finished?.state === "requires_resume";
  return {
    count: tasks.length,
    phase: tasks.length ? taskPhase(tasks[0]) : "",
    attentionLabel: !tasks.length && attention ? taskPhase(latest_finished) : "",
  };
}

export function NativeDownloadIndicator({
  busy,
  current,
  onOpen,
}: {
  busy: boolean;
  current: boolean;
  onOpen: () => void;
}) {
  const { count, phase, attentionLabel } = useDownloadTaskObservation(useShallow(selectIndicator));
  const title = count
    ? `${count} 个进行中的下载任务 · ${phase}`
    : busy
      ? "正在提交整合包安装"
      : attentionLabel || "查看下载任务";
  return (
    <button
      type="button"
      className="command-trigger task-trigger"
      aria-label="查看下载任务"
      aria-description={title === "查看下载任务" ? undefined : title}
      aria-current={current ? "page" : undefined}
      title={title}
      onClick={onOpen}
    >
      <ArrowDownToLine size={17} aria-hidden="true" />
      <span className="task-trigger-label">下载任务</span>
      {count > 0 ? (
        <span className="task-trigger-count" aria-hidden="true">{count}</span>
      ) : (busy || attentionLabel) && (
        <span className="task-trigger-dot" data-attention={!!attentionLabel} aria-hidden="true" />
      )}
    </button>
  );
}
