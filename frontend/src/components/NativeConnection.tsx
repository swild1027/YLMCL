import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Ban,
  Check,
  Circle,
  Download,
  LoaderCircle,
  Minus,
  Pause,
  Play,
  X,
  RefreshCw,
} from "lucide-react";
import { nativeTransport, type JobStatusSnapshot } from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import { describeJobEvent } from "../lib/jobEventText";
import { EVENT_LIMIT } from "../lib/eventTail";
import {
  useDownloadTaskObservation,
  refreshTaskObservation,
  retryTransfer,
  controlTransfer,
  dismissTransfer,
  openDownloadSource,
  type TransferActivity,
} from "../lib/nativeTransferActivity";
import {
  downloadFileRoles,
  formatProgressPercent,
  taskStages,
  taskPhase,
  type DownloadStage,
} from "../lib/downloadStages";
import { formatTransferRate } from "../lib/downloadStages";
import type { UrlDownloadResult } from "../lib/nativeDownloadTasks";
import DownloadLinkDialog from "./DownloadLinkDialog";
import "../pages/secondary.css";
import "../pages/native-product.css";

const stageStatus = {
  done: "已完成",
  active: "处理中",
  paused: "已暂停",
  queued: "待处理",
  incomplete: "未完成",
};

function ProgressMeter({
  label,
  total,
  value,
}: {
  label: string;
  total?: number;
  value: number;
}) {
  if (!total)
    return (
      <div
        className="download-meter download-meter-unknown"
        role="progressbar"
        aria-label={label}
      />
    );
  return (
    <div
      className="download-meter"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={total}
      aria-valuenow={value}
    >
      <span
        className="download-meter-fill"
        style={{ transform: `scaleX(${value / total})` }}
      />
    </div>
  );
}

const StageRow = memo(function StageRow({
  label,
  state,
  completed,
  total,
  unit,
}: DownloadStage) {
  const status = stageStatus[state];
  const known = total !== undefined && total > 0;
  const count = Math.min(completed ?? 0, total ?? Infinity);
  const detail = known
    ? unit === "bytes"
      ? `${(count / 1024 ** 2).toFixed(1)} / ${(total / 1024 ** 2).toFixed(1)} MiB`
      : `${count} / ${total} ${unit === "steps" ? "步" : unit === "components" ? "个组件" : "个文件"}`
    : null;
  return (
    <li className="download-stage" data-state={state}>
      <span className="download-stage-mark" aria-hidden="true">
        <Circle className="download-stage-waiting" size={16} />
        <LoaderCircle className="download-stage-spinner" size={16} />
        <Check className="download-stage-check" size={16} />
        <Minus className="download-stage-incomplete" size={16} />
      </span>
      <span className="download-stage-name">{label}</span>
      {known ? (
        <ProgressMeter label={label + "进度"} total={total} value={count} />
      ) : (
        <span />
      )}
      <span className="download-stage-count">
        {detail}
        {known && <strong>{formatProgressPercent(count, total)}</strong>}
      </span>
      <span className="download-stage-state">{status}</span>
    </li>
  );
});

