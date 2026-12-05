import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Ban,
  Check,
  ChevronLeft,
  ChevronRight,
  Circle,
  Download,
  FolderCheck,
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
  readDownloadHistory,
  readDownloadOrigins,
  readDownloadTask,
  type TransferActivity,
} from "../lib/nativeTransferActivity";
import {
  downloadFileRoles,
  downloadTailNotes,
  formatProgressPercent,
  formatTransferRate,
  formatTransferSize,
  localPhaseLabel,
  taskStages,
  taskPhase,
  type DownloadStage,
} from "../lib/downloadStages";
import { isActiveTask, type UrlDownloadResult, type DownloadTaskSummary, type DownloadTaskPage, type DownloadOriginActivity } from "../lib/nativeDownloadTasks";
import TaskResultActions, { gameInstallKind } from "./TaskResultActions";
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
  const count = Math.min(completed ?? 0, total ?? Infinity);
  const known = total !== undefined && total > 0 && (state !== "done" || count === total);
  const detail = known
    ? unit === "bytes"
      ? `${formatTransferSize(count)} / ${formatTransferSize(total)}`
      : `${count} / ${total} ${unit === "steps" ? "步" : unit === "components" ? "个组件" : "个文件"}`
    : null;
  return (
    <li className="download-stage" data-state={state} data-counted={known}>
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
  result,
  snapshot,
  visible,
  enabled,
  executionId,
}: {
  enabled: boolean;
  executionId: string;
  jobId: string;
  result: unknown;
  snapshot: (TransferActivity['execution'] & Pick<TransferActivity, 'state' | 'error'>) | null;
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

  const transfers = open ? downloadTailNotes(result) : [];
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
          {transfers.length > 0 && <>
            <p>最后完成的文件传输（最近完成的排在前面）</p>
            <ol>{transfers.map((note, i) => <li key={i}>{note}</li>)}</ol>
          </>}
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
  onDismissed,
}: {
  task: TransferActivity;
  visible: boolean;
  onImportLocal: () => void;
  onDismissed: () => void;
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
  });
  const active = ["running", "paused", "cancelling"].includes(task.state);
  const snapshot = task.execution,
    activity = snapshot.activity;
  const total = snapshot.progress?.total;
  const completed = Math.min(
    snapshot.progress?.completed ?? 0,
    total ?? Infinity,
  );
  const stages = taskStages(task);
  const localLabel = task.kind === "url" ? "校验与保存" : "安装与校验";
  const localStatus = task.state === "succeeded" ? "已完成"
    : task.state === "paused" ? "已暂停"
    : task.state === "requires_resume" ? "等待继续"
    : task.state === "cancelling" ? "正在停止"
    : task.state === "cancelled" || task.state === "failed" ? "未完成"
    : localPhaseLabel(task.phase, task.kind);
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
      data-state={task.state}
    >
      <header className="native-job-heading">
        <div>
          {!(task.state === "succeeded" && task.instance_id && gameInstallKind(task.kind)) && <h2>{task.title}</h2>}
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
              onClick={() => void action(async () => {
                await dismissTransfer(task.task_id);
                onDismissed();
              })}
              aria-label="移除任务记录" title="仅移除任务记录，不删除已安装文件"
            >
              <X size={16} />
            </button>
          )}
        </div>
      </header>
      {task.state === "succeeded" && task.instance_id && <TaskResultActions key={task.task_id} task={task}/>}
      <div className="task-progress-pair">
        <section aria-label="下载" className="task-progress-lane">
          <h3><Download size={17} aria-hidden="true" />下载</h3>
          <div className="task-progress-reading">
            <strong>{formatTransferSize(task.network_bytes)}</strong>
            <span>已从网络接收</span>
          </div>
          {task.state === "running" && <span className="task-progress-caption">
            {speed === null ? "正在测量网速" : "当前网速 " + formatTransferRate(speed)}
          </span>}
          {task.state === "paused" && <span className="task-progress-caption">已暂停</span>}
        </section>
        <section aria-label={localLabel} className="task-progress-lane">
          <h3><FolderCheck size={17} aria-hidden="true" />{localLabel}</h3>
          {total != null && total > 0 ? <>
            <div className="task-progress-reading">
              <strong>{formatProgressPercent(completed, total)}</strong>
              <span>{completed.toLocaleString()} / {total.toLocaleString()} 个文件已处理</span>
            </div>
            <ProgressMeter label="安装与校验文件进度" total={total} value={completed} />
          </> : <div className="task-progress-reading"><strong>{localStatus}</strong></div>}
        </section>
      </div>
      {stages.length > 0 && <details className="journey-completed-stages" key={task.task_id}>
        <summary>{gameInstallKind(task.kind) ? "查看安装过程" : "查看任务明细"} · {stages.length} 个阶段</summary>
        <StageList visible={visible} stages={stages} />
      </details>}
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
        result={task.result}
        executionId={task.execution_id}
        snapshot={{ ...snapshot, state: task.state, error: task.error }}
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
function OriginPanel({ running }: { running: boolean }) {
  const [open, setOpen] = useState(false);
  const [sources, setSources] = useState<DownloadOriginActivity[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!open) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const latest = await readDownloadOrigins();
        if (!disposed) {
          setSources(latest);
          setError("");
        }
      } catch (cause) {
        if (!disposed) setError(getErrorMessage(cause));
      }
      if (!disposed && running) timer = setTimeout(read, 750);
    }
    void read();
    return () => { disposed = true; clearTimeout(timer); };
  }, [open, running]);
  return (
    <details className="native-job-files download-origins" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>下载来源与共享预算</summary>
      {error && <p role="alert">{error}</p>}
      {!error && !sources.length && <p>当前没有来源活动。</p>}
      <ul>
        {sources.map((source) => (
          <li key={source.origin}>
            <strong>{source.origin}</strong>
            <span>{source.active_requests} 个请求正在传输，{source.queued_requests} 个等待，来源上限 {source.request_limit}
              {source.retry_after_ms === null ? "" : "，等待约 " + Math.ceil(source.retry_after_ms / 1000) + " 秒"}
            </span>
          </li>
        ))}
      </ul>
    </details>
  );
}

