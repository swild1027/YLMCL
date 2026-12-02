import { useEffect, useState } from "react";
import {
  CircleCheck,
  Download,
  Pause,
  Play,
  RotateCcw,
  Square,
} from "lucide-react";
import {
  reason,
  type CreationTask as Task,
  type PageContext,
} from "./contract";
import { backupSize } from "./pointPresentation";

const phases: Record<Task["phase"], string> = {
  resolve: "核对版本与来源",
  java: "准备 Java",
  handoff: "连接服主管理器",
  core: "下载服务端核心",
  archive: "下载整合包材料",
  mods: "下载服务端模组",
  extract: "展开或整理文件",
  loaderDownload: "下载加载器安装器",
  installer: "运行加载器安装器",
  publish: "保存目录并登记服务器",
};
const states: Record<Task["status"], string> = {
  running: "进行中",
  pausing: "正在暂停",
  paused: "下载已暂停",
  stopping: "正在停止",
  stopped: "已停止",
  interrupted: "上次创建中断",
  failed: "创建未完成",
  done: "已创建",
};
const active = (t: Task) =>
  ["running", "pausing", "paused", "stopping"].includes(t.status);
function guidance(t: Task) {
  if (t.status === "done") return "已登记到「我的服务器」，尚未替你开服。";
  if (!active(t))
    return t.phase === "publish"
      ? "目录可能已经保存；继续时会先核对登记，不重复创建。"
      : "可用原来的选择继续创建。已准备好的 Java 和仍在缓存的已校验文件可以复用，未完成的步骤会重做。";
  if (t.status === "pausing")
    return "已发送暂停请求，正在等下载器停在可继续的位置。";
  if (t.status === "paused")
    return "继续后恢复传输。也可以停止这次创建，之后从这里重新开始。";
  if (t.phase === "publish") return "正在完成目录保存和登记，这一步不能中断。";
  if (t.phase === "installer" || t.phase === "extract")
    return t.status === "stopping"
      ? "已收到停止请求。等当前写入或安装器退出后停止，不会强杀进程。"
      : "这一步不强行中断；请求停止会在下一个安全步骤生效。";
  if (t.status === "stopping")
    return "已收到停止请求，正在结束工作并释放临时文件。";
  if (t.phase === "java")
    return "优先使用本机合适的 Java。停止不会移除已经安装的 Java。";
  return "可以离开此页；需要时回到「下载中心 → 建服任务」。";
}
export function CreationTasks({ ctx }: { ctx: PageContext }) {
  const [rows, setRows] = useState<Task[]>(),
    [error, setError] = useState(""),
    [issue, setIssue] = useState("");
  const [busy, setBusy] = useState(false),
    [revision, refresh] = useState(0);
  useEffect(() => {
    let closed = false,
      reading = false,
      timer: ReturnType<typeof setTimeout>;
    const known = new Set<string>();
    async function read() {
      if (closed || reading || document.hidden) return;
      reading = true;
      try {
        const list = await ctx.rpc("creationList");
        if (closed) return;
        setRows(list);
        const newIds = list.flatMap((t) =>
          t.status === "done" && t.result && !known.has(t.result.id)
            ? [t.result.id]
            : [],
        );
        if (newIds.length) {
          await ctx.syncCreated(newIds);
          if (closed) return;
          newIds.forEach((id) => known.add(id));
        }
        setError("");
        if (!list.some(active)) return;
      } catch (e) {
        if (!closed) setError(reason(e));
      } finally {
        reading = false;
      }
      if (!closed && !document.hidden) timer = setTimeout(read, 750);
    }
    const visibility = () => {
      clearTimeout(timer);
      if (!document.hidden) void read();
    };
    document.addEventListener("visibilitychange", visibility);
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [ctx, revision]);
  async function action(
    t: Task,
    op: "pause" | "resume" | "stop" | "retry" | "open",
  ) {
    if (busy) return;
    setBusy(true);
    setIssue("");
    try {
      if (op === "open" && t.result) await ctx.openCreated(t.result.id);
      else if (op === "retry")
        await ctx.rpc("creationRetry", { job: t.id, attempt: t.attempt });
      else if (op !== "open")
        await ctx.rpc("creationControl", {
          job: t.id,
          attempt: t.attempt,
          action: op,
        });
    } catch (e) {
      setIssue(reason(e));
    } finally {
      setBusy(false);
      refresh((n) => n + 1);
    }
  }
  return (
    <section className="suite-catalog build-tasks">
      <div className="catalog-file-filter">
        <h2>本机创建记录</h2>
        <button onClick={() => refresh((n) => n + 1)}>刷新</button>
      </div>
      {(error || issue) && (
        <p role="alert" className="catalog-feedback">
          {error || issue}
        </p>
      )}
      {!rows && !error && <p role="status">正在读取建服任务…</p>}
      {rows?.length === 0 && (
        <>
          <p>
            还没有建服任务。创建原版、Paper
            或整合包服后，进度和结果都会留在这里。
          </p>
          <button className="primary" onClick={ctx.openCreation}>
            新建服务端
          </button>
        </>
      )}
      <ul className="catalog-file-list">
        {rows?.map((t) => {
          return (
            <li key={t.id} className="build-entry">
              <div className="build-overline">
                {t.status === "done" ? (
                  <CircleCheck size={16} />
                ) : (
                  <Download size={16} />
                )}
                <span>{states[t.status]}</span>
                <small>
                  {t.started
                    ? new Date(t.started * 1000).toLocaleString("zh-CN", {
                        month: "numeric",
                        day: "numeric",
                        hour: "2-digit",
                        minute: "2-digit",
                      }) + " · "
                    : ""}
                  第 {t.attempt} 次创建
                </small>
              </div>
              <strong>
                {t.input.title ||
                  (t.input.pack
                    ? t.result?.name || t.input.pack.project_id
                    : t.input.kind === "Vanilla"
                      ? "原版"
                      : t.input.kind)}{" "}
                · Minecraft {t.input.version}
              </strong>
              {t.status !== "done" && <div>{phases[t.phase]}</div>}
              {active(t) && t.bytes && t.bytes[1] != null && t.bytes[1] > 0 && (
                <div className="catalog-bytes">
                  <progress
                    aria-label="当前文件下载进度"
                    value={t.bytes[0]}
                    max={t.bytes[1]}
                  />
                  <span>
                    {backupSize(t.bytes[0])} / {backupSize(t.bytes[1])}
                  </span>
                </div>
              )}
              <p>{guidance(t)}</p>
              {t.error && <p role="alert">{t.error}</p>}
              <div className="catalog-actions">
                {t.actions.includes("pause") && (
                  <button
                    disabled={busy}
                    onClick={() => void action(t, "pause")}
                  >
                    <Pause size={15} />
                    暂停下载
                  </button>
                )}
                {t.actions.includes("resume") && (
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() => void action(t, "resume")}
                  >
                    <Play size={15} />
                    继续下载
                  </button>
                )}
                {t.actions.includes("stop") && (
                  <button
                    disabled={busy}
                    onClick={() => void action(t, "stop")}
                  >
                    <Square size={14} />
                    {["installer", "extract"].includes(t.phase)
                      ? "当前步骤结束后停止"
                      : "停止创建"}
                  </button>
                )}
                {t.actions.includes("retry") && (
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() => void action(t, "retry")}
                  >
                    <RotateCcw size={15} />
                    继续创建
                  </button>
                )}
                {t.status === "done" && t.result && (
                  <button
                    className="primary"
                    disabled={busy}
                    onClick={() => void action(t, "open")}
                  >
                    管理这台服务器
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