function StageList({
  stages,
  visible,
}: {
  stages: DownloadStage[];
  visible: boolean;
}) {
  const list = useRef<HTMLOListElement>(null);
  const previous = useRef<{ height: number; width: number } | null>(null);
  const layoutKey = stages.map((stage) => stage.id).join("/");
  useLayoutEffect(() => {
    const target = list.current!;
    const width = target.clientWidth;
    const height = target.scrollHeight;
    const before = previous.current;
    previous.current = { height, width };
    if (
      !visible ||
      !before ||
      before.width !== width ||
      before.height === height ||
      document.documentElement.dataset.reduceMotion === "true" ||
      matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;
    const animation = target.animate(
      [
        { height: `${before.height}px`, overflow: "clip" },
        { height: `${height}px`, overflow: "clip" },
      ],
      { duration: 220, easing: "cubic-bezier(0.2, 0.75, 0.25, 1)" },
    );
    return () => animation.cancel();
  }, [layoutKey, visible]);
  return (
    <ol
      ref={list}
      className="download-stages"
      data-visible={visible}
      aria-label="任务阶段"
    >
      {stages.map((stage) => (
        <StageRow key={stage.id} {...stage} />
      ))}
    </ol>
  );
}

function JobLog({
  jobId,
  snapshot,
  visible,
  enabled,
  executionId,
}: {
  enabled: boolean;
  executionId: string;
  jobId: string;
  snapshot: JobStatusSnapshot | null;
  visible: boolean;
}) {
  const tail = useRef({ lines: [] as string[], revision: 0 });
  const details = useRef<HTMLDetailsElement>(null);
  const [open, setOpen] = useState(false);
  const [events, setEvents] = useState<string[]>([]);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    tail.current = { lines: [], revision: 0 };
    void nativeTransport
      .subscribeJob?.(
        jobId,
        (message) => {
          const buffer = tail.current;
          buffer.lines.push(describeJobEvent(message));
          if (buffer.lines.length >= 2 * EVENT_LIMIT)
            buffer.lines.splice(0, EVENT_LIMIT);
          buffer.revision++;
        },
        controller.signal,
      )
      .catch(() => {
        if (!controller.signal.aborted)
          setNotice("技术日志暂时不可用，仍可查看实时安装状态。");
      });
    return () => controller.abort();
  }, [jobId, executionId, enabled]);
  useEffect(() => {
    if (snapshot?.state === "failed" && details.current)
      details.current.open = true;
  }, [snapshot?.state]);
  useEffect(() => {
    if (!open || !visible) return;
    let revision = -1;
    const flush = () => {
      const buffer = tail.current;
      if (buffer.revision === revision) return;
      revision = buffer.revision;
      setEvents(buffer.lines.slice(-EVENT_LIMIT));
    };
    flush();
    const timer = setInterval(flush, 250);
    return () => clearInterval(timer);
  }, [open, visible]);

  return (
    <details
      ref={details}
      className="native-job-log"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>文件与技术日志</summary>
      {open && (
        <>
          <code>{jobId}</code>
          {notice && <p>{notice}</p>}
          {snapshot?.reason && snapshot.reason !== snapshot.error?.message && (
            <p>{snapshot.reason}</p>
          )}
          {!!snapshot?.failed_files?.length && (
            <ul className="native-job-failures">
              {snapshot.failed_files.map((file) => (
                <li key={file.path}>
                  {file.path} · {file.message}
                </li>
              ))}
            </ul>
          )}
          {!!snapshot?.failed_files_dropped && (
            <p>另有 {snapshot.failed_files_dropped} 个失败文件。</p>
          )}
          <ol>
            {events.map((line, index) => (
              <li key={index}>{line}</li>
            ))}
          </ol>
        </>
      )}
    </details>
  );
}

function CurrentFiles({
  activity,
}: {
  activity: NonNullable<JobStatusSnapshot["activity"]>;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="native-job-files"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>查看正在处理的 {activity.files_in_progress} 个文件</summary>
      {open && (
        <>
          <ul>
            {activity.current_files.map((file, index) => (
              <li key={`${file.role}/${file.name}/${index}`}>
                <span>{downloadFileRoles[file.role] ?? file.role}</span>
                <strong title={file.name}>{file.name}</strong>
              </li>
            ))}
          </ul>
          {activity.files_in_progress > activity.current_files.length && (
            <p>
              另有 {activity.files_in_progress - activity.current_files.length}{" "}
              个文件正在处理。
            </p>
          )}
        </>
      )}
    </details>
  );
}

function displaySavedPath(path: string) {
  if (path.startsWith("\\\\?\\UNC\\")) return "\\\\" + path.slice(8);
  if (/^\\\\\?\\[A-Za-z]:\\/.test(path)) return path.slice(4);
  return path;
}

