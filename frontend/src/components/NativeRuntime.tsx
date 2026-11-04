import { useEffect, useRef, useState } from "react";
import {
  nativeInstances,
  type InstanceSummary,
  type SessionReport,
} from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import { useNativeAccounts } from "../lib/nativeAccountStore";

/** The service owns the process. This component owns only its visible observer. */
export default function NativeRuntime({
  instance,
}: {
  instance: InstanceSummary;
}) {
  const accounts = useNativeAccounts();
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  const [sessions, setSessions] = useState<SessionReport[]>([]);
  const [launching, setLaunching] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState("");
  const [log, setLog] = useState("");
  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observe = async () => {
      try {
        const result = await nativeInstances.sessions(instance.id);
        if (!active) return;
        setSessions(result.sessions);
        if (result.issues?.length)
          setError(result.issues.map((i) => i.message).join("；"));
        if (
          result.sessions.some(
            (s) => s.state === "started" || s.process_alive === true,
          )
        )
          timer = setTimeout(() => void observe(), 1500);
      } catch (cause) {
        if (active) setError(getErrorMessage(cause));
      }
    };
    void observe();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [instance.id, refresh]);
  const running = sessions.some(
    (s) => s.state === "started" || s.process_alive === true,
  );
  const accountUnavailable = accounts.loading || accounts.refreshing || Boolean(accounts.error);
  const launch = async (offline = false) => {
    setLaunching(true);
    setError("");
    setLog("");
    try {
      if (!offline && accountUnavailable)
        throw new Error("账号状态尚未确认，请稍后重试。");
      await nativeInstances.launch(
        instance.id,
        offline ? undefined : accounts.selectedAccountId || undefined,
      );
    } catch (cause) {
      if (active.current) setError(getErrorMessage(cause));
    } finally {
      if (!active.current) return;
      setLaunching(false);
      setRefresh((v) => v + 1);
    }
  };
  const labels: Record<SessionReport["state"], string> = {
    started: "进程已启动",
    exited: "已退出",
    terminated: "已终止",
    lost: "已失去监督连接",
  };
  return (
    <section aria-label="游戏运行">
      <h3>运行游戏</h3>
      <div className="button-group">
        <button
          className="button"
          disabled={!instance.installed || launching || running || accountUnavailable}
          onClick={() => void launch()}
        >
          {launching
            ? "正在检查 Java 与启动参数…"
            : running
              ? "游戏进程仍在运行"
              : "启动游戏"}
        </button>
        {accounts.error && (
          <button
            className="button"
            disabled={!instance.installed || launching || running}
            onClick={() => void launch(true)}
          >
            使用实例离线身份启动
          </button>
        )}
        <button
          className="button"
          disabled={launching}
          onClick={() => {
            setError("");
            setRefresh((v) => v + 1);
          }}
        >
          刷新运行状态
        </button>
        <button
          className="button"
          onClick={() =>
            void nativeInstances
              .log(instance.id)
              .then((value) => {
                if (active.current) setLog(value);
              })
              .catch((e) => {
                if (active.current) setError(getErrorMessage(e));
              })
          }
        >
          读取最近日志
        </button>
      </div>
      {!instance.installed && <p>请先安装或校验此实例。</p>}
      <p className="secondary-intro">
        {accounts.error
          ? "账号状态不可用，正版启动已暂停；可重试账号读取，也可明确使用实例离线身份。"
          : accounts.loading || accounts.refreshing
            ? "正在确认启动身份…"
            : accounts.selectedAccount
              ? `启动身份：${accounts.selectedAccount.player_name} · 微软正版。`
              : "离线内部验证。"}
        进程启动不代表已进入游戏；请在游戏中正常退出。关闭启动器不会默认终止游戏。
      </p>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <div role="status" aria-live="polite">
        {sessions.slice(0, 4).map((s) => (
          <p key={s.session_id}>
            {labels[s.state]} · PID {s.pid}
            {s.exit_code !== undefined ? ` · 退出码 ${s.exit_code}` : ""}
            {s.state === "lost"
              ? ` · 进程${s.process_alive === true ? "仍在运行" : s.process_alive === false ? "已结束" : "状态未知"}`
              : ""}
          </p>
        ))}
      </div>
      {log && (
        <details open>
          <summary>最近会话日志（最多 32 KiB）</summary>
          <pre
            tabIndex={0}
            style={{
              maxHeight: 280,
              overflow: "auto",
              whiteSpace: "pre-wrap",
              overflowWrap: "anywhere",
            }}
          >
            {log}
          </pre>
        </details>
      )}
    </section>
  );
}
