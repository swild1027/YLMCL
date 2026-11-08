import { useState } from "react";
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
    <section className="version-setting-group">
      <h3>导出本地 ZIP</h3>
      <p>包含此版本的 Minecraft 与加载器清单、已启用的 Mod 和配置。</p>
      <div className="version-actions">
        <button
          className="button button-primary"
          disabled={busy}
          onClick={() => void save()}
        >
          {busy ? "正在处理导出…" : "选择保存位置并导出"}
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
          <p>{result.path}</p>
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
