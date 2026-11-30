import { useEffect, useState } from "react";
import Dialog from "./Dialog";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  type LocalVersionDeletePreview,
} from "../lib/nativeVersionsGateway";

export default function NativeLocalDeleteDialog({
  instanceId,
  name,
  onClose,
  onDeleted,
}: {
  instanceId: string;
  name?: string;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const [preview, setPreview] = useState<LocalVersionDeletePreview>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    void nativeVersions.deletePreview(instanceId).then(
      (result) => {
        if (active) setPreview(result);
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [instanceId]);

  async function remove(target: LocalVersionDeletePreview) {
    setBusy(true);
    setError("");
    try {
      await nativeVersions.deleteVersion(
        target.instance_id,
        target.version_dir,
      );
      onDeleted();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog title="删除本机版本" onClose={onClose}>
      <div className="dialog-body form-stack">
        {preview ? (
          <>
            <p>
              {preview.version_dir_exists
                ? preview.managed
                  ? "将删除此实例及其存档、Mod 和配置。"
                  : "将删除此版本目录及其中的文件，并移除登记。"
                : "版本目录已不存在，将移除登记。"}
            </p>
            <strong>{name || preview.version_id}</strong>
            <code className="version-path">{preview.version_dir}</code>
            {!preview.managed && (
              <p>
                共用资产、库及其他版本保留在{" "}
                <span className="version-path">{preview.game_root}</span>。
              </p>
            )}
            <div className="version-actions">
              <button className="button" onClick={onClose}>
                {busy ? "关闭（删除继续进行）" : "取消"}
              </button>
              <button
                className="button danger-button"
                disabled={busy}
                onClick={() => void remove(preview)}
              >
                {busy ? "正在删除…" : "确认删除此版本"}
              </button>
            </div>
          </>
        ) : (
          !error && <p role="status">正在检查删除范围…</p>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
