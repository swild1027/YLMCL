import { useMemo, useState } from "react";
import {
  ArrowDownToLine,
  Check,
  CircleAlert,
  Pause,
  Play,
  X,
} from "lucide-react";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import type { Task, TaskStatus } from "../lib/types";
import "./secondary.css";

const statusLabels: Record<TaskStatus, string> = {
  queued: "等待开始",
  downloading: "下载中",
  paused: "已暂停",
  completed: "已完成",
  cancelled: "已取消",
  failed: "下载失败",
};
type Filter = "all" | "active" | "completed";
const activeStatuses: TaskStatus[] = [
  "queued",
  "downloading",
  "paused",
  "failed",
];
const formatSize = (mb: number) =>
  mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : `${mb.toFixed(1)} MB`;

export default function Downloads({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const { tasks, pauseTask, resumeTask, cancelTask, mode } = useLauncher();
  const [filter, setFilter] = useState<Filter>("all");
  const [busy, setBusy] = useState<string[]>([]);
  const [error, setError] = useState("");
  const running = tasks.filter((task) => task.status === "downloading");
  const completed = tasks.filter((task) => task.status === "completed");
  const visibleTasks = useMemo(
    () =>
      tasks.filter(
        (task) =>
          filter === "all" ||
          (filter === "active"
            ? activeStatuses.includes(task.status)
            : task.status === "completed"),
      ),
    [tasks, filter],
  );

  async function act(task: Task, action: "pause" | "resume" | "cancel") {
    setBusy((ids) => [...ids, task.id]);
    setError("");
    try {
      await { pause: pauseTask, resume: resumeTask, cancel: cancelTask }[
        action
      ](task.id);
      notify(
        `${task.name} ${action === "pause" ? "已暂停" : action === "resume" ? "已恢复到队列" : "已取消"}`,
      );
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy((ids) => ids.filter((id) => id !== task.id));
    }
  }

  return (
    <section
      className="secondary-page downloads-page"
      aria-labelledby="downloads-title"
    >
      <header className="page-header secondary-header">
        <div>
          <p className="eyebrow">任务中心</p>
          <h1 id="downloads-title">下载管理</h1>
          <p className="secondary-intro">游戏、模组与资源，进度尽在掌握。</p>
        </div>
        <span className="secondary-counter">
          <ArrowDownToLine size={16} aria-hidden="true" />
          {tasks.length} 个任务
        </span>
      </header>

      {mode === "preview" && (
        <p className="preview-note">
          <span className="status-dot" />
          预览任务 · 可体验暂停与恢复。链接下载请在桌面应用中使用。
        </p>
      )}
      <div className="download-summary" aria-label="下载汇总">
        <div>
          <span>正在下载</span>
          <strong>
            {running.length}
            <small> 个</small>
          </strong>
        </div>
        <div>
          <span>当前速度{mode === "preview" ? "（示例）" : ""}</span>
          <strong>
            {running.reduce((sum, task) => sum + task.speedMbps, 0).toFixed(1)}
            <small> MB/s</small>
          </strong>
        </div>
        <div>
          <span>已完成</span>
          <strong>
            {completed.length}
            <small> 个</small>
          </strong>
        </div>
      </div>

      <div className="secondary-toolbar">
        <div className="line-tabs" aria-label="筛选下载任务">
          {(
            [
              ["all", "全部任务", tasks.length],
              [
                "active",
                "进行中",
                tasks.filter((task) => activeStatuses.includes(task.status))
                  .length,
              ],
              ["completed", "已完成", completed.length],
            ] as const
          ).map(([value, label, count]) => (
            <button
              key={value}
              className={filter === value ? "active" : ""}
              aria-pressed={filter === value}
              onClick={() => setFilter(value)}
            >
              {label}
              <span>{count}</span>
            </button>
          ))}
        </div>
      </div>

      {error && (
        <p role="alert" className="inline-error">
          <CircleAlert size={16} aria-hidden="true" />
          {error}
        </p>
      )}
      <div className="download-task-list">
        {visibleTasks.length === 0 ? (
          <div className="secondary-empty">
            <Check size={28} strokeWidth={1.4} aria-hidden="true" />
            <h2>
              {filter === "completed" ? "还没有完成的任务" : "这里暂时很安静"}
            </h2>
            <p>
              {filter === "completed"
                ? "下载完成后，任务会出现在这里。"
                : "添加游戏或资源后，可以在这里管理下载。"}
            </p>
          </div>
        ) : (
          visibleTasks.map((task) => {
            const canPause =
              task.status === "downloading" || task.status === "queued";
            const canResume =
              task.status === "paused" || task.status === "failed";
            const canCancel = activeStatuses.includes(task.status);
            return (
              <article
                className={`download-task status-${task.status}`}
                key={task.id}
              >
                <div className="task-symbol" aria-hidden="true">
                  {task.status === "completed" ? (
                    <Check size={22} />
                  ) : task.status === "failed" ? (
                    <CircleAlert size={22} />
                  ) : (
                    <ArrowDownToLine size={22} strokeWidth={1.5} />
                  )}
                </div>
                <div className="task-body">
                  <div className="task-heading">
                    <h2>{task.name}</h2>
                    <span className="task-version">{task.version}</span>
                    <span className="task-state">
                      {statusLabels[task.status]}
                    </span>
                  </div>
                  <div
                    className="task-progress"
                    role="progressbar"
                    aria-label={`${task.name}下载进度`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(task.progress)}
                  >
                    <span
                      style={{
                        transform: `scaleX(${Math.max(0, Math.min(100, task.progress)) / 100})`,
                      }}
                    />
                  </div>
                  <div className="task-detail">
                    <span>
                      {formatSize(task.downloadedMb)}
                      <span className="muted">
                        {" "}
                        / {formatSize(task.totalMb)}
                      </span>
                    </span>
                    <span>
                      {Math.round(task.progress)}%
                      {task.status === "downloading" && (
                        <span className="muted">
                          {" "}
                          · {task.speedMbps.toFixed(1)} MB/s
                        </span>
                      )}
                    </span>
                  </div>
                  {task.error && <p className="task-error">{task.error}</p>}
                </div>
                <div className="task-actions">
                  {canPause && (
                    <button
                      className="icon-button"
                      title={`暂停 ${task.name}`}
                      aria-label={`暂停 ${task.name}`}
                      disabled={busy.includes(task.id) || mode !== "preview"}
                      onClick={() => void act(task, "pause")}
                    >
                      <Pause size={17} aria-hidden="true" />
                    </button>
                  )}
                  {canResume && (
                    <button
                      className="icon-button"
                      title={`恢复 ${task.name}`}
                      aria-label={`恢复 ${task.name}`}
                      disabled={busy.includes(task.id) || mode !== "preview"}
                      onClick={() => void act(task, "resume")}
                    >
                      <Play size={17} aria-hidden="true" />
                    </button>
                  )}
                  {canCancel && (
                    <button
                      className="icon-button"
                      title={`取消 ${task.name}`}
                      aria-label={`取消 ${task.name}`}
                      disabled={busy.includes(task.id) || mode !== "preview"}
                      onClick={() => void act(task, "cancel")}
                    >
                      <X size={17} aria-hidden="true" />
                    </button>
                  )}
                </div>
              </article>
            );
          })
        )}
      </div>
      <p className="secondary-footnote">
        文件校验、断点续传与失败重试由下载内核处理。
      </p>
    </section>
  );
}