function TaskDetail({ id, summary, onImportLocal, onDismissed }: {
  id: string;
  summary?: DownloadTaskSummary;
  onImportLocal: () => void;
  onDismissed: () => void;
}) {
  const [task, setTask] = useState<TransferActivity>();
  const [error, setError] = useState("");
  const [revision, retry] = useState(0);
  const observation = summary ?? task;
  const state = observation?.state;
  const execution = observation?.execution_id;
  const active = observation ? isActiveTask(observation) : false;
  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      try {
        const detail = await readDownloadTask(id);
        if (!disposed) {
          setTask(detail);
          setError("");
        }
      } catch (cause) {
        if (!disposed) setError(getErrorMessage(cause));
      }
      if (!disposed && active) timer = setTimeout(read, 400);
    }
    void read();
    return () => { disposed = true; clearTimeout(timer); };
  }, [id, execution, state, active, revision]);
  return (
    <>
      {error && (
        <div role="alert">
          <p>{error}</p>
          <button className="button" onClick={() => retry((value) => value + 1)}>重新读取</button>
        </div>
      )}
      {task && task.execution_id === execution
        ? <TaskCard task={task} visible onImportLocal={onImportLocal} onDismissed={onDismissed} />
        : !error && <p role="status">正在读取任务详情…</p>}
    </>
  );
}

