import { useEffect, useState } from "react";
import {
  Ban,
  Check,
  Circle,
  Download,
  LoaderCircle,
  Minus,
  RefreshCw,
} from "lucide-react";
import { nativeTransport } from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import { describeJobEvent } from "../lib/jobEventText";
import { appendEventTail } from "../lib/eventTail";
import {
  packStagesForJob,
  type TransferActivity,
} from "../lib/nativeTransferActivity";
import {
  downloadFileRoles,
  formatProgressPercent,
  installStages,
  type DownloadStage,
} from "../lib/downloadStages";
import {
  formatTransferRate,
  installPhase,
  type useNativeInstallActivity,
} from "../lib/nativeInstallActivity";
import "../pages/secondary.css";
import "../pages/native-product.css";

const stageStatus = {
  done: { label: "已完成", icon: Check },
  active: { label: "处理中", icon: LoaderCircle },
  queued: { label: "待处理", icon: Circle },
  incomplete: { label: "未完成", icon: Minus },
};

function StageList({ stages }: { stages: DownloadStage[] }) {
  return (
    <ol className="download-stages" aria-label="任务阶段">
      {stages.map(({ id, label, state, completed, total, unit }) => {
        const { label: status, icon: Icon } = stageStatus[state];
        const known = total !== undefined && total > 0;
        const count = Math.min(completed ?? 0, total ?? Infinity);
        const detail = known
          ? unit === "bytes"
            ? `${(count / 1024 ** 2).toFixed(1)} / ${(total / 1024 ** 2).toFixed(1)} MiB`
            : `${count} / ${total} ${unit === "steps" ? "步" : unit === "components" ? "个组件" : "个文件"}`
          : null;
        return (
          <li key={id} className="download-stage" data-state={state}>
            <Icon size={16} aria-hidden="true" />
            <span className="download-stage-name">{label}</span>
            {known ? (
              <progress max={total} value={count} aria-label={label + "进度"} />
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
      })}
    </ol>
  );
}

export default function NativeConnection({
  job,
  transfer,
}: {
  job: ReturnType<typeof useNativeInstallActivity>;
  transfer: TransferActivity | null;
}) {
  const { jobId, snapshot, speed, error, refresh } = job;
  const [events, setEvents] = useState<string[]>([]);
  const [notice, setNotice] = useState("");
  const [cancelPending, setCancelPending] = useState(false);
  useEffect(() => {
    if (!jobId) return;
    const controller = new AbortController();
    void nativeTransport
      .subscribeJob?.(
        jobId,
        (message) =>
          setEvents((previous) =>
            appendEventTail(previous, describeJobEvent(message)),
          ),
        controller.signal,
      )
      .catch(() => {
        if (!controller.signal.aborted)
          setNotice("技术日志暂时不可用，仍可查看实时安装状态。");
      });
    return () => controller.abort();
  }, [jobId]);

  const activity = snapshot?.activity;
  const progress = snapshot?.progress;
  const running = snapshot?.state === "running";
  const total = progress?.total;
  const completed =
    total === undefined ? 0 : Math.min(progress?.completed ?? 0, total);
  const remaining =
    total === undefined
      ? null
      : Math.max(0, total - (progress?.completed ?? 0));
  const phase = installPhase(snapshot);
  const stages = [
    ...packStagesForJob(jobId),
    ...(snapshot ? installStages(snapshot) : []),
  ];

  async function cancel() {
    setCancelPending(true);
    try {
      const result = await nativeTransport.cancel(jobId);
      setNotice(
        result.cancelled
          ? "已请求取消，正在等待安装任务退出。"
          : "任务已进入收尾，正在刷新结果。",
      );
      refresh();
    } catch (cause) {
      setNotice(getErrorMessage(cause));
    } finally {
      setCancelPending(false);
    }
  }

  return (
    <section className="native-downloads" aria-label="下载任务">
      <header className="native-page-heading">
        <div>
          <h1>下载任务</h1>
          <p>查看安装进度、正在处理的文件和任务结果。</p>
        </div>
      </header>
      {transfer && (
        <section className="native-job native-job-import" aria-busy="true">
          <div className="native-job-heading">
            <div>
              <h2>{transfer.title}</h2>
              <p role="status">{transfer.message}</p>
            </div>
            <Download size={20} aria-hidden="true" />
          </div>
          {transfer.stages?.length ? (
            <StageList
              stages={[
                ...transfer.stages,
                { id: "install_game", label: "安装游戏", state: "queued" },
              ]}
            />
          ) : (
            <progress aria-label="资源处理进度" />
          )}
        </section>
      )}
      {!jobId && !transfer && (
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
      {jobId && (
        <section className="native-job">
          <header className="native-job-heading">
            <div>
              <h2>{activity?.title ?? "游戏安装"}</h2>
              <p className="native-job-phase" role="status">
                {snapshot?.state === "committed" && (
                  <Check size={17} aria-hidden="true" />
                )}
                {phase}
              </p>
            </div>
            {running && (
              <button
                className="button"
                disabled={cancelPending}
                onClick={() => void cancel()}
              >
                <Ban size={15} aria-hidden="true" /> 取消任务
              </button>
            )}
          </header>
          {running && (
            <div className="native-job-progress">
              <progress
                max={total || undefined}
                value={total ? completed : undefined}
                aria-label="安装文件进度"
              />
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
                  <dd>{remaining ?? "正在统计"}</dd>
                </div>
                <div>
                  <dt>网络传输</dt>
                  <dd>
                    {speed === null
                      ? "正在测量"
                      : speed === 0
                        ? "暂无传输"
                        : formatTransferRate(speed)}
                  </dd>
                </div>
              </dl>
            </div>
          )}
          {stages.length > 0 && <StageList stages={stages} />}
          {running && !!activity?.current_files.length && (
            <details className="native-job-files">
              <summary>
                查看正在处理的 {activity.files_in_progress} 个文件
              </summary>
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
                  另有{" "}
                  {activity.files_in_progress - activity.current_files.length}{" "}
                  个文件正在处理。
                </p>
              )}
            </details>
          )}
          {notice && (
            <p className="native-job-notice" role="status">
              {notice}
            </p>
          )}
          {error && (
            <div className="inline-error" role="alert">
              <p>无法读取安装状态。{error}</p>
              <button className="button" onClick={refresh}>
                <RefreshCw size={15} /> 重新读取
              </button>
            </div>
          )}
          {snapshot?.error && (
            <p className="inline-error" role="alert">
              {snapshot.error.message}
            </p>
          )}
          {(events.length > 0 ||
            snapshot?.reason ||
            !!snapshot?.failed_files?.length) && (
            <details
              className="native-job-log"
              open={snapshot?.state === "failed" || undefined}
            >
              <summary>文件与技术日志</summary>
              <code>{jobId}</code>
              {snapshot?.reason &&
                snapshot.reason !== snapshot.error?.message && (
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
            </details>
          )}
        </section>
      )}
    </section>
  );
}
