import EvidenceDetails from "./EvidenceDetails";
import type { FileDifference } from "../lib/environmentTypes";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  nativeInstances,
  type InstanceSummary,
  type ImportModpackRequest,
} from "../lib/nativeInstancesGateway";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { nativeResourceGateway } from "../lib/nativeResourceGateway";
import { sourceLabel } from "../lib/resourcePresentation";
import type { ResourceFile, ResourceSource } from "../lib/acquisition";
import { getErrorMessage } from "../lib/gateway";
import Dialog from "./Dialog";

interface Origin {
  source: ResourceSource;
  project_id: string;
  version_id: string;
  file_id: string;
  archive_sha1: string;
}
const actionLabel: Record<string, string> = {
  author_added: "作者新增",
  author_removed: "作者移除",
  author_changed: "作者修改",
  player_added: "保留玩家自添",
  player_removed: "保留玩家删除",
  player_changed: "保留玩家修改",
  conflict: "双方修改有冲突",
  unknown: "缺少内容依据",
};
interface Preview {
  merge_note?: string | null;
  differences: FileDifference[];
  merge_token?: string | null;
  binding: NonNullable<ImportModpackRequest["update_from"]>;
  previous_sha1: string | null;
  same_archive: boolean;
  game: string | null;
  added: string[];
  absent: string[];
  same_path: number;
  compared_paths: boolean;
}
export default function PackUpdate({
  instance,
  onClose,
  onJob,
}: {
  instance: InstanceSummary;
  onClose: () => void;
  onJob: (id: string) => void;
}) {
  const [origin, setOrigin] = useState<Origin | null>();
  const [files, setFiles] = useState<ResourceFile[]>();
  const [page, setPage] = useState<number | null>(0);
  const [fileId, setFileId] = useState("");
  const [local, setLocal] = useState<{ path: string; preview: Preview }>();
  const [keep, setKeep] = useState(false);
  const [carry, setCarry] = useState(false);
  const [space, setSpace] = useState("");
  const [name, setName] = useState(instance.name + "（新包）");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const game = instance.components.find((part) => part.id === "game")?.version;
  const loader = instance.components.find((part) => part.id !== "game")?.id;
  useEffect(() => {
    let active = true;
    setError("");
    void invoke<Origin | null>("platform_pack_origin", {
      instanceId: instance.id,
    }).then(
      (v) => {
        if (active) setOrigin(v);
      },
      (e) => {
        if (active) setError(getErrorMessage(e));
      },
    );
    return () => {
      active = false;
    };
  }, [instance.id, retry]);
  async function withBusy(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function choose() {
    const path = await nativeVersions.chooseModpack();
    if (!path) return;
    setLocal(undefined);
    setFileId("");
    setKeep(false);
    setSpace("");
    const preview = await invoke<Preview>("pack_update_preview", {
      instanceId: instance.id,
      path,
    });
    setLocal({ path, preview });
    setCarry(!!preview.merge_token);
    try {
      const size = await invoke<{
        archive_bytes: number;
        declared_bytes: number | null;
      }>("pack_reserve_estimate", { path });
      setSpace(
        size.declared_bytes === null
          ? `原包 ${(size.archive_bytes / 1048576).toFixed(1)} MiB，外链资源大小暂未知。`
          : `预计额外占用 ${((size.archive_bytes + size.declared_bytes) / 1048576).toFixed(1)} MiB。`,
      );
    } catch {
      setSpace("暂时无法估算额外空间。");
    }
  }
  async function releases() {
    if (!origin || !game || page === null) return;
    const result = await nativeResourceGateway.files({
      source: origin.source,
      project_id: origin.project_id,
      game_version: game,
      loader,
      page: { offset: page, limit: 30 },
    });
    setFiles((old) => [
      ...(old ?? []),
      ...result.files.filter(
        (f) =>
          f.file_id !== origin.file_id &&
          !old?.some((prior) => prior.file_id === f.file_id),
      ),
    ]);
    setPage(
      result.page.has_more ? result.page.offset + result.page.limit : null,
    );
  }
  const selected = files?.find((f) => f.file_id === fileId);
  async function install() {
    if (!name.trim()) return;
    if (local && !local.preview.same_archive) {
      const result = await nativeInstances.importModpack({
        path: local.path,
        name: name.trim(),
        keep_repair_materials: keep,
        update_from: {
          ...local.preview.binding,
          merge_token: carry ? local.preview.merge_token : undefined,
        },
      });
      onJob(result.task_id);
      onClose();
    } else if (origin && selected) {
      const result = await nativeResourceGateway.pack({
        source: origin.source,
        project_id: origin.project_id,
        file_id: selected.file_id,
        name: name.trim(),
        expected_sha1:
          selected.checksum?.algorithm === "sha1"
            ? selected.checksum.value
            : undefined,
      });
      onJob(result.task_id);
      onClose();
    }
  }
  const preview = local?.preview;
  const conflicts =
    preview?.differences?.filter((row) => row.action === "conflict").length ??
    0;
  return (
    <Dialog title={instance.name + " 的版本来源"} onClose={onClose} busy={busy}>
      <div className="dialog-body form-stack pack-update">
        {origin === undefined && !error && (
          <p role="status">正在读取安装依据…</p>
        )}
        {origin ? (
          <>
            <p>
              {sourceLabel(origin.source)} · 项目 {origin.project_id} ·
              已装发行文件 {origin.file_id}
            </p>
            <button
              className="button"
              disabled={busy}
              onClick={() =>
                void withBusy(async () => {
                  const task = await nativeResourceGateway.pack({
                    source: origin.source,
                    project_id: origin.project_id,
                    file_id: origin.file_id,
                    expected_sha1: origin.archive_sha1,
                    name: instance.name + "（原发行副本）",
                  });
                  onJob(task.task_id);
                  onClose();
                })
              }
            >
              从这个原发行文件重建独立副本
            </button>
            {game && (
              <button
                className="button"
                disabled={busy || page === null}
                onClick={() => void withBusy(releases)}
              >
                {files ? "继续读取发行文件" : "查看同一项目的适配发行文件"}
              </button>
            )}
            {files &&
              (files.length ? (
                <label className="field">
                  选择要试的发行文件
                  <select
                    value={fileId}
                    onChange={(e) => {
                      setFileId(e.target.value);
                      setLocal(undefined);
                    }}
                  >
                    <option value="">请选择</option>
                    {files.map((f) => (
                      <option key={f.file_id} value={f.file_id}>
                        {f.version_name} · {f.file_name}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <p>这一页没有其他适配的发行文件。</p>
              ))}
          </>
        ) : (
          origin === null && (
            <p>
              没有已登记的平台更新源。收到作者或朋友发的新包后，可以在这里亲自指定。
            </p>
          )
        )}
        <button
          className="button"
          disabled={busy}
          onClick={() => void withBusy(choose)}
        >
          选择本地候选包
        </button>
        {local && (
          <>
            <section className="pack-verdict" aria-live="polite">
              <h3>
                {local.preview.same_archive
                  ? "这是原包的同一份文件"
                  : local.preview.merge_token
                    ? "可在新实例中保留本机改动"
                    : conflicts
                      ? `有 ${conflicts} 项修改冲突，只能独立试装`
                      : "只能独立试装"}
              </h3>
              <p>
                {local.preview.same_archive
                  ? "请选择另一份候选包。"
                  : local.preview.merge_token
                    ? "已核对旧包、本机和候选文件。原实例与存档保持不动。"
                    : local.preview.merge_note ||
                      (conflicts
                        ? "本机和作者改动了同一项，不能替你决定保留哪一份。原实例与存档保持不动。"
                        : "没有足够的三方依据，不会自动合并。原实例与存档保持不动。")}
              </p>
              {local.preview.game && (
                <small>候选版本 · Minecraft {local.preview.game}</small>
              )}
            </section>
            {local.preview.merge_token && (
              <label className="pack-choice">
                <input
                  type="checkbox"
                  checked={carry}
                  onChange={(e) => setCarry(e.target.checked)}
                />{" "}
                <span>保留本机 Mod、配置、资源包和光影的改动，不复制存档</span>
              </label>
            )}
            {local.preview.compared_paths && (
              <EvidenceDetails
                title={`已识别的资源路径：新增 ${local.preview.added.length}，候选缺少 ${local.preview.absent.length}，同路径 ${local.preview.same_path}`}
                text={() =>
                  [
                    ...local.preview.added.map((p) => "+ " + p),
                    ...local.preview.absent.map((p) => "− " + p),
                  ].join("\n") ||
                  "两侧列出的路径一致。同路径文件仍可能有内容差异。"
                }
              />
            )}
            {!!local.preview.differences?.length && (
              <EvidenceDetails
                title={`旧版、本机与候选的内容差异（${local.preview.differences.length}）`}
                text={() =>
                  local.preview.differences
                    .map((row) => actionLabel[row.action] + " · " + row.path)
                    .join("\n")
                }
              />
            )}
            <details className="environment-tool">
              <summary>查看候选包指纹</summary>
              <code>{local.preview.binding.candidate_sha1}</code>
            </details>
            <label>
              <input
                type="checkbox"
                checked={keep}
                onChange={(e) => setKeep(e.target.checked)}
              />{" "}
              为新实例保留修复材料
            </label>
            {space && <small>{space}</small>}
          </>
        )}
        {(local || selected) && (
          <>
            <label className="field">
              新实例名称
              <input value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <p>新包将装进独立实例，原游戏和存档可以继续打开。</p>
          </>
        )}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
        {origin === undefined && error && (
          <button className="button" onClick={() => setRetry(retry + 1)}>
            重新读取来源
          </button>
        )}
      </div>
      <footer className="dialog-footer">
        <button className="button" disabled={busy} onClick={onClose}>
          关闭
        </button>
        <button
          className="button button-primary"
          disabled={
            busy ||
            !name.trim() ||
            (!selected && (!local || local.preview.same_archive))
          }
          onClick={() => void withBusy(install)}
        >
          并排安装所选版本
        </button>
      </footer>
    </Dialog>
  );
}
