import { useEffect, useRef, useState } from "react";
import {
  TauriGateway,
  nativeTransport,
  type JobEventDto,
  type JobStatusSnapshot,
} from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import "../pages/secondary.css";

import { appendEventTail, EVENT_LIMIT } from "../lib/eventTail";
import { createStatusRefresh } from "../lib/statusRefresh";
const service = new TauriGateway(nativeTransport);
export default function NativeConnection({
  initialJobId = "",
}: {
  initialJobId?: string;
}) {
  const [versions, setVersions] = useState<string[]>([]),
    [version, setVersion] = useState(""),
    [directory, setDirectory] = useState(""),
    [jobId, setJobId] = useState(initialJobId);
  const [snapshot, setSnapshot] = useState<JobStatusSnapshot | null>(null),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [notice, setNotice] = useState(""),
    [dataDir, setDataDir] = useState(""),
    [events, setEvents] = useState<string[]>([]),
    [streaming, setStreaming] = useState(false);
  const subscription = useRef<AbortController | null>(null);
  const mounted = useRef(true);
  const currentJob = useRef(initialJobId);
  const readRevision = useRef(0);
  const [cancelling, setCancelling] = useState(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      subscription.current?.abort();
    };
  }, []);
  useEffect(() => {
    void (async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      try {
        setDataDir(await invoke<string>("data_directory"));
      } catch {
        // An older shell does not expose the command; the page still works.
        setDataDir("");
      }
    })();
  }, []);
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  const readStatus = async (id: string) => {
    const revision = ++readRevision.current;
    const actual = await service.status(id);
    if (
      mounted.current &&
      currentJob.current === id &&
      revision === readRevision.current
    )
      setSnapshot(actual);
  };
  const followJob = (id: string) => {
    if (!mounted.current) return;
    setEvents([]);
    subscription.current?.abort();
    const controller = new AbortController();
    subscription.current = controller;
    const isCurrent = () =>
      mounted.current &&
      subscription.current === controller &&
      !controller.signal.aborted &&
      currentJob.current === id;
    const refresh = createStatusRefresh(
      () => readStatus(id),
      (cause) => {
        if (isCurrent()) setError(getErrorMessage(cause));
      },
      controller.signal,
    );
    // Follow the job over the shell channel: progress lines and the
    // one terminal message, never a polling fallback.
    setStreaming(true);
    void (async () => {
      try {
        await service.subscribeJob(
          id,
          (message) => {
            if (!isCurrent()) return;
            setEvents((previous) =>
              appendEventTail(previous, describe(message)),
            );
            if (message.kind !== "finished") refresh.request();
          },
          controller.signal,
        );
      } catch (cause) {
        if (isCurrent()) setError(getErrorMessage(cause));
      } finally {
        refresh.dispose();
        if (isCurrent()) {
          setStreaming(false);
          await readStatus(id).catch((cause) => {
            if (isCurrent()) setError(getErrorMessage(cause));
          });
        }
      }
    })();
  };
  // The parent keys this view by initialJobId, so a new task remounts it and
  // disposes the previous subscription. The id is only a view pointer.
  useEffect(() => {
    if (initialJobId) {
      followJob(initialJobId);
      void readStatus(initialJobId).catch((cause) => {
        if (mounted.current) setError(getErrorMessage(cause));
      });
    }
  }, []);
  return (
    <section className="secondary-page" aria-label="真实安装服务">
      <h1>真实安装服务</h1>
      <p>
        通过桌面壳直接连接 Rust
        应用服务。实例入口位于“游戏实例”；暂停、恢复和资源安装尚不可用。
      </p>
      {error && (
        <p role="alert" className="inline-error">
          {error}
        </p>
      )}
      <div className="dialog-body form-stack">
        <button
          className="button"
          disabled={busy}
          onClick={() =>
            void run(async () => {
              const response = await service.listVersions();
              setVersions(response.versions.map((v) => v.id));
              setNotice(`已读取 ${response.versions.length} 个真实版本`);
            })
          }
        >
          读取版本目录
        </button>
        <label className="field">
          版本 ID
          <input
            aria-label="安装版本 ID"
            list="native-versions"
            value={version}
            onChange={(e) => setVersion(e.target.value)}
          />
        </label>
        <datalist id="native-versions">
          {versions.map((id) => (
            <option key={id} value={id} />
          ))}
        </datalist>
        <label className="field">
          游戏目录
          <input
            aria-label="安装游戏目录"
            value={directory}
            onChange={(e) => setDirectory(e.target.value)}
            placeholder="绝对路径"
          />
        </label>
        <button
          className="button"
          disabled={busy || cancelling || streaming || !version || !directory}
          onClick={() =>
            void run(async () => {
              const result = await service.startInstall({
                version,
                game_dir: directory,
              });
              currentJob.current = result.job_id;
              setJobId(result.job_id);
              setSnapshot(null);
              setEvents([]);
              try {
                await readStatus(result.job_id);
              } catch (cause) {
                setError(getErrorMessage(cause));
              }
              followJob(result.job_id);
            })
          }
        >
          开始真实安装
        </button>
        <label className="field">
          任务 ID
          <input
            aria-label="查询任务 ID"
            value={jobId}
            disabled={streaming || cancelling}
            onChange={(e) => {
              currentJob.current = e.target.value;
              setJobId(e.target.value);
              setSnapshot(null);
              setEvents([]);
            }}
          />
        </label>
        <div className="button-group">
          <button
            className="button"
            disabled={busy || !jobId}
            onClick={() => void run(() => readStatus(jobId))}
          >
            查询真实状态
          </button>
          <button
            className="button"
            disabled={cancelling || !jobId}
            onClick={() => {
              setCancelling(true);
              setError("");
              void (async () => {
                try {
                  const result = await service.cancel(jobId);
                  if (!mounted.current) return;
                  setNotice(
                    result.cancelled
                      ? "取消请求已接收，最终状态以查询结果为准"
                      : "任务未接受取消；以实际任务状态为准",
                  );
                  await readStatus(jobId);
                } catch (cause) {
                  if (mounted.current) setError(getErrorMessage(cause));
                } finally {
                  if (mounted.current) setCancelling(false);
                }
              })();
            }}
          >
            请求取消
          </button>
        </div>
        <div className="button-group">
          <button
            className="button"
            disabled={streaming || !jobId}
            onClick={() => {
              setError("");
              followJob(jobId);
            }}
          >
            重新订阅
          </button>
          <button
            className="button"
            disabled={!streaming}
            onClick={() => {
              subscription.current?.abort();
              setStreaming(false);
              setNotice("仅停止监听，任务仍由后端管理");
            }}
          >
            停止监听
          </button>
        </div>
        {snapshot && (
          <div role="status">
            <p>已取得真实任务状态：{snapshot.job_id}</p>
            <p>状态：{snapshot.state}</p>
            {snapshot.progress && (
              <p>
                已处理：{snapshot.progress.completed} /{" "}
                {snapshot.progress.total ?? "总量未知"}
              </p>
            )}
            {snapshot.error && <p>{snapshot.error.message}</p>}
            {snapshot.reason && <p>结束原因：{snapshot.reason}</p>}
            {snapshot.failed_files && snapshot.failed_files.length > 0 && (
              <ul aria-label="后端记录的失败文件">
                {snapshot.failed_files.map((file, index) => (
                  <li key={index}>
                    {file.path}：{file.message}
                  </li>
                ))}
              </ul>
            )}
            {!!snapshot.failed_files_dropped && (
              <p>另有 {snapshot.failed_files_dropped} 个失败文件未展开。</p>
            )}
          </div>
        )}
        {events.length > 0 && (
          <div role="status" aria-label="任务事件流">
            <p>
              事件流（最近 {EVENT_LIMIT} 条，Channel
              {streaming ? "，进行中" : "，已结束"}）：
            </p>
            <ol>
              {events.map((line, index) => (
                <li key={index}>{line}</li>
              ))}
            </ol>
          </div>
        )}
        {dataDir && <p>数据目录：{dataDir}</p>}
        {notice && <p role="status">{notice}</p>}
        <p>本页仅开放四命令闭环；不执行游戏启动、账号授权或服务端管理。</p>
      </div>
    </section>
  );
}

function describe(message: JobEventDto): string {
  switch (message.kind) {
    case "progress": {
      const event = message.event;
      return String(event.event ?? "progress");
    }
    case "progress_dropped":
      return `丢弃了 ${message.dropped} 条中间进度（有界采样）`;
    case "finished":
      switch (message.outcome.state) {
        case "succeeded":
          return "已提交（succeeded）";
        case "cancelled":
          return "已取消（cancelled）";
        case "failed":
          return `失败：${message.outcome.error.message}`;
      }
  }
}
