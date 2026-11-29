import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { getErrorMessage } from "../lib/gateway";
import Dialog from "./Dialog";
import { nativeVersions } from "../lib/nativeVersionsGateway";

interface Preview {
  retained: boolean;
  source_sha1: string;
  retained_bytes: number;
  plan_token: string;
  missing: string[];
  changed: string[];
  unavailable: string[];
  same: number;
  external_components: number;
  reference_files: string[];
}
function Files({ label, paths }: { label: string; paths: string[] }) {
  return paths.length ? (
    <details>
      <summary>
        {label}（{paths.length}）
      </summary>
      <pre className="native-log" tabIndex={0}>
        {paths.join("\n")}
      </pre>
    </details>
  ) : null;
}
export default function PackRepair({
  id,
  name,
  onClose,
}: {
  id: string;
  name: string;
  onClose: () => void;
}) {
  const [preview, setPreview] = useState<Preview | null>();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [generation, setGeneration] = useState(0);
  const [request, setRequest] = useState("");
  const [source, setSource] = useState<string>();
  useEffect(() => {
    let active = true;
    setPreview(undefined);
    setError("");
    void invoke<Preview | null>("pack_repair_preview", {
      instanceId: id,
      source,
    }).then(
      (p) => {
        if (active) {
          setPreview(p);
          setRequest(crypto.randomUUID());
        }
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [id, generation, source]);
  async function repair() {
    if (!preview || busy) return;
    setBusy(true);
    setError("");
    try {
      const count = await invoke<number>("repair_pack_members", {
        instanceId: id,
        token: preview.plan_token,
        requestId: request,
        source,
      });
      setNotice(`已补回 ${count} 个文件。`);
      setGeneration((v) => v + 1);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title={name + " 的修复材料"} onClose={onClose} busy={busy}>
      <div className="dialog-body form-stack">
        {(source || (preview && preview.unavailable.length > 0)) && (
          <div className="form-stack">
            {source && <small>本次选用 {source}</small>}
            <div className="button-group">
              <button
                className="button"
                disabled={busy}
                onClick={async () => {
                  try {
                    const file = await nativeVersions.chooseModpack();
                    if (file) setSource(file);
                  } catch (e) {
                    setError(getErrorMessage(e));
                  }
                }}
              >
                {source ? "重新选择原包" : "我找回了当时的原包"}
              </button>
              {source && (
                <button
                  className="text-button"
                  disabled={busy}
                  onClick={() => setSource(undefined)}
                >
                  仅查看本机保留材料
                </button>
              )}
            </div>
          </div>
        )}
        {preview === undefined && !error && (
          <p role="status">正在逐项核对这份游戏的文件…</p>
        )}
        {preview === null && (
          <p>
            没有找到这份游戏导入时的修复记录。可以从原包或备份找回私人内容，有新版压缩包时可以并排导入。
          </p>
        )}
        {preview && (
          <>
            <p>
              {preview.retained
                ? `导入时保留了原包与材料，共 ${(preview.retained_bytes / 1048576).toLocaleString("zh-CN", { maximumFractionDigits: 1 })} MiB 文件内容。`
                : "已记录原包指纹和文件清单，本机没有额外的原包副本。"}
            </p>
            <p>
              {preview.same} 个文件与导入时一致，{preview.missing.length}{" "}
              个缺失文件已有可核对的材料可以补回。
            </p>
            <Files label="将补回" paths={preview.missing} />
            <Files label="已修改或停用，保留现状" paths={preview.changed} />
            <Files
              label="缺少修复材料，需要原包或备份"
              paths={preview.unavailable}
            />
            <Files
              label={
                preview.retained
                  ? "清单里的其他外链文件，保留原件供参考"
                  : "清单里的其他外链文件，已记录路径"
              }
              paths={preview.reference_files}
            />
            {preview.external_components > 0 && (
              <p>
                另有 {preview.external_components}{" "}
                个外部组件归档，完整重建时仍需核对其来源。
              </p>
            )}
            <details>
              <summary>材料来源与范围</summary>
              <p>
                原包 SHA-1 <code>{preview.source_sha1}</code>
              </p>
              <p>
                这里核对导入清单和包内可识别的
                Mod、材质包与光影包。存档和手改配置由你保管。新版整合包需要作者给出的发行文件或你明确选中的新包。
              </p>
            </details>
          </>
        )}
        {notice && <p role="status">{notice}</p>}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          disabled={busy}
          onClick={() => setGeneration((v) => v + 1)}
        >
          重新核对
        </button>
        {!!preview?.missing.length && (
          <button
            className="button button-primary"
            disabled={busy}
            onClick={() => void repair()}
          >
            {busy ? "正在补回…" : `补回这 ${preview.missing.length} 个文件`}
          </button>
        )}
      </footer>
    </Dialog>
  );
}