function TaskCard({
  task,
  visible,
  onImportLocal,
}: {
  task: TransferActivity;
  visible: boolean;
  onImportLocal: () => void;
}) {
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState(false);
  const [speed, setSpeed] = useState<number | null>(null);
  const previous = useRef<{
    at: number;
    bytes: number;
    execution: string;
  } | null>(null);
  useEffect(() => {
    const at = performance.now(),
      before = previous.current;
    if (
      !before ||
      before.execution !== task.execution_id ||
      task.network_bytes < before.bytes
    ) {
      previous.current = {
        at,
        bytes: task.network_bytes,
        execution: task.execution_id,
      };
      setSpeed(null);
    } else if (at - before.at >= 900) {
      setSpeed(
        Math.max(
          0,
          ((task.network_bytes - before.bytes) * 1000) / (at - before.at),
        ),
      );
      previous.current = {
        at,
        bytes: task.network_bytes,
        execution: task.execution_id,
      };
    }
  }, [task.execution_id, task.network_bytes, task.updated_unix_ms]);
  const active = ["running", "paused", "cancelling"].includes(task.state);
  const snapshot = task.execution,
    activity = snapshot.activity;
  const total = snapshot.progress?.total;
  const completed = Math.min(
    snapshot.progress?.completed ?? 0,
    total ?? Infinity,
  );
  const stages = taskStages(task);
  const linkResult =
    task.kind === "url" && task.state === "succeeded"
      ? (task.result as UrlDownloadResult | null)
      : null;
  const needsLinkAction =
    task.kind === "url" && task.error?.code === "link_requires_action";
  async function action(work: () => Promise<unknown>) {
    setPending(true);
    setNotice("");
    try {
      await work();
    } catch (cause) {
      setNotice(getErrorMessage(cause));
    } finally {
      setPending(false);
    }
  }
  return (
    <section
      className={
        "native-job" + (task.state === "paused" ? " native-job-paused" : "")
      }
    >
      <header className="native-job-heading">
        <div>
          <h2>{task.title}</h2>
          <p className="native-job-phase" role="status">
            {task.state === "succeeded" && (
              <Check size={17} aria-hidden="true" />
            )}
            <span
              className="download-phase-label"
              key={task.phase + task.state}
            >
              {taskPhase(task)}
            </span>
          </p>
        </div>
        <div className="download-task-controls">
          {(task.can_pause || task.can_resume) && (
            <button
              className="button"
              disabled={pending}
              onClick={() =>
                void action(async () => {
                  const accepted = await controlTransfer(
                    task.task_id,
                    task.can_resume ? "resume" : "pause",
                  );
                  setNotice(
                    accepted
                      ? "控制请求已接受，等待任务更新状态。"
                      : "当前阶段已改变，正在重新读取状态。",
                  );
                })
              }
            >
              {task.can_resume ? <Play size={15} /> : <Pause size={15} />}
              {task.can_resume ? "继续" : "暂停"}
            </button>
          )}
          {task.can_cancel && (
            <button
              className="button"
              disabled={pending}
              onClick={() =>
                void action(async () => {
                  const accepted = await controlTransfer(
                    task.task_id,
                    "cancel",
                  );
                  setNotice(
                    accepted
                      ? "已请求取消，正在等待写入结束并清理。"
                      : "任务正在完成最后的写入。",
                  );
                })
              }
            >
              <Ban size={15} />
              取消任务
            </button>
          )}
          {task.can_retry && (
            <button
              className="button"
              disabled={pending}
              onClick={() => void action(() => retryTransfer(task.task_id))}
            >
              <RefreshCw size={15} />
              {task.state === "requires_resume" ? "继续任务" : "重试失败内容"}
            </button>
          )}
          {!active && (
            <button
              className="button"
              disabled={pending}
              onClick={() => void action(() => dismissTransfer(task.task_id))}
              aria-label="移除任务记录"
            >
              <X size={16} />
            </button>
          )}
        </div>
      </header>
      {stages.length > 0 && <StageList visible={visible} stages={stages} />}
      {active && (
        <div className="native-job-progress">
          {total !== undefined && (
            <ProgressMeter
              label="安装文件进度"
              total={total}
              value={completed}
            />
          )}
          <dl className="native-job-metrics">
            <div>
              <dt>已处理文件</dt>
              <dd>
                {total === undefined
                  ? "按当前阶段统计"
                  : completed + " / " + total}
              </dd>
            </div>
            <div>
              <dt>实际网络传输</dt>
              <dd>{(task.network_bytes / 1024 ** 2).toFixed(1)} MiB</dd>
            </div>
            <div>
              <dt>当前速率</dt>
              <dd>{speed === null ? "正在测量" : formatTransferRate(speed)}</dd>
            </div>
          </dl>
        </div>
      )}
      {active && activity && activity.current_files.length > 0 && (
        <CurrentFiles activity={activity} />
      )}
      {task.control_reason && (
        <p className="native-job-notice">
          {getErrorMessage(task.control_reason)}
        </p>
      )}
      {notice && (
        <p className="native-job-notice" role="status">
          {notice}
        </p>
      )}
      {task.error && (
        <p className="inline-error" role="alert">
          {getErrorMessage(task.error)}
        </p>
      )}
      {linkResult && (
        <div className="native-job-notice" role="status">
          <p>
            已保存：<strong>{displaySavedPath(linkResult.path)}</strong>
          </p>
          <p>
            {
              {
                local_fingerprint: "只有本地指纹，来源未提供校验值。",
                provided_checksum: "与指定的 SHA-1 一致。",
                source_checksum: "与平台清单的 SHA-1 一致。",
              }[linkResult.verification]
            }
          </p>
        </div>
      )}
      {needsLinkAction && (
        <div className="native-page-actions">
          {task.source_page && (
            <button
              type="button"
              className="button"
              disabled={pending}
              onClick={() =>
                void action(() => openDownloadSource(task.task_id))
              }
            >
              打开来源
            </button>
          )}
          <button type="button" className="button" onClick={onImportLocal}>
            导入本地整合包
          </button>
        </div>
      )}
      {task.persistence_error && (
        <p className="inline-error" role="alert">
          下载进度未能保存。{getErrorMessage(task.persistence_error)}
        </p>
      )}
      {task.sources.length > 0 && (
        <details className="native-job-files">
          <summary>下载来源与共享预算</summary>
          <ul>
            {task.sources.map((source) => (
              <li key={source.origin}>
                <strong>{source.origin}</strong>
                <span>
                  {source.active_requests} 个请求正在传输，
                  {source.queued_requests} 个等待，来源上限{" "}
                  {source.request_limit}
                  {source.retry_after_ms !== null
                    ? "，等待约 " +
                      Math.ceil(source.retry_after_ms / 1000) +
                      " 秒"
                    : ""}
                </span>
              </li>
            ))}
          </ul>
        </details>
      )}
      {task.previous_attempts.length > 0 && (
        <details className="native-job-files">
          <summary>此前的 {task.previous_attempts.length} 次执行</summary>
          <ul>
            {task.previous_attempts.map((attempt) => (
              <li key={attempt.execution_id}>
                第 {attempt.attempt} 次 ·{" "}
                {attempt.error
                  ? getErrorMessage(attempt.error)
                  : "执行已中断，可从任务列表重试。"}
              </li>
            ))}
          </ul>
        </details>
      )}
      <JobLog
        jobId={task.task_id}
        executionId={task.execution_id}
        snapshot={snapshot}
        visible={visible}
        enabled={
          active &&
          [
            "staging",
            "downloading",
            "installing_loader",
            "recovering",
          ].includes(task.phase)
        }
      />
    </section>
  );
}
export default function NativeConnection({
  visible,
  onImportLocal,
}: {
  visible: boolean;
  onImportLocal: () => void;
}) {
  const { tasks, error, loading } = useDownloadTaskObservation();
  const [linkForm, setLinkForm] = useState<{ id: number } | null>(null);
  const nextLinkForm = useRef(0);
  return (
    <section className="native-downloads" aria-label="下载任务">
      <header className="native-page-heading">
        <div>
          <h1>下载任务</h1>
          <p>查看安装进度、正在处理的文件和任务结果。</p>
        </div>
        <button
          type="button"
          className="button"
          onClick={() => setLinkForm({ id: ++nextLinkForm.current })}
        >
          从链接下载
        </button>
      </header>
      {visible && linkForm && (
        <DownloadLinkDialog
          key={linkForm.id}
          onClose={() =>
            setLinkForm((current) => (current === linkForm ? null : current))
          }
        />
      )}
      {error && (
        <div className="inline-error" role="alert">
          <p>{error}</p>
          <button className="button" onClick={refreshTaskObservation}>
            重新读取
          </button>
        </div>
      )}
      {!tasks.length && loading && <p role="status">正在读取下载任务…</p>}
      {!tasks.length && !error && !loading && (
        <div className="native-first-run">
          <Download size={32} strokeWidth={1.3} aria-hidden="true" />
          <div>
            <h2>暂无下载任务</h2>
            <p>安装游戏，或将整合包拖入窗口。任务开始后可在这里查看进度。</p>
          </div>
          <a href="#download?category=game" className="button button-primary">
            下载游戏
          </a>
        </div>
      )}
      {tasks.map((task) => (
        <TaskCard
          key={task.task_id}
          task={task}
          visible={visible}
          onImportLocal={onImportLocal}
        />
      ))}
    </section>
  );
}
