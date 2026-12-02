import { useEffect, useState } from "react";
import type { DownloadProgress, PageContext } from "../contract";
import { backupSize } from "../pointPresentation";

// Poll only the active native transfers. A finished job triggers one fresh shelf read.
export function TransferProgress({
  ctx,
  initial,
  settled,
}: {
  ctx: PageContext;
  initial?: DownloadProgress[];
  settled?: () => void;
}) {
  const [rows, setRows] = useState(initial ?? []);
  useEffect(() => {
    let reading = false,
      closed = false,
      seen = !!initial?.length,
      timer: ReturnType<typeof setTimeout>;
    async function read() {
      if (closed || reading || document.hidden) return;
      reading = true;
      try {
        const { active } = await ctx.rpc("extensionActivity");
        if (closed) return;
        setRows(active);
        if (!active.length && seen && settled) {
          settled();
          return;
        }
        seen ||= active.length > 0;
      } catch {
        if (!closed && settled) {
          settled();
          return;
        }
      } finally {
        reading = false;
      }
      if (!closed && !document.hidden) timer = setTimeout(read, 750);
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
  }, [ctx, initial, settled]);
  return (
    <div className="catalog-transfer" role="status">
      {rows.length ? (
        rows.map((r) => (
          <div key={r.key}>
            <strong>
              {r.phase === "staging"
                ? "正在准备安装"
                : r.phase === "downloading"
                  ? "正在下载"
                  : "正在核对文件"}
              ：{r.name}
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
          </div>
        ))
      ) : (
        <span>正在处理所选文件…</span>
      )}
      <small>可以离开此页，文件保存后会出现在「已下载」。</small>
    </div>
  );
}
