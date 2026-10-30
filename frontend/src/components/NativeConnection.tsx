import { useState } from "react";
import {
  TauriGateway,
  nativeTransport,
  type JobStatusSnapshot,
} from "../lib/tauriGateway";
import { getErrorMessage } from "../lib/gateway";
import "../pages/secondary.css";

const service = new TauriGateway(nativeTransport);
export default function NativeConnection() {
  const [versions, setVersions] = useState<string[]>([]),
    [version, setVersion] = useState(""),
    [directory, setDirectory] = useState(""),
    [jobId, setJobId] = useState("");
  const [snapshot, setSnapshot] = useState<JobStatusSnapshot | null>(null),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [notice, setNotice] = useState("");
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
    const actual = await service.status(id);
    setSnapshot(actual);
  };
  return (
    <section className="secondary-page" aria-label="真实安装服务">
      <h1>真实安装服务</h1>
      <p>
        通过桌面壳直接连接 Rust
        应用服务。实例管理、暂停、恢复和资源安装尚不可用。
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
          disabled={busy || !version || !directory}
          onClick={() =>
            void run(async () => {
              const result = await service.startInstall({
                version,
                game_dir: directory,
              });
              setJobId(result.job_id);
              setSnapshot(null);
              await readStatus(result.job_id);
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
            onChange={(e) => {
              setJobId(e.target.value);
              setSnapshot(null);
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
            disabled={busy || !jobId}
            onClick={() =>
              void run(async () => {
                const result = await service.cancel(jobId);
                setNotice(
                  result.cancelled
                    ? "取消请求已接收，最终状态以查询结果为准"
                    : "任务未接受取消，可能已结束",
                );
                await readStatus(jobId);
              })
            }
          >
            请求取消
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
          </div>
        )}
        {notice && <p role="status">{notice}</p>}
        <p>本页仅开放四命令闭环；不执行游戏启动、账号授权或服务端管理。</p>
      </div>
    </section>
  );
}
