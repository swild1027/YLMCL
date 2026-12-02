import { useState, useSyncExternalStore } from "react";
import { actionHint } from "../lib/actionHints";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeLocalMods,
  type ExportResult,
} from "../lib/nativeLocalModsGateway";

// A local ZIP writer outlives its panel. Retain one in-session receipt per
// instance so switching tabs cannot lose it or start a duplicate export.
type ExportState = {
  phase: "idle" | "choosing" | "writing";
  result?: ExportResult;
  error?: string;
};
const idle: ExportState = { phase: "idle" };
const exportsByInstance = new Map<string, ExportState>();
const listeners = new Set<() => void>();
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
function publish(id: string, change: Partial<ExportState>) {
  exportsByInstance.set(id, {
    ...(exportsByInstance.get(id) ?? idle),
    ...change,
  });
  listeners.forEach((listener) => listener());
}
async function exportInstance(id: string) {
  if ((exportsByInstance.get(id) ?? idle).phase !== "idle") return;
  publish(id, { phase: "choosing", error: undefined });
  try {
    const path = await nativeLocalMods.chooseZip();
    if (!path) return;
    publish(id, { phase: "writing" });
    const result = await nativeLocalMods.exportZip(id, path);
    publish(id, { result });
  } catch (cause) {
    publish(id, { error: getErrorMessage(cause) });
  } finally {
    publish(id, { phase: "idle" });
  }
}

export default function NativeVersionExport({
  instanceId,
}: {
  instanceId: string;
}) {
  const { phase, result, error } = useSyncExternalStore(
    subscribe,
    () => exportsByInstance.get(instanceId) ?? idle,
  );
  const busy = phase !== "idle";
  const [copied, setCopied] = useState<{ path: string; text: string }>();
  return (
    <section className="version-panel version-export-content">
      <h2>导出版本</h2>
      <p>将此版本的游戏与加载器清单、已启用的 Mod 和必要配置打包为 ZIP。</p>
      <div className="version-actions">
        <button
          className="button button-primary"
          disabled={busy}
          onClick={() => void exportInstance(instanceId)}
          {...actionHint(
            "想把这套 Mod 和配置带走时用它。导出的是版本包，不是存档备份；只想和朋友核对差异，用联机清单即可。",
          )}
        >
          {phase === "choosing"
            ? "选择保存位置…"
            : busy
              ? "正在导出…"
              : "开始导出"}
        </button>
      </div>
      {phase === "writing" && (
        <p role="status">正在写入 ZIP。可以离开此页，回来后仍可查看结果。</p>
      )}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {result && (
        <div role="status">
          <p>最近一次导出 · 已导出 {result.entries} 项</p>
          <p className="version-path">{result.path}</p>
          <button
            className="button"
            onClick={async () => {
              try {
                await navigator.clipboard.writeText(result.path);
                setCopied({ path: result.path, text: "已复制路径" });
              } catch {
                setCopied({
                  path: result.path,
                  text: "未能复制，可直接选择上方路径。",
                });
              }
            }}
          >
            复制文件路径
          </button>
          {copied?.path === result.path && <small>{copied.text}</small>}
          {result.skipped?.length ? (
            <details>
              <summary>未收录的项目</summary>
              <ul>
                {result.skipped.map((item, index) => (
                  <li key={index}>{item}</li>
                ))}
              </ul>
            </details>
          ) : null}
        </div>
      )}
    </section>
  );
}
