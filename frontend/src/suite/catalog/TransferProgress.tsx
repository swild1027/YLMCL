import { useEffect, useRef, useState } from "react";
import { reason, type DownloadProgress, type PageContext } from "../contract";
import { backupSize } from "../pointPresentation";

const captions: Record<DownloadProgress["phase"], string> = {
  checking: "正在核对文件",
  downloading: "正在下载",
  paused: "已暂停",
  cancelling: "正在取消",
  saving: "正在保存到本机",
  staging: "正在准备安装",
};
export function TransferProgress({
  ctx,
  initial,
  settled,
  starting = false,
}: {
  ctx: PageContext;
  initial?: DownloadProgress[];
  settled?: () => void;
  starting?: boolean;
}) {
  const [rows, setRows] = useState(initial ?? []);
  const [changing, setChanging] = useState<number>();
  const [error, setError] = useState("");
  const serial = useRef(0);
  useEffect(() => {
    let closed = false,
      reading = false;
    let previous = initial ?? [];
    let timer: ReturnType<typeof setTimeout>;
    async function read() {
      if (closed || reading || document.hidden) return;
      reading = true;
      const ticket = serial.current;
      try {
        const { active } = await ctx.rpc("extensionActivity");
        if (closed) return;
        if (ticket === serial.current) {
          setRows(active);
          if (previous.some((p) => !active.some((a) => a.task === p.task)))
            settled?.();
          previous = active;
          if (!active.length && !starting) return;
        }
      } catch (e) {
        if (closed) return;
        setError(reason(e));
      } finally {
        reading = false;
      }
      if (!closed && !document.hidden) timer = setTimeout(read, 600);
    }
    const visible = () => {
      clearTimeout(timer);
      if (!document.hidden) void read();
    };
    document.addEventListener("visibilitychange", visible);
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [ctx, initial, settled, starting]);
  async function control(
    row: DownloadProgress,
    action: "pause" | "resume" | "cancel",
  ) {
    setChanging(row.task);
    setError("");
    ++serial.current;
    try {
      const result = await ctx.rpc("extensionControl", {
        key: row.key,
        task: row.task,
        action,
      });
      ++serial.current;
      setRows(result.active);
    } catch (e) {
      setError(reason(e));
    } finally {
      setChanging(undefined);
    }
  }
  if (!rows.length && !error) return null;
  return (
    <section className="catalog-transfer" aria-label="进行中的下载">
      {rows.map((r) => (
        <div key={r.task}>
          <strong role="status">
            {captions[r.phase]}：{r.name}
          </strong>
          {r.total != null && r.total > 0 && (
            <div className="catalog-bytes">
              <progress
                value={r.downloaded}
                max={r.total}
                aria-label={r.name + " 已接收字节"}
              />
              <span>
                {backupSize(r.downloaded)} / {backupSize(r.total)}
              </span>
            </div>
          )}
          {["checking", "downloading", "paused"].includes(r.phase) && (
            <div className="catalog-actions">
              <button
                disabled={changing != null}
                onClick={() =>
                  void control(r, r.phase === "paused" ? "resume" : "pause")
                }
              >
                {r.phase === "paused" ? "继续下载" : "暂停下载"}
              </button>
              <button
                disabled={changing != null}
                onClick={() => void control(r, "cancel")}
              >
                取消下载
              </button>
            </div>
          )}
        </div>
      ))}
      {error && <small role="alert">{error}</small>}
      {!!rows.length && (
        <small>可以离开此页。在「已下载」仍能继续或取消任务。</small>
      )}
    </section>
  );
}
