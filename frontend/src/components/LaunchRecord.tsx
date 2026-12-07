import ModTrialPanel from "./ModTrialPanel";
import { stageLabels } from "./LaunchProgressPanel";
import { failedCommandScope, type CommandScope } from "../lib/playerJourney";
import { useState, type ReactNode } from "react";
import type {
  InstanceSummary,
  LaunchAttempt,
  SessionReport,
} from "../lib/nativeInstancesGateway";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { getErrorMessage, isDiskSpaceError } from "../lib/gateway";
import { downloadTaskHash } from "../lib/downloadCenter";
import { processStatus } from "../lib/sessionActivity";
import Dialog from "./Dialog";

function time(at: number) {
  return new Date(at).toLocaleString("zh-CN", { hour12: false });
}
function outcome(record: LaunchAttempt, sessions: SessionReport[]) {
  if (record.error) return getErrorMessage(record.error);
  const run = sessions.find(
    (session) => session.session_id === record.session_id,
  );
  if (run?.exit_code != null)
    return run.exit_code === 0
      ? "游戏进程已正常退出。"
      : `游戏进程退出，退出码 ${run.exit_code}。`;
  if (run) {
    const status = processStatus(run);
    if (status === "ended") {
      if (run.state === "terminated") return "游戏进程已终止。";
      if (run.state === "lost") return "监督连接已中断，游戏进程已结束。";
      return "游戏进程已结束，退出结果未记录。";
    }
    if (status === "running")
      return run.state === "lost" ? "监督连接已中断，游戏进程仍在运行。" : "游戏进程正在运行。";
  }
  if (record.session_id) return "已创建游戏进程，当前状态未确认。";
  return "已收到启动请求，还没有记录到游戏进程。";
}

