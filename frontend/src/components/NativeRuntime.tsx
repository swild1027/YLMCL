import { useEffect, useRef, useState } from "react";
import { nativeInstanceStore } from "../lib/nativeInstanceStore";
import { actionHint } from "../lib/actionHints";
import { Clipboard, Play, RefreshCw, Terminal, Wrench } from "lucide-react";
import {
  nativeInstances,
  type InstanceSummary,
  type SessionReport,
  type LaunchAttempt,
} from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import {
  displayJavaPath,
  nativeJava,
  type InstanceJavaStatus,
  type JavaRuntime,
} from "../lib/nativeJavaGateway";
import { nativeVersions, type VersionLogin } from "../lib/nativeVersionsGateway";
import Dialog from "./Dialog";
import LaunchRecord from "./LaunchRecord";
import LaunchProgressPanel from "./LaunchProgressPanel";
import { beginLaunchProgress, clearLaunchProgress, launchStagePending, updateLaunchProgress, useLaunchProgress } from "../lib/launchProgress";
import { launchWindowOptions } from "../lib/launchWindowPreference";
import { processStatus, sessionActivity } from "../lib/sessionActivity";

export default function NativeRuntime({
  instance,
  compact = false,
  onInspectAttempt,
  onRepair,
  initialAttempt = "",
  savedAttempt = "",
  instanceLogin,
  autoStart = false,
  onInstall,
  onViewDiagnostics,
}: {
  instance: InstanceSummary;
  compact?: boolean;
  initialAttempt?: string;
  savedAttempt?: string;
  onInspectAttempt?:(attempt:string)=>void;
  onRepair?:(attempt:string,command?:import("../lib/playerJourney").CommandScope)=>void;
  instanceLogin?: VersionLogin | "loading" | "unknown";
  autoStart?: boolean;
  onInstall?: () => void;
  onViewDiagnostics?: (attempt?: string) => void;
}) {
  const accounts = useNativeAccounts();
  const [readLogin, setLogin] = useState<VersionLogin | "unknown" | "loading">("loading");
  useEffect(() => {
    if (instanceLogin !== undefined) return;
    let live = true;
    setLogin("loading");
    void nativeVersions.getSettings(instance.id).then(
      value => { if (live) setLogin(value.settings.login ?? "inherit"); },
      () => { if (live) setLogin("unknown"); },
    );
    return () => { live = false; };
  }, [instance.id, instance.updated_unix_ms, instanceLogin]);
  const login = instanceLogin ?? readLogin;
  const active = useRef(true);
  const [snapshot, setSnapshot] = useState<{
    instance: string;
    sessions: SessionReport[];
    confirmed: boolean;
    notice: string;
  }>();
  const currentSnapshot = snapshot?.instance === instance.id ? snapshot : undefined;
  const sessions = currentSnapshot?.sessions ?? [];
  const sessionNotice = currentSnapshot?.notice ?? "";
  const [records, setRecords] = useState<LaunchAttempt[]>([]);
  const [recordError, setRecordError] = useState("");
  const [viewId, setViewId] = useState(initialAttempt);
  const clickId = useRef("");
  const autoStarted = useRef(false);
  const logRead = useRef(0);
  useEffect(()=>{
    logRead.current++;
    setViewId(initialAttempt);
    setLog(null);
    setLogMessage("");
  },[initialAttempt]);
  const record = viewId ? records.find((r) => r.id === viewId) : records[0];
  const [launching, setLaunching] = useState(false);
  const [preparingJava, setPreparingJava] = useState(false);
  const progress = useLaunchProgress((state) => state[instance.id]);
  const stage = progress?.stage;
  const sessionEnded = (id?: string) => !!id && sessions.some((s) => s.session_id === id && processStatus(s) === "ended");
  const launchSettled = sessionEnded(progress?.sessionId);
  const launchPending = launchStagePending(stage) && !launchSettled;
  const exitedBeforeWindow = stage === "exited_before_window";
  const [refresh, setRefresh] = useState(0);
  const [error, setError] = useState("");
  const [checkingSessions, setCheckingSessions] = useState(true);
  const [log, setLog] = useState<string | null>(null);
  const [readingLog, setReadingLog] = useState(false);
  const [logMessage, setLogMessage] = useState("");
  const logView = useRef<HTMLPreElement>(null);
  const [missingJava, setMissingJava] = useState<{
    instanceId: string;
    attemptId?: string;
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
    let inflight = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const visible = () => document.visibilityState !== "hidden";
    setCheckingSessions(true);
    const observe = async () => {
      if (!current || inflight || !visible()) return;
      inflight = true;
      let again = 0;
      try {
        const result = await nativeInstances.sessions(instance.id);
        if (!current) return;
        setSnapshot({
          instance: instance.id,
          sessions: result.sessions,
          confirmed: !result.issues?.length,
          notice: (result.issues ?? []).map((issue) => getErrorMessage(issue)).join(" "),
        });
        if (result.issues?.length) again = 3000;
        else if (sessionActivity(result.sessions) !== "ended") again = 1500;
      } catch (cause) {
        if (current) {
          setSnapshot({ instance: instance.id, sessions: [], confirmed: false, notice: getErrorMessage(cause) });
          again = 3000;
        }
      } finally {
        inflight = false;
        if (current) {
          setCheckingSessions(false);
          if (again && visible()) timer = setTimeout(observe, again);
        }
      }
    };
    const wake = () => { clearTimeout(timer); void observe(); };
    wake();
    window.addEventListener("focus", wake);
    document.addEventListener("visibilitychange", wake);
    return () => {
      current = false;
      clearTimeout(timer);
      window.removeEventListener("focus", wake);
      document.removeEventListener("visibilitychange", wake);
    };
  }, [instance.id, refresh, exitedBeforeWindow]);
  useEffect(() => {
    if (compact) return;
    let current = true;
    void nativeInstances.attempts(instance.id).then((rows) => {
      if (current) { setRecords(rows); setRecordError(""); }
    }, (cause) => { if (current) setRecordError(getErrorMessage(cause)); });
    return () => { current = false; };
  }, [compact, instance.id, refresh, exitedBeforeWindow]);
  const activity = sessionActivity(sessions);
  const running = activity === "running";
  const unconfirmed = !running && (activity === "unknown" || !currentSnapshot?.confirmed);
  const accountUnavailable =
    accounts.loading || accounts.refreshing || Boolean(accounts.error);
  const launch = async (
    java?: { downloadJava: true } | { forceJava: string },
  ) => {
    const current = useLaunchProgress.getState()[instance.id];
    if (launchStagePending(current?.stage) && !sessionEnded(current?.sessionId)) return;
    const downloadingJava = Boolean(java && "downloadJava" in java);
    const continuation = java ? pendingJava?.attemptId : undefined;
    const attemptId = continuation ?? crypto.randomUUID();
    clickId.current = attemptId;
    logRead.current++;
    if (!compact) {setViewId(attemptId);onInspectAttempt?.(attemptId);}
    setLaunching(true);
    beginLaunchProgress(instance.id, attemptId);
    setPreparingJava(downloadingJava);
    setError("");
    setLog(null);
    setLogMessage("");
    if (!java) setMissingJava(null);
    try {
      if (accountUnavailable) throw new Error("账号状态尚未确认，请稍后重试。");
      const report = await nativeInstances.launch(
        instance.id,
        accounts.selectedAccountId || undefined,
        java,
        {
          attemptId,
          resumeMissingJava: Boolean(continuation),
          ...launchWindowOptions(),
          onProgress: (next) => {
            if (next === "window_ready" && useLaunchProgress.getState()[instance.id]?.attemptId === attemptId)
              nativeInstanceStore.preview(instance.id);
            updateLaunchProgress(instance.id, attemptId, next);
          },
        },
      );
      if (report?.session_id) updateLaunchProgress(instance.id, attemptId, undefined, report.session_id);
      if (report?.state !== "process_started" && launchStagePending(useLaunchProgress.getState()[instance.id]?.stage)) {
        clearLaunchProgress(instance.id, attemptId);
      }
      if (active.current) setMissingJava(null);
    } catch (cause) {
      clearLaunchProgress(instance.id, attemptId);
      if (!active.current) {
        if (downloadingJava) {
          window.dispatchEvent(new CustomEvent("native-download-error", {
            detail: getErrorMessage(cause),
          }));
        }
        return;
      }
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
              attemptId,
              runtimes: available,
              status: statuses[0],
              message: getErrorMessage(cause),
            });
          }
        } catch (loadError) {
          if (active.current) setError(getErrorMessage(loadError));
        }
      } else {
        if (java) setMissingJava((old) => old && { ...old, attemptId: undefined });
        setError(getErrorMessage(cause));
      }
    } finally {
      if (active.current) {
        setLaunching(false);
        setPreparingJava(false);
        setRefresh((value) => value + 1);
      }
    }
  };
  useEffect(() => {
    if (autoStart && !autoStarted.current && !checkingSessions && !accountUnavailable && instance.installed && !running && !unconfirmed && !launchPending) {
      autoStarted.current = true;
      void launch();
    }
  }, [autoStart, checkingSessions, accountUnavailable, instance.installed, running, unconfirmed, launchPending]);
  const labels: Record<SessionReport["state"], string> = {
    started: "进程已启动",
    exited: "已退出",
    terminated: "已终止",
    lost: "已失去监督连接",
  };
  const online = typeof login === "object" && login.online.account_id
    ? accounts.accounts.find(account => account.account_id === login.online.account_id)
    : accounts.selectedAccount;
  function launchIdentityLabel() {
    if (accounts.error) return "账号状态不可用，请刷新账号状态后再启动";
    if (accounts.loading || accounts.refreshing) return "正在读取启动器账号…";
    if (login === "loading") return compact ? "正在确认启动身份…" : `启动器默认${accounts.selectedAccount ? "账号" : "身份"}：${accounts.selectedAccount?.player_name ?? instance.identity.name} · 单版本登录优先`;
    if (login === "unknown") return "暂未确认此实例的启动身份";
    if (login === "offline") return "本次使用：" + instance.identity.name + " · 实例离线身份";
    if (online?.account_id.startsWith("offline-")) return typeof login === "object" ? "此实例需要在线账号，请检查账号设置" : "本次使用：" + online.player_name + " · 离线身份";
    if (online) return "本次使用：" + online.player_name + (online.needs_reauth ? " · 需重新登录" : "");
    if (typeof login === "object") return "此实例需要在线账号，请检查账号设置";
    return "本次使用：" + instance.identity.name + " · 离线";
  }
  const identity = launchIdentityLabel();
  const lastExitFailed = !running && sessions[0]?.exit_code != null &&
    sessions[0].exit_code !== 0;
  async function readLog() {
    const pendingRead = ++logRead.current;
    setReadingLog(true);
    setLogMessage("");
    try {
      const sessionId = record?.session_id ?? (!viewId && !record ? sessions[0]?.session_id : undefined);
      if (!sessionId) { setLog(""); return; }
      const value = await nativeInstances.log(instance.id, sessionId);
      if (active.current && pendingRead === logRead.current) setLog(value);
    } catch (cause) {
      if (active.current && pendingRead === logRead.current) setLogMessage(getErrorMessage(cause));
    } finally {
      if (active.current) setReadingLog(false);
    }
  }
  async function copyLog() {
    if (!log) return;
    try {
      await navigator.clipboard.writeText(log);
      if (active.current) setLogMessage("已复制当前日志。");
    } catch {
      if (active.current) setLogMessage("无法访问剪贴板。可选中日志后手动复制。");
    }
  }
  useEffect(() => {
    if (logView.current) logView.current.scrollTop = logView.current.scrollHeight;
  }, [log]);

  const failedRecord = !compact && !!record && (!!record.error || sessions.some(
    s => s.session_id === record.session_id && s.exit_code != null && s.exit_code !== 0,
  ));
  const settingsSaved = !!record && record.id === savedAttempt;
  const launchButton = instance.installed ? (
          <button
            data-action="launch"
            className={"button" + (!compact && !settingsSaved ? "" : " button-primary")}
            disabled={launching || launchPending || running || unconfirmed || accountUnavailable}
            onClick={() => void launch()}
          >
            <Play size={16} />{" "}
            {launching || launchPending
              ? "正在准备启动…"
              : running
                ? "游戏正在运行"
                : unconfirmed ? (checkingSessions ? "正在核对运行状态…" : "进程状态未确认")
                : failedRecord ? "重试此实例" : "启动游戏"}
          </button>
        ) : onInstall ? (
          <button
            className={"button" + (!compact && !settingsSaved ? "" : " button-primary")}
            disabled={!onInstall || launching}
            onClick={onInstall}
            {...actionHint("先准备这个实例需要的游戏文件，再启动。它检查的是安装文件，不是回退存档或重置游戏设置。")}
          >
            <Wrench size={16} /> 安装 / 校验实例
          </button>
        ) : <span className="runtime-not-installed">实例尚未安装</span>;

  return (
    <section
      className={compact ? "native-runtime-compact" : "native-runtime"}
      aria-label={`运行 ${instance.name}`}
    >
      {!compact && record && <LaunchRecord key={record.id} instance={instance} records={records} selected={record}
        launchButton={launchButton} settingsSaved={settingsSaved} sessions={sessions} onRepair={onRepair} onSelect={(id) => { logRead.current++; setViewId(id); onInspectAttempt?.(id); setLog(null); setLogMessage(""); }} />}
      {!compact && recordError && <p className="inline-error" role="alert">启动记录暂时无法读取。{recordError}</p>}
      {!compact && viewId && !record && !recordError && !checkingSessions && !launching && <p role="status">暂未找到指定的启动记录。</p>}
      {!compact && (sessionNotice || (!viewId && !record)) && (
        <div className="runtime-sessions">
          <h3>最近运行</h3>
          {sessionNotice && <p className="inline-error" role="alert">{sessionNotice}</p>}
          {!viewId && !record && (sessions.length > 0 ? (
            <ul aria-label="最近的游戏会话">
              {sessions.slice(0, 4).map((session) => (
                <li key={session.session_id}>
                  <strong>{processStatus(session) === "ended" && session.state === "started" ? "游戏进程已结束，退出结果待记录" : processStatus(session) === "unknown" && session.state === "started" ? "进程状态未确认" : session.state === "exited" && session.exit_code === 0 ? "游戏进程已退出，未报告错误" : labels[session.state]}</strong>
                  <span>
                    {session.started_unix_ms > 0 && <time>{new Date(session.started_unix_ms).toLocaleString("zh-CN")} · </time>}
                    PID {session.pid}
                    {session.exit_code != null ? ` · 退出码 ${session.exit_code}` : ""}
                    {session.state === "lost"
                      ? ` · 进程${session.process_alive === true ? "仍在运行" : session.process_alive === false ? "已结束" : "状态未知"}`
                      : ""}
                  </span>
                </li>
              ))}
            </ul>
          ) : !sessionNotice && (
            <p role="status">{checkingSessions ? "正在读取会话…" : "还没有运行记录。"}</p>
          ))}
        </div>
      )}
      <div className="button-group">
        {(!record || compact) && launchButton}
        {!compact && (
          <>
            <button
              className="button"
              disabled={launching || checkingSessions}
              onClick={() => {
                setRefresh((value) => value + 1);
              }}
            >
              <RefreshCw size={15} aria-hidden="true" /> 刷新运行状态
            </button>
            <button
              className="button"
              disabled={readingLog || Boolean((record || viewId) && !record?.session_id)}
              onClick={() => void readLog()}
            >
              <Terminal size={15} aria-hidden="true" />
              {readingLog ? "正在读取…" : log === null ? (record ? "读取本次日志" : "读取最近日志") : "刷新日志"}
            </button>
          </>
        )}
      </div>
      <p
        className="secondary-intro"
        title={compact && !accountUnavailable ? "实例单独设置的登录方式优先" : undefined}
      >
        {identity}
      </p>
      {!pendingJava && <LaunchProgressPanel instanceId={instance.id} running={running} settled={launchSettled} />}
      {error && !pendingJava && (compact || !record?.error) && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {compact && onViewDiagnostics && ((!pendingJava && error) || lastExitFailed || stage === "exited_before_window") && (
        <button className="text-button" type="button" onClick={() => onViewDiagnostics(clickId.current || undefined)}>
          <Terminal size={15} aria-hidden="true" /> 查看运行与诊断
        </button>
      )}
      {logMessage && <p role="status">{logMessage}</p>}
      {log !== null && (
        <div className="runtime-log-section">
          <header>
            <h3>{record ? '本次启动日志' : '最近会话日志'}</h3>
            {log && (
              <button className="button" onClick={() => void copyLog()}>
                <Clipboard size={15} aria-hidden="true" /> 复制日志
              </button>
            )}
          </header>
          {log ? (
            <pre className="native-log" ref={logView} tabIndex={0}
              aria-label="最近会话日志尾部（最多 32 KiB）">
              {log}
            </pre>
          ) : <p role="status">没有可显示的运行日志。</p>}
        </div>
      )}
      {pendingJava && (
        <Dialog
          title="缺少适合此游戏的 Java"
          onClose={() => setMissingJava(null)}
          busy={launching && !preparingJava}
        >
          <div className="dialog-body java-launch-dialog">
            <div className="java-launch-requirement">
              <p className="java-launch-instance">{instance.name}</p>
              <p>
                {pendingJava.status?.compatible_majors.length === 1 && pendingJava.status.recommended_major
                  ? `当前缺少 Java ${pendingJava.status.recommended_major}。下载完成后会继续启动。`
                  : pendingJava.status?.compatible_majors.length
                    ? `支持 Java ${pendingJava.status.compatible_majors.join(" / ")}。将下载 Java ${pendingJava.status.recommended_major}，安装后继续启动。`
                    : pendingJava.message}
              </p>
            </div>
            {pendingJava.status?.configured_path && (
              <dl className="java-launch-path">
                <dt>实例固定路径</dt>
                <dd>{displayJavaPath(pendingJava.status.configured_path)}</dd>
              </dl>
            )}
            {pendingJava.runtimes.length > 0 ? (
              <label className="java-force-select field">
                本次使用其他本机 Java
                <select
                  value={forcePath}
                  disabled={launching}
                  onChange={(event) => setForcePath(event.target.value)}
                >
                  <option value="">选择 Java</option>
                  {pendingJava.runtimes.map((runtime) => (
                    <option key={runtime.path} value={runtime.path}>
                      Java {runtime.version} · {displayJavaPath(runtime.path)}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p>本机没有可供尝试的 Java。</p>
            )}
            {launching && <p role="status">正在准备 Java 并启动游戏…</p>}
            {error && <p className="inline-error" role="alert">{error}</p>}
          </div>
          <footer className="dialog-footer">
            <button className="button" disabled={launching && !preparingJava} onClick={() => setMissingJava(null)}>
              {preparingJava ? "后台继续" : "取消"}
            </button>
            <button
              className="button"
              disabled={launching || !forcePath}
              onClick={() => void launch({ forceJava: forcePath })}
            >
              仍然启动
            </button>
            <button
              className="button button-primary"
              disabled={launching || !pendingJava.status?.recommended_major}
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
