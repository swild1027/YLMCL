import { useState } from "react";
import {
  Archive,
  Clipboard,
  FileText,
  FolderOpen,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { getErrorMessage } from "../lib/gateway";
import { gateway } from "../lib/runtimeGateway";
import { useLauncher } from "../lib/store";
import "./tools.css";

interface BackupEntry {
  id: string;
  name: string;
  path: string;
  createdAt?: string;
}
const demoBackup: BackupEntry = {
  id: "demo-backup",
  name: "生存世界 · 示例备份",
  path: "<workspace>-demo\\backups\\survival-demo.zip",
};
const demoTrash: BackupEntry = {
  id: "demo-trash",
  name: "旧世界 · 示例回收站实例",
  path: "<workspace>-demo\\trash\\old-world",
};
const demoLog =
  "[示例日志 · 非本机文件]\n[12:00:00] [main/INFO]: Preparing Minecraft instance\n[12:00:01] [main/INFO]: Checking Java runtime\n[12:00:02] [main/INFO]: This is a frontend interaction preview.";

export default function Tools({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const { instances } = useLauncher();
  const [tab, setTab] = useState<"backups" | "logs">("backups");
  const [target, setTarget] = useState(instances[0]?.id ?? "");
  const [backupPath, setBackupPath] = useState("");
  const [logText, setLogText] = useState("");
  const [backups, setBackups] = useState<BackupEntry[]>([]);
  const [trash, setTrash] = useState<BackupEntry[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [report, setReport] = useState("");
  const [logs, setLogs] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");

  async function perform(
    operation: string,
    input: Record<string, unknown> = {},
  ) {
    setBusy(operation);
    setError("");
    try {
      const result = await gateway.runOperation(operation, input);
      if (operation === "list_backups") {
        setBackups((previous) => (previous.length ? previous : [demoBackup]));
        setLoaded(true);
      } else if (operation === "create_backup") {
        const name =
          instances.find((item) => item.id === target)?.name ?? "演示实例";
        setBackups((previous) => [
          {
            id: `demo-${Date.now()}`,
            name: `${name} · 模拟备份`,
            path: `<workspace>-demo\\backups\\backup-${previous.length + 1}.zip`,
          },
          ...previous,
        ]);
        setLoaded(true);
      } else if (operation === "list_trash") setTrash([demoTrash]);
      else if (operation === "restore_trash")
        setTrash((previous) => previous.filter((item) => item.id !== input.id));
      else if (operation === "list_logs") setLogs(demoLog);
      else if (operation === "diagnose")
        setReport(
          `模拟诊断报告\n\n输入长度：${logText.length.toLocaleString()} 字符\n当前实例：${instances.find((item) => item.id === target)?.name ?? "未指定"}\n\n这是诊断结果的展示样例。当前未执行真实错误分析，也未上传日志。接入诊断服务后，此处将显示匹配到的错误、原因和修复建议。`,
        );
      notify(result.message);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  async function copyReport() {
    try {
      await navigator.clipboard.writeText(report);
      notify("已复制诊断报告。");
    } catch {
      setError("无法访问剪贴板，请手动选择并复制报告。");
    }
  }

  return (
    <div className="tools-page">
      <header className="page-header">
        <div>
          <p className="eyebrow">实用工具</p>
          <h1>照顾好你的世界</h1>
          <p>备份、恢复与问题诊断，集中在一处。</p>
        </div>
      </header>
      <div
        className="tools-tabs"
        role="tablist"
        aria-label="工具分类"
        onKeyDown={(event) => {
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key))
            return;
          event.preventDefault();
          const next =
            event.key === "Home"
              ? "backups"
              : event.key === "End"
                ? "logs"
                : tab === "backups"
                  ? "logs"
                  : "backups";
          setTab(next);
          document.getElementById(`${next}-tab`)?.focus();
        }}
      >
        <button
          id="backups-tab"
          role="tab"
          aria-controls="backups-panel"
          aria-selected={tab === "backups"}
          tabIndex={tab === "backups" ? 0 : -1}
          onClick={() => setTab("backups")}
        >
          <Archive size={16} />
          备份与回收站
        </button>
        <button
          id="logs-tab"
          role="tab"
          aria-controls="logs-panel"
          aria-selected={tab === "logs"}
          tabIndex={tab === "logs" ? 0 : -1}
          onClick={() => setTab("logs")}
        >
          <FileText size={16} />
          日志与诊断
        </button>
      </div>
      <div className="tools-notice">
        <ShieldCheck size={17} />
        <span>
          演示环境 ·
          备份、回收站和日志均为示例，操作仅更新当前页面，不读写游戏文件。
        </span>
      </div>
      {error && (
        <div className="tools-error" role="alert">
          <span>{error}</span>
          <button
            className="icon-button"
            aria-label="关闭错误提示"
            onClick={() => setError("")}
          >
            ×
          </button>
        </div>
      )}
      <div className="tools-instance-picker">
        <label htmlFor="tools-instance">当前实例</label>
        <select
          id="tools-instance"
          className="field"
          value={target}
          onChange={(event) => setTarget(event.target.value)}
        >
          <option value="">选择实例</option>
          {instances.map((instance) => (
            <option key={instance.id} value={instance.id}>
              {instance.name} · {instance.version}
            </option>
          ))}
        </select>
      </div>
      {tab === "backups" ? (
        <div
          id="backups-panel"
          role="tabpanel"
          aria-labelledby="backups-tab"
          className="tools-stack page-enter"
        >
          <section className="tools-panel">
            <div className="tools-panel-heading">
              <div>
                <h2>实例备份</h2>
                <p>体验实例备份与恢复的完整操作流程。</p>
              </div>
              <button
                className="button"
                disabled={busy !== null || !target}
                onClick={() =>
                  void perform("create_backup", { instanceId: target })
                }
              >
                <Archive size={16} />
                创建备份
              </button>
            </div>
            <div className="tools-list-controls">
              <span>
                {loaded ? `${backups.length} 个备份` : "备份列表尚未读取"}
              </span>
              <button
                className="button button-quiet"
                disabled={busy !== null}
                onClick={() => void perform("list_backups")}
              >
                <RefreshCw size={15} />
                刷新列表
              </button>
            </div>
            {backups.length ? (
              <div className="backup-list">
                {backups.map((backup) => (
                  <div className="backup-row" key={backup.id}>
                    <Archive size={18} />
                    <div>
                      <strong>{backup.name}</strong>
                      <code>{backup.path}</code>
                    </div>
                    <button
                      className="button"
                      disabled={busy !== null}
                      onClick={() => setBackupPath(backup.path)}
                    >
                      选择恢复
                    </button>
                  </div>
                ))}
              </div>
            ) : (
              <div className="tools-empty compact">
                <Archive size={28} />
                <p>
                  {loaded
                    ? "还没有备份，选择一个实例创建第一份。"
                    : "点击「刷新列表」查看示例备份，或创建一份模拟备份。"}
                </p>
              </div>
            )}
            <div className="tools-field-group">
              <label htmlFor="backup-path">从备份文件恢复</label>
              <div className="tools-inline-field">
                <input
                  id="backup-path"
                  className="field"
                  value={backupPath}
                  onChange={(event) => setBackupPath(event.target.value)}
                  placeholder="输入备份文件的完整路径"
                  spellCheck={false}
                />
                <button
                  className="button"
                  disabled={busy !== null || !backupPath.trim()}
                  onClick={() =>
                    void perform("restore_backup", { path: backupPath.trim() })
                  }
                >
                  模拟恢复
                </button>
              </div>
              <p>此处仅模拟恢复流程，不会检查或覆盖任何文件。</p>
            </div>
          </section>
          <section className="tools-panel">
            <div className="tools-panel-heading">
              <div>
                <h2>回收站</h2>
                <p>找回移入回收站的游戏实例。</p>
              </div>
              <button
                className="button"
                disabled={busy !== null}
                onClick={() => void perform("list_trash")}
              >
                <RefreshCw size={15} />
                读取回收站
              </button>
            </div>
            {trash.length ? (
              <div className="backup-list">
                {trash.map((entry) => (
                  <div className="backup-row" key={entry.id}>
                    <Trash2 size={18} />
                    <div>
                      <strong>{entry.name}</strong>
                      <code>{entry.path}</code>
                    </div>
                    <button
                      className="button"
                      disabled={busy !== null}
                      onClick={() =>
                        void perform("restore_trash", { id: entry.id })
                      }
                    >
                      恢复实例
                    </button>
                  </div>
                ))}
              </div>
            ) : (
              <div className="tools-empty compact">
                <Trash2 size={26} />
                <p>点击「读取回收站」查看示例实例。</p>
              </div>
            )}
            <div className="tools-panel-footer">
              <button
                className="button button-quiet"
                disabled={busy !== null}
                onClick={() => void perform("open_folder", { kind: "backups" })}
              >
                <FolderOpen size={15} />
                备份文件夹
              </button>
              <button
                className="button button-quiet"
                disabled={busy !== null}
                onClick={() => void perform("open_folder", { kind: "trash" })}
              >
                回收站文件夹
              </button>
            </div>
          </section>
        </div>
      ) : (
        <div
          id="logs-panel"
          role="tabpanel"
          aria-labelledby="logs-tab"
          className="tools-stack page-enter"
        >
          <section className="tools-panel">
            <div className="tools-panel-heading">
              <div>
                <h2>运行日志</h2>
                <p>按实例查看游戏输出与启动记录。</p>
              </div>
              <button
                className="button"
                disabled={busy !== null || !target}
                onClick={() =>
                  void perform("list_logs", { instanceId: target })
                }
              >
                <FileText size={16} />
                读取实例日志
              </button>
            </div>
            {logs ? (
              <pre className="tools-sample-log">{logs}</pre>
            ) : (
              <div className="tools-empty compact">
                <FileText size={28} />
                <p>点击「读取实例日志」查看日志示例。</p>
              </div>
            )}
            <div className="tools-panel-footer">
              <span>不自动扫描或持续读取日志。</span>
              <button
                className="button"
                disabled={busy !== null}
                onClick={() =>
                  void perform("open_folder", {
                    kind: "logs",
                    instanceId: target || undefined,
                  })
                }
              >
                <FolderOpen size={16} />
                打开日志文件夹
              </button>
            </div>
          </section>
          <section className="tools-panel">
            <div className="tools-panel-heading">
              <div>
                <h2>崩溃诊断</h2>
                <p>粘贴日志片段，保留原始错误信息以便分析。</p>
              </div>
            </div>
            <div className="tools-field-group">
              <label htmlFor="diagnostic-log">游戏日志或崩溃报告</label>
              <textarea
                id="diagnostic-log"
                className="field tools-log-input"
                value={logText}
                onChange={(event) => setLogText(event.target.value)}
                placeholder="粘贴 latest.log 或 crash-report 内容…"
                maxLength={200000}
                spellCheck={false}
              />
              <div className="tools-actions">
                <button
                  className="button button-quiet"
                  onClick={() => setLogText(demoLog)}
                >
                  填入示例
                </button>
                <span>{logText.length.toLocaleString()} / 200,000 字符</span>
                <button
                  className="button"
                  disabled={busy !== null || !logText.trim()}
                  onClick={() =>
                    void perform("diagnose", {
                      instanceId: target || undefined,
                      logText,
                    })
                  }
                >
                  <ShieldCheck size={16} />
                  {busy === "diagnose" ? "正在分析…" : "分析日志"}
                </button>
              </div>
            </div>
            {report && (
              <div className="tools-report">
                <div className="tools-panel-heading">
                  <h3>诊断结果</h3>
                  <button className="button" onClick={() => void copyReport()}>
                    <Clipboard size={15} />
                    复制报告
                  </button>
                </div>
                <pre>{report}</pre>
              </div>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