export default function NativeConnection({
  visible,
  onImportLocal,
  taskId,
  onFocusTask,
  onClearTask,
}: {
  visible: boolean;
  onImportLocal: () => void;
  taskId?: string;
  onFocusTask: (id: string) => void;
  onClearTask: (id: string) => void;
}) {
  const { tasks, error, loading, revision, latest_finished } = useDownloadTaskObservation();
  const [history, setHistory] = useState<DownloadTaskPage | null>(null);
  const [historyError, setHistoryError] = useState("");
  const [offset, setOffset] = useState(0);
  const [historyRequest, retryHistory] = useState(0);
  useEffect(() => {
    if (!visible) return;
    let disposed = false;
    void readDownloadHistory(offset, 20).then(
      (page) => {
        if (disposed) return;
        setHistory(page);
        setHistoryError([...new Set(page.issues.map((issue) => getErrorMessage(issue)))].join("\n"));
      },
      (cause) => { if (!disposed) setHistoryError(getErrorMessage(cause)); },
    );
    return () => { disposed = true; };
  }, [visible, offset, revision, historyRequest]);
  const rows = new Map<string, DownloadTaskSummary>();
  for (const task of tasks) rows.set(task.task_id, task);
  for (const task of history?.tasks ?? []) if (!rows.has(task.task_id)) rows.set(task.task_id, task);
  if (latest_finished && offset === 0 && !rows.has(latest_finished.task_id))
    rows.set(latest_finished.task_id, latest_finished);
  const defaultTask =
    (offset > 0 ? history?.tasks[0] : tasks[0] ?? latest_finished) ??
    rows.values().next().value;
  const focusedId = taskId || defaultTask?.task_id;
  const [linkForm, setLinkForm] = useState<{ id: number } | null>(null);
  const nextLinkForm = useRef(0);
  function pageTo(next: number) {
    setHistory(null);
    setOffset(next);
    if (taskId) onClearTask(taskId);
  }
  return (
    <section className="native-downloads" aria-label="下载任务">
      <header className="download-workspace-toolbar">
        <p>{tasks.length ? `${tasks.length} 个任务进行中` : focusedId ? "当前没有进行中的任务" : null}</p>
        <button
          type="button"
          className="button"
          onClick={() => setLinkForm({ id: ++nextLinkForm.current })}
        >
          <Download size={16} aria-hidden="true" /> 从链接下载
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
      {(error || historyError) && (
        <div className="inline-error" role="alert">
          <p>{error || historyError}</p>
          <button className="button" onClick={() => { refreshTaskObservation(); retryHistory((value) => value + 1); }}>
            重新读取
          </button>
        </div>
      )}
      {visible && !focusedId && (loading || (!history && !historyError)) && <p role="status">正在读取下载任务…</p>}
      {visible && !focusedId && history && !error && !historyError && (
        <div className="download-empty">
          <Download size={26} strokeWidth={1.4} aria-hidden="true" />
          <div>
            <h2>暂无下载任务</h2>
            <p>游戏、整合包和资源的安装进度会显示在这里。</p>
          </div>
          <a href="#download?category=game" className="button button-primary">
            下载游戏
          </a>
        </div>
      )}
      {visible && focusedId && (
        <>
          <div className="download-task-workspace" data-has-list={rows.size > 1 || (rows.size > 0 && !rows.has(focusedId))}>
            {(rows.size > 1 || (rows.size > 0 && !rows.has(focusedId))) && (
              <div className="download-task-queue">
                <h2>任务列表</h2>
                <ul aria-label="下载任务列表">
                  {[...rows.values()].map((task) => (
                    <li key={task.task_id}>
                      <button type="button"
                        data-state={task.state}
                        aria-pressed={task.task_id === focusedId}
                        onClick={() => onFocusTask(task.task_id)}>
                        <span>
                          <strong title={task.title}>{task.title}</strong>
                          <small>{taskPhase(task)}</small>
                        </span>
                        <ChevronRight size={15} aria-hidden="true" />
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div className="download-task-detail">
              <TaskDetail key={focusedId} id={focusedId} summary={rows.get(focusedId)} onImportLocal={onImportLocal}
                onDismissed={() => onClearTask(focusedId)} />
            </div>
          </div>
          <OriginPanel running={tasks.length > 0} />
        </>
      )}
      {visible && (offset > 0 || history?.next_offset != null) && (
        <nav className="download-history-paging" aria-label="下载历史分页">
          <button className="button" disabled={!offset}
            onClick={() => pageTo(Math.max(0, offset - 20))}>
            <ChevronLeft size={15} aria-hidden="true" /> 上一页
          </button>
          <span>第 {Math.floor(offset / 20) + 1} 页</span>
          <button className="button" disabled={history?.next_offset == null}
            onClick={() => { if (history?.next_offset != null) pageTo(history.next_offset); }}>
            下一页 <ChevronRight size={15} aria-hidden="true" />
          </button>
        </nav>
      )}
    </section>
  );
}
