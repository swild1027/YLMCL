import { useEffect, type ReactNode } from "react";
import { ArrowDownToLine } from "lucide-react";
import {
  startTaskObservation,
  useDownloadTaskObservation,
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
  current,
  onOpen,
}: {
  busy: boolean;
  current: boolean;
  onOpen: () => void;
}) {
  const { tasks, latest_finished } = useDownloadTaskObservation();
  const attention =
    latest_finished?.state === "failed" ||
    latest_finished?.state === "requires_resume";
  const title = tasks.length
    ? `${tasks.length} 个进行中的下载任务 · ${taskPhase(tasks[0])}`
    : busy
      ? "正在提交整合包安装"
      : attention
        ? taskPhase(latest_finished)
        : "查看下载任务";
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
      {tasks.length > 0 ? (
        <span className="task-trigger-count" aria-hidden="true">{tasks.length}</span>
      ) : (busy || attention) && (
        <span className="task-trigger-dot" data-attention={attention} aria-hidden="true" />
      )}
    </button>
  );
}