export default function LaunchRecord({
  instance,
  records,
  selected,
  onSelect,
  onRepair,
  settingsSaved,
  launchButton,
  sessions,
}: {
  instance: InstanceSummary;
  records: LaunchAttempt[];
  selected: LaunchAttempt;
  onSelect: (id: string) => void;
  onRepair?: (id: string, command?: CommandScope) => void;
  sessions: SessionReport[];
  settingsSaved: boolean;
  launchButton: ReactNode;
}) {
  const previous = records.find(r => r.started_unix_ms < selected.started_unix_ms && r.environment &&
    sessions.some(s => s.session_id === r.session_id && s.exit_code === 0));
  const changed = previous && selected.environment ? Object.keys(selected.environment)
    .filter(key => previous.environment?.[key] !== undefined && previous.environment[key] !== selected.environment?.[key]) : [];
  const command = failedCommandScope(selected.error?.message);
  const [help, setHelp] = useState<string | null>(null);
  const [notice, setNotice] = useState("");
  const [directoryError, setDirectoryError] = useState("");
  const [other, setOther] = useState("");
  const comparison = records.find(
    (attempt) => attempt.id === other && attempt.id !== selected.id,
  );
  function preview() {
    // Arbitrary native errors may contain user paths or private URLs. Add only known translations.
    let detail = outcome(selected, sessions);
    if (selected.error && detail.includes(selected.error.message))
      detail = "启动时出现错误。";
    setHelp(
      [
        instance.name,
        ...instance.components.map((c) => `${c.id} ${c.version}`),
        time(selected.started_unix_ms),
        detail,
        selected.error?.code,
      ]
        .filter(Boolean)
        .join("\n"),
    );
    setNotice("");
  }
  return (
    <div className="runtime-record">
      <header className="attempt-heading">
        <h3>{selected.error ? "这次启动受阻" : "本次启动记录"}</h3>
        <time>{time(selected.started_unix_ms)}</time>
      </header>
      <p
        role="status"
        className="runtime-conclusion"
        data-error={!!selected.error}
      >
        {outcome(selected, sessions)}
      </p>
      {!!selected.observations?.length && <details>
        <summary>本次启动经过哪些阶段</summary>
        <ol>{selected.observations.map((o, i) => <li key={i}>{stageLabels[o.stage]} · {time(o.at_unix_ms)}</li>)}</ol>
        {selected.error && !selected.session_id && selected.observations.at(-1)?.stage === "running_pre_launch_command" && <p>启动前命令阶段失败，尚未启动游戏 JVM。</p>}
        {previous && <p>与上次正常退出的记录比较：{changed.length ? "有变化的已知条件："+changed.join("、")+"。这并不证明它是故障原因。" : "可比较的已知条件没有变化。"}</p>}
      </details>}
      {settingsSaved && (
        <p className="repair-saved" role="status">
          设置已保存。重试会生成新记录，这次失败记录仍然保留。
        </p>
      )}
      <div className="journey-repair">
        {settingsSaved && launchButton}
        {command && onRepair && (
          <button
            type="button"
            className={"button" + (settingsSaved ? "" : " button-primary")}
            onClick={() => onRepair(selected.id, command)}
          >
            {command === "global" ? "检查全局启动前命令" : "检查实例启动前命令"}
          </button>
        )}
        {!command &&
          selected.error &&
          isDiskSpaceError(selected.error.message) && (
            <button
              type="button"
              className="button"
              onClick={async () => {
                setDirectoryError("");
                try {
                  await nativeVersions.openDirectory(instance.id, "version");
                } catch (error) {
                  setDirectoryError(getErrorMessage(error));
                }
              }}
            >
              打开实例目录
            </button>
          )}
        {!settingsSaved && launchButton}
      </div>
      {directoryError && (
        <p className="inline-error" role="alert">
          {directoryError}
        </p>
      )}
      {selected.error && !selected.session_id && (
        <p>本次没有游戏日志。处理上面的原因后，可以重新启动。</p>
      )}
      {selected.memory_only && (
        <p role="status">记录未能写入磁盘，本次打开启动器期间仍可查看。</p>
      )}
      {selected.java_task_id && (
        <a
          className="text-button"
          href={"#" + downloadTaskHash(selected.java_task_id)}
        >
          查看这次启动的 Java 下载
        </a>
      )}
      <button className="text-button" onClick={preview}>
        准备求助摘要
      </button>
      <details>
        <summary>启动历史与技术细节</summary>
        <label className="field">
          查看哪一次启动
          <select
            value={selected.id}
            onChange={(e) => onSelect(e.target.value)}
          >
            {records.map((r) => (
              <option value={r.id} key={r.id}>
                {time(r.started_unix_ms)} ·{" "}
                {r.error
                  ? "启动受阻"
                  : r.session_id
                    ? "已创建进程"
                    : "已收到请求"}
              </option>
            ))}
          </select>
        </label>
        <p>
          启动编号 <code>{selected.id}</code>
        </p>
        {selected.player_name && (
          <p>本次使用的玩家身份：{selected.player_name}</p>
        )}
        {selected.session_id && (
          <p>
            进程会话 <code>{selected.session_id}</code>
          </p>
        )}
        {records.length > 1 && (
          <label className="field">
            和这份游戏的另一次记录比较
            <select value={other} onChange={(e) => setOther(e.target.value)}>
              <option value="">选择参照记录</option>
              {records
                .filter((r) => r.id !== selected.id)
                .map((r) => (
                  <option key={r.id} value={r.id}>
                    {time(r.started_unix_ms)}
                  </option>
                ))}
            </select>
          </label>
        )}
        {comparison && <p>参照记录 · {outcome(comparison, sessions)}</p>}
      </details>
      <ModTrialPanel instance={instance.id} />
      {help !== null && (
        <Dialog title="准备求助摘要" onClose={() => setHelp(null)}>
          <div className="dialog-body form-stack">
            <label className="field">
              可以删改后再复制
              <textarea
                rows={7}
                value={help}
                onChange={(e) => setHelp(e.target.value)}
              />
            </label>
            {notice && <p role="status">{notice}</p>}
          </div>
          <footer className="dialog-footer">
            <button className="button" onClick={() => setHelp(null)}>
              关闭
            </button>
            <button
              className="button button-primary"
              disabled={!help.trim()}
              onClick={async () => {
                try {
                  await navigator.clipboard.writeText(help);
                  setNotice("摘要已复制。");
                } catch {
                  setNotice("无法访问剪贴板，请选中上方文字手动复制。");
                }
              }}
            >
              复制摘要
            </button>
          </footer>
        </Dialog>
      )}
    </div>
  );
}
