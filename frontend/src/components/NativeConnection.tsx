import { useEffect, useRef, useState } from "react";
import { Ban, Check, Download, RefreshCw } from "lucide-react";
import {
  TauriGateway,
  nativeTransport,
  type JobStatusSnapshot,
} from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import { describeJobEvent } from "../lib/jobEventText";
import { appendEventTail, EVENT_LIMIT } from "../lib/eventTail";
import { createStatusRefresh } from "../lib/statusRefresh";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import "../pages/secondary.css";
import "../pages/native-product.css";

const service = new TauriGateway(nativeTransport);

export default function NativeConnection({
  initialJobId = "",
}: {
  initialJobId?: string;
}) {
  const [jobId] = useState(initialJobId);
  const [snapshot, setSnapshot] = useState<JobStatusSnapshot | null>(null);
  const [events, setEvents] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const subscription = useRef<AbortController | null>(null);
  useEffect(() => {
    if (!jobId) return;
    const controller = new AbortController();
    subscription.current = controller;
    let active = true;
    const readStatus = async () => {
      try {
        const result = await service.status(jobId);
        if (!active || controller.signal.aborted) return;
        setSnapshot(result);
        if (result.state === "committed")
          await nativeInstanceStore.refresh().catch(() => {});
      } catch (cause) {
        if (active && !controller.signal.aborted)
          setError(getErrorMessage(cause));
      }
    };
    const refresh = createStatusRefresh(
      readStatus,
      (cause) => {
        if (active && !controller.signal.aborted)
          setError(getErrorMessage(cause));
      },
      controller.signal,
    );
    void readStatus();
    void service
      .subscribeJob(
        jobId,
        (message) => {
          if (!active || controller.signal.aborted) return;
          setEvents((previous) =>
            appendEventTail(previous, describeJobEvent(message)),
          );
          if (message.kind === "finished") void readStatus();
          else refresh.request();
        },
        controller.signal,
      )
      .catch((cause) => {
        if (active && !controller.signal.aborted)
          setError(getErrorMessage(cause));
      });
    return () => {
      active = false;
      refresh.dispose();
      controller.abort();
      subscription.current = null;
    };
  }, [jobId]);
  const stateLabel = snapshot
    ? {
        running: "安装进行中",
        committed: "安装已提交",
        failed: "安装失败",
        cancelled: "安装已取消",
      }[snapshot.state]
    : "正在读取任务";
  return (
    <section className="native-downloads" aria-label="下载任务">
      <header className="native-page-heading">
        <div>
          <h1>下载任务</h1>
          <p>查看安装进度，或继续处理未完成的任务。</p>
        </div>
        {jobId && (
          <button
            className="button"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void service
                .status(jobId)
                .then(setSnapshot)
                .catch((cause) => setError(getErrorMessage(cause)))
                .finally(() => setBusy(false));
            }}
          >
            <RefreshCw size={15} /> 刷新任务
          </button>
        )}
      </header>
      {!jobId ? (
        <div className="native-first-run">
          <Download size={32} strokeWidth={1.3} />
          <div>
            <h2>从一次安装开始</h2>
            <p>
              在下载中心选择游戏与组件，或把 .mrpack / 整合包 .zip
              文件拖入窗口；安装开始后，这里会显示进度。
            </p>
          </div>
          <a href="#download?category=game" className="button button-primary">
            下载游戏
          </a>
        </div>
      ) : (
        <section
          className="native-job"
          aria-busy={snapshot?.state === "running"}
        >
          <header className="native-job-heading">
            <div>
              <h2>{stateLabel}</h2>
              <code>{jobId}</code>
            </div>
            {snapshot?.state === "running" && (
              <button
                className="button"
                disabled={busy}
                onClick={() => {
                  setBusy(true);
                  setError("");
                  void service
                    .cancel(jobId)
                    .then((result) =>
                      setNotice(
                        result.cancelled
                          ? "取消请求已接收；最终状态以任务终态为准。"
                          : "任务未接受取消，请读取实际终态。",
                      ),
                    )
                    .catch((cause) => setError(getErrorMessage(cause)))
                    .finally(() => setBusy(false));
                }}
              >
                <Ban size={15} /> 取消任务
              </button>
            )}
          </header>
          <div className="native-job-progress">
            {snapshot?.progress ? (
              <>
                <progress
                  max={snapshot.progress.total}
                  value={snapshot.progress.completed}
                  aria-label="安装文件进度"
                />
                <span>
                  {snapshot.progress.completed} /{" "}
                  {snapshot.progress.total ?? "总量未知"} 项
                </span>
              </>
            ) : (
              <p>正在等待服务提供任务进度…</p>
            )}
          </div>
          {notice && (
            <p className="inline-success" role="status">
              {notice}
            </p>
          )}
          {snapshot?.error && (
            <p className="inline-error" role="alert">
              {snapshot.error.message}
            </p>
          )}
          {snapshot?.reason && <p>结束原因：{snapshot.reason}</p>}
          {!!snapshot?.failed_files?.length && (
            <ul className="native-job-failures">
              {snapshot.failed_files.map((file) => (
                <li key={file.path}>
                  {file.path}：{file.message}
                </li>
              ))}
            </ul>
          )}
          {!!snapshot?.failed_files_dropped && (
            <p>另有 {snapshot.failed_files_dropped} 个失败文件未展开。</p>
          )}
          {snapshot?.state === "committed" && (
            <p className="native-job-success">
              <Check size={17} /> 安装已提交；返回实例页即可启动。
            </p>
          )}
          {!!events.length && (
            <details className="native-job-log">
              <summary>
                任务事件（最近 {Math.min(events.length, EVENT_LIMIT)} 条）
              </summary>
              <ol>
                {events.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ol>
            </details>
          )}
        </section>
      )}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
