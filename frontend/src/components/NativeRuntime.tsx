import { useEffect, useRef, useState } from "react";
import { Play, Wrench } from "lucide-react";
import {
  nativeInstances,
  type InstanceSummary,
  type SessionReport,
} from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import {
  nativeJava,
  type InstanceJavaStatus,
  type JavaRuntime,
} from "../lib/nativeJavaGateway";
import Dialog from "./Dialog";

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
  const [missingJava, setMissingJava] = useState<{
    instanceId: string;
    status: InstanceJavaStatus | undefined;
    runtimes: JavaRuntime[];
    message: string;
  } | null>(null);
  const [forcePath, setForcePath] = useState("");
  const pendingJava =
    missingJava?.instanceId === instance.id ? missingJava : null;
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
          setError(
            result.issues.map((issue) => getErrorMessage(issue)).join(" "),
          );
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
  const launch = async (
    java?: { downloadJava: true } | { forceJava: string },
  ) => {
    setLaunching(true);
    setError("");
    setLog("");
    setMissingJava(null);
    try {
      if (accountUnavailable) throw new Error("账号状态尚未确认，请稍后重试。");
      await nativeInstances.launch(
        instance.id,
        accounts.selectedAccountId || undefined,
        java,
      );
    } catch (cause) {
      if (!active.current) return;
      if (
        !java &&
        typeof cause === "object" &&
        cause !== null &&
        "code" in cause &&
        cause.code === "java_not_found"
      ) {
        try {
          const [{ runtimes }, statuses] = await Promise.all([
            nativeJava.list(),
            nativeJava.instanceStatuses(instance.id),
          ]);
          const available = runtimes.filter(
            (runtime) =>
              runtime.available &&
              runtime.architecture &&
              !runtime.early_access,
          );
          if (active.current) {
            setForcePath("");
            setMissingJava({
              instanceId: instance.id,
              runtimes: available,
              status: statuses[0],
              message: getErrorMessage(cause),
            });
          }
        } catch (loadError) {
          if (active.current) setError(getErrorMessage(loadError));
        }
      } else {
        setError(getErrorMessage(cause));
      }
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
    ? "账号状态不可用，请刷新账号状态后再启动"
    : accounts.loading || accounts.refreshing
      ? "正在读取启动器账号…"
      : accounts.selectedAccount
        ? `启动器默认账号：${accounts.selectedAccount.player_name} · 单版本登录优先`
        : `启动器默认身份：${instance.identity.name} · 单版本登录优先`;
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
      <p className="secondary-intro">{identity}</p>
      {launching && (
        <p className="secondary-intro" role="status">
          正在检查启动身份、Java 和版本文件，准备打开游戏。
        </p>
      )}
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
      {pendingJava && (
        <Dialog
          title="缺少适合此游戏的 Java"
          onClose={() => setMissingJava(null)}
        >
          <div className="dialog-body">
            <p>
              <strong>{instance.name}</strong>
              {pendingJava.status?.compatible_majors.length
                ? " 需要 Java " +
                  pendingJava.status.compatible_majors.join(" / ") +
                  "。"
                : " 缺少适用的 Java。"}
            </p>
            {pendingJava.status?.configured_path && (
              <p className="java-runtime-path">
                当前设置：{pendingJava.status.configured_path}
              </p>
            )}
            {!pendingJava.status?.recommended_major && (
              <p>{pendingJava.message}</p>
            )}
            {pendingJava.runtimes.length > 0 ? (
              <label className="java-force-select">
                尝试用本机 Java 启动
                <select
                  value={forcePath}
                  onChange={(event) => setForcePath(event.target.value)}
                >
                  <option value="">选择 Java</option>
                  {pendingJava.runtimes.map((runtime) => (
                    <option key={runtime.path} value={runtime.path}>
                      Java {runtime.version} · {runtime.path}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p>本机没有可供尝试的 Java。</p>
            )}
          </div>
          <footer className="dialog-actions">
            <button className="button" onClick={() => setMissingJava(null)}>
              取消
            </button>
            <button
              className="button"
              disabled={!forcePath}
              onClick={() => void launch({ forceJava: forcePath })}
            >
              仍然启动
            </button>
            <button
              className="button button-primary"
              disabled={!pendingJava.status?.recommended_major}
              onClick={() => void launch({ downloadJava: true })}
            >
              下载并启动
            </button>
          </footer>
        </Dialog>
      )}
    </section>
  );
}
