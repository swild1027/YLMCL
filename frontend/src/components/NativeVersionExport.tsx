import { useState } from "react";
import { actionHint } from "../lib/actionHints";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeLocalMods,
  type ExportResult,
} from "../lib/nativeLocalModsGateway";

export default function NativeVersionExport({
  instanceId,
}: {
  instanceId: string;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [result, setResult] = useState<ExportResult>();

  async function save() {
    setBusy(true);
    setError("");
    try {
      const path = await nativeLocalMods.chooseZip();
      if (path) setResult(await nativeLocalMods.exportZip(instanceId, path));
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="version-panel version-export-content">
      <h2>导出版本</h2>
      <p>将此版本的游戏与加载器清单、已启用的 Mod 和必要配置打包为 ZIP。</p>
      <div className="version-actions">
        <button
          className="button button-primary"
          disabled={busy}
          onClick={() => void save()}
          {...actionHint("想把这套 Mod 和配置带走时用它。导出的是版本包，不是存档备份；只想和朋友核对差异，用联机清单即可。")}
        >
          {busy ? "正在导出…" : "开始导出"}
        </button>
      </div>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {result && (
        <div role="status">
          <p>已导出 {result.entries} 项</p>
          <p className="version-path">{result.path}</p>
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
