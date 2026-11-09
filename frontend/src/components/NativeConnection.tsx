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
import { useInstallJob } from "./NativeDownloadActivity";
import { nativeTransport, type JobStatusSnapshot } from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import { describeJobEvent } from "../lib/jobEventText";
import { EVENT_LIMIT } from "../lib/eventTail";
import {
  packForJob,
  useNativeTransfers,
  controlTransfer,
  dismissTransfer,
  type TransferActivity,
} from "../lib/nativeTransferActivity";
import {
  downloadFileRoles,
  formatProgressPercent,
  installStages,
  type DownloadStage,
} from "../lib/downloadStages";
import { formatTransferRate, installPhase } from "../lib/nativeInstallActivity";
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
}: {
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
    const controller = new AbortController();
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
  }, [jobId]);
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

type InstallJob = ReturnType<typeof useInstallJob>;

function TaskCard({
  job,
  transfer,
  visible,
}: {
  job?: InstallJob;
  transfer?: TransferActivity;
  visible: boolean;
}) {
  const jobId = job?.jobId ?? "";
  const snapshot = job?.snapshot ?? null;
  const activity = snapshot?.activity;
  const pack = packForJob(jobId);
  const total = snapshot?.progress?.total;
  const completed =
    total === undefined
      ? 0
      : Math.min(snapshot?.progress?.completed ?? 0, total);
  const running = snapshot?.state === "running";
  const pending = Boolean(job && !snapshot && !job.error);
  const busy = Boolean(
    (transfer &&
      ["running", "paused", "cancelling"].includes(transfer.state)) ||
    running ||
    pending,
  );
  const paused = transfer
    ? transfer.state === "paused"
    : activity?.paused === true;
  const phase = paused
    ? "已暂停 · 继续后接着下载"
    : transfer?.state === "cancelling"
      ? "正在取消并清理未完成的文件"
      : (transfer?.message ?? installPhase(snapshot));
  const stages = transfer
    ? transfer.stages
    : [...(pack?.stages ?? []), ...(snapshot ? installStages(snapshot) : [])];
  const installPending = Boolean(
    (transfer?.kind === "pack" && stages?.length && busy) ||
    (pack && !snapshot),
  );
  const [notice, setNotice] = useState("");
  const [cancelPending, setCancelPending] = useState(false);
  useEffect(() => {
    if (!busy) setNotice("");
  }, [busy]);

  async function control(action: "pause" | "resume" | "cancel") {
    setCancelPending(true);
    setNotice("");
    try {
      let accepted;
      if (transfer) accepted = await controlTransfer(transfer.id, action);
      else {
        const { invoke } = await import("@tauri-apps/api/core");
        accepted = await invoke<boolean>("control_download", {
          id: jobId,
          action,
        });
        if (!accepted) setNotice("任务正在完成最后的写入，稍后显示结果。");
      }
      if (action === "cancel" && accepted)
        setNotice("已请求取消，正在等待写入结束并清理。");
      job?.refresh();
    } catch (cause) {
      setNotice(getErrorMessage(cause));
    } finally {
      setCancelPending(false);
    }
  }

  return (
    <section
      className={`native-job${transfer ? " native-job-import" : ""}${paused ? " native-job-paused" : ""}`}
      aria-busy={pending}
    >
      <header className="native-job-heading">
        <div>
          <h2>
            {transfer?.title ?? activity?.title ?? pack?.title ?? "游戏安装"}
          </h2>
          <p className="native-job-phase" role="status">
            {snapshot?.state === "committed" && (
              <Check size={17} aria-hidden="true" />
            )}
            <span className="download-phase-label" key={phase}>
              {phase}
            </span>
          </p>
        </div>
        {running || (busy && transfer?.controlId) ? (
          <div className="download-task-controls">
            <button
              className="button"
              title={
                !transfer && !activity?.can_pause && !paused
                  ? "当前正在安装加载器或写入结果，可取消任务或离开此页"
                  : undefined
              }
              disabled={
                cancelPending ||
                transfer?.state === "cancelling" ||
                (!transfer && !activity?.can_pause && !paused)
              }
              onClick={() => void control(paused ? "resume" : "pause")}
            >
              {paused ? <Play size={15} /> : <Pause size={15} />}{" "}
              {paused ? "继续" : "暂停"}
            </button>
            <button
              className="button"
              disabled={cancelPending || transfer?.state === "cancelling"}
              onClick={() => void control("cancel")}
            >
              <Ban size={15} aria-hidden="true" /> 取消任务
            </button>
          </div>
        ) : busy ? (
          <Download size={20} aria-hidden="true" />
        ) : transfer ? (
          <button
            className="button"
            onClick={() => dismissTransfer(transfer.id)}
            aria-label="移除任务记录"
          >
            <X size={16} />
          </button>
        ) : null}
      </header>
      {Boolean(stages?.length || installPending) && (
        <StageList
          visible={visible}
          stages={[
            ...(stages ?? []).map((stage) =>
              paused && stage.state === "active"
                ? { ...stage, state: "paused" as const }
                : stage,
            ),
            ...(installPending
              ? [
                  {
                    id: "install_game",
                    label: "安装游戏",
                    state:
                      pending || transfer?.handoffInstanceId
                        ? ("active" as const)
                        : ("queued" as const),
                  },
                ]
              : []),
          ]}
        />
      )}
      {busy && (
        <div className="native-job-progress">
          <ProgressMeter
            label={transfer ? "资源处理进度" : "安装文件进度"}
            total={transfer?.total ?? total}
            value={transfer?.completed ?? completed}
          />
          {job && (
            <dl className="native-job-metrics">
              <div>
                <dt>已处理文件</dt>
                <dd>
                  {total === undefined
                    ? "正在统计"
                    : `${completed} / ${total}${total ? ` · ${formatProgressPercent(completed, total)}` : ""}`}
                </dd>
              </div>
              <div>
                <dt>剩余文件</dt>
                <dd>{total === undefined ? "正在统计" : total - completed}</dd>
              </div>
              <div>
                <dt>网络传输</dt>
                <dd>
                  {job.speed === null
                    ? "正在测量"
                    : job.speed === 0
                      ? "暂无传输"
                      : formatTransferRate(job.speed)}
                </dd>
              </div>
            </dl>
          )}
        </div>
      )}
      {running && activity && activity.current_files.length > 0 && (
        <CurrentFiles activity={activity} />
      )}
      {notice && (
        <p className="native-job-notice" role="status">
          {notice}
        </p>
      )}
      {job?.error && (
        <div className="inline-error" role="alert">
          <p>无法读取安装状态。{job.error}</p>
          <button className="button" onClick={job.refresh}>
            <RefreshCw size={15} /> 重新读取
          </button>
        </div>
      )}
      {snapshot?.error && (
        <p className="inline-error" role="alert">
          {snapshot.error.message}
        </p>
      )}
      {jobId && <JobLog jobId={jobId} snapshot={snapshot} visible={visible} />}
    </section>
  );
}

export default function NativeConnection({ visible }: { visible: boolean }) {
  const job = useInstallJob();
  const transfers = useNativeTransfers();
  const pack = packForJob(job.jobId);
  const currentTransfers = transfers.filter(
    (transfer) => transfer.id !== pack?.id,
  );
  return (
    <section className="native-downloads" aria-label="下载任务">
      <header className="native-page-heading">
        <div>
          <h1>下载任务</h1>
          <p>查看安装进度、正在处理的文件和任务结果。</p>
        </div>
      </header>
      {!job.jobId && !currentTransfers.length && (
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
      {[
        ...currentTransfers.map((currentTransfer) => (
          <TaskCard
            key={`transfer-${currentTransfer.id}`}
            transfer={currentTransfer}
            visible={visible}
          />
        )),
        job.jobId && (
          <TaskCard
            key={pack ? `transfer-${pack.id}` : job.jobId}
            job={job}
            visible={visible}
          />
        ),
      ]}
    </section>
  );
}
