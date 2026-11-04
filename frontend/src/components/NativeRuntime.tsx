import { useEffect, useRef, useState } from "react";
import { Play, Wrench } from "lucide-react";
import {
  nativeInstances,
  type InstanceSummary,
  type SessionReport,
} from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import { useNativeAccounts } from "../lib/nativeAccountStore";

export default function NativeRuntime({
  instance,
  compact = false,
  onInstall,
}: {
  instance: InstanceSummary;
  compact?: boolean;
  onInstall?: () => void;
}) {
  const accounts = useNativeAccounts();
  const active = useRef(true);
  const [sessions, setSessions] = useState<SessionReport[]>([]);
  const [launching, setLaunching] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState("");
  const [log, setLog] = useState("");
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observe = async () => {
      try {
        const result = await nativeInstances.sessions(instance.id);
        if (!current) return;
        setSessions(result.sessions);
        if (result.issues?.length)
          setError(result.issues.map((issue) => issue.message).join("；"));
        if (
          result.sessions.some(
            (session) =>
              session.state === "started" || session.process_alive === true,
          )
        )
          timer = setTimeout(() => void observe(), 1500);
      } catch (cause) {
        if (current) setError(getErrorMessage(cause));
      }
    };
    void observe();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [instance.id, refresh]);
  const running = sessions.some(
    (session) => session.state === "started" || session.process_alive === true,
  );
  const accountUnavailable =
    accounts.loading || accounts.refreshing || Boolean(accounts.error);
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
      setRefresh((value) => value + 1);
    }
  };
  const labels: Record<SessionReport["state"], string> = {
    started: "进程已启动",
    exited: "已退出",
    terminated: "已终止",
    lost: "已失去监督连接",
  };
  const identity = accounts.error
    ? "账号状态不可用，正版启动已暂停；可明确使用实例离线身份"
    : accounts.loading || accounts.refreshing
      ? "正在确认启动身份…"
      : accounts.selectedAccount
        ? `启动身份：${accounts.selectedAccount.player_name} · 微软正版`
        : `启动身份：${instance.identity.name} · 实例离线身份`;
  return (
    <section
      className={compact ? "native-runtime-compact" : "native-runtime"}
      aria-label={`运行 ${instance.name}`}
    >
      {!compact && <h3>运行游戏</h3>}
      <div className="button-group">
        {instance.installed ? (
          <button
            data-action="launch"
            className="button button-primary"
            disabled={launching || running || accountUnavailable}
            onClick={() => void launch()}
          >
            <Play size={16} />{" "}
            {launching
              ? "正在准备启动…"
              : running
                ? "游戏正在运行"
                : "启动游戏"}
          </button>
        ) : (
          <button
            className="button button-primary"
            disabled={!onInstall || launching}
            onClick={onInstall}
          >
            <Wrench size={16} /> 安装 / 校验实例
          </button>
        )}
        {accounts.error && instance.installed && (
          <button
            className="button"
            disabled={launching || running}
            onClick={() => void launch(true)}
          >
            使用实例离线身份启动
          </button>
        )}
        {!compact && (
          <>
            <button
              className="button"
              disabled={launching}
              onClick={() => {
                setError("");
                setRefresh((value) => value + 1);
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
                  .catch((cause) => {
                    if (active.current) setError(getErrorMessage(cause));
                  })
              }
            >
              读取最近日志
            </button>
          </>
        )}
      </div>
      <p className="secondary-intro">{identity}。进程启动不代表已进入游戏。</p>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {!compact && (
        <div role="status" aria-live="polite">
          {sessions.slice(0, 4).map((session) => (
            <p key={session.session_id}>
              {labels[session.state]} · PID {session.pid}
              {session.exit_code !== undefined
                ? ` · 退出码 ${session.exit_code}`
                : ""}
              {session.state === "lost"
                ? ` · 进程${session.process_alive === true ? "仍在运行" : session.process_alive === false ? "已结束" : "状态未知"}`
                : ""}
            </p>
          ))}
        </div>
      )}
      {log && (
        <details open>
          <summary>最近会话日志（最多 32 KiB）</summary>
          <pre className="native-log" tabIndex={0}>
            {log}
          </pre>
        </details>
      )}
    </section>
  );
}
