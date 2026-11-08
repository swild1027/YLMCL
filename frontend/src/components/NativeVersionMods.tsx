import { useEffect, useState } from "react";
import Dialog from "./Dialog";
import { ArrowUp, Box, Download, Info, Search } from "lucide-react";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeLocalMods,
  type LocalModListing,
  type LocalModRow,
  type LocalModUpdate,
} from "../lib/nativeLocalModsGateway";

const filters = [
  ["all", "全部"],
  ["enabled", "启用"],
  ["disabled", "禁用"],
  ["updates", "可更新"],
] as const;
type Filter = (typeof filters)[number][0];

const updateLabels = {
  up_to_date: "已是最新兼容版本",
  update_available: "有兼容更新",
  no_compatible_release: "没有兼容发行版",
  source_unknown: "来源未确认",
  check_failed: "更新检查失败",
};

export default function NativeVersionMods({
  instanceId,
  onBrowseMods,
  external = false,
}: {
  instanceId: string;
  onBrowseMods: (id: string) => void;
  external?: boolean;
}) {
  const [shared, setShared] = useState<boolean>();
  const writable = !external || shared === false;
  const [listing, setListing] = useState<LocalModListing>();
  const [updates, setUpdates] = useState<LocalModUpdate[]>();
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [selected, setSelected] = useState<string[]>([]);
  const [expanded, setExpanded] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [removeId, setRemoveId] = useState<string>();
  const [reviewId, setReviewId] = useState<string>();
  const [updatesDisabled, setUpdatesDisabled] = useState(false);
  const [updateNotice, setUpdateNotice] = useState("");

  useEffect(() => {
    let active = true;
    void Promise.all([
      nativeLocalMods.list(instanceId),
      external ? nativeLocalMods.shared(instanceId) : false,
    ]).then(
      ([result, sharedDirectory]) => {
        if (!active) return;
        setListing(result);
        setShared(sharedDirectory);
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    void nativeVersions
      .getSettings(instanceId)
      .then((result) => {
        if (active)
          setUpdatesDisabled(result.settings.disable_mod_updates === true);
      })
      .catch(() => {
        // AppService also checks the effective policy for each check and apply.
      });
    return () => {
      active = false;
    };
  }, [external, instanceId]);

  async function perform(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  async function reloadRows() {
    const result = await nativeLocalMods.list(instanceId);
    setListing(result);
    const ids = new Set(result.rows.map((row) => row.row_id));
    setSelected((previous) => previous.filter((id) => ids.has(id)));
  }

  const matching = (listing?.rows ?? []).filter((row) =>
    [
      row.metadata.name,
      row.file_name,
      row.metadata.description,
      ...(row.metadata.contained_mods ?? row.metadata.mod_ids ?? []),
    ].some((value) =>
      value?.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  const byId = new Map(updates?.map((item) => [item.row_id, item]));
  const reviewRow = listing?.rows.find((row) => row.row_id === reviewId);
  const review = reviewId ? byId.get(reviewId) : undefined;
  const candidate = review?.candidate;
  const verifiedSha1 =
    candidate?.checksum?.algorithm === "sha1" &&
    /^[a-f0-9]{40}$/i.test(candidate.checksum.value);
  const updateRequest =
    writable &&
    !updatesDisabled &&
    reviewRow &&
    review?.source_id &&
    review.project_id &&
    candidate?.version_id &&
    candidate.file_id &&
    candidate.file_name &&
    verifiedSha1 &&
    candidate.checksum
      ? {
          instance_id: instanceId,
          row_id: reviewRow.row_id,
          source_id: review.source_id,
          project_id: review.project_id,
          version_id: candidate.version_id,
          file_id: candidate.file_id,
          file_name: candidate.file_name,
          expected_sha1: candidate.checksum.value,
        }
      : undefined;

  function closeReview() {
    setReviewId(undefined);
    setError("");
  }

  function includes(row: LocalModRow, id: Filter) {
    switch (id) {
      case "all":
        return true;
      case "enabled":
        return row.enabled;
      case "disabled":
        return !row.enabled;
      case "updates":
        return byId.get(row.row_id)?.state === "update_available";
    }
  }
  const visible = matching.filter((row) => includes(row, filter));
  const allSelected =
    visible.length > 0 && visible.every((row) => selected.includes(row.row_id));
  function toggleVisible() {
    const ids = visible.map((row) => row.row_id);
    setSelected((current) =>
      allSelected
        ? current.filter((id) => !ids.includes(id))
        : [...new Set([...current, ...ids])],
    );
  }
  return (
    <section className="version-setting-group" aria-label="Mod 管理">
      {listing && <p>{listing.mods_dir}</p>}
      {updateNotice && (
        <p className="inline-success" role="status">
          {updateNotice}
        </p>
      )}
      {updatesDisabled && <p>此版本的设置已禁止检查和应用 Mod 更新。</p>}
      {shared && (
        <p role="status">
          此版本与其他版本共享 Mod
          目录，可查看和打开目录。安装、启停和删除需要独立目录。
        </p>
      )}
      <label className="native-search">
        <Search size={16} />
        <input
          aria-label="搜索 Mod"
          placeholder="搜索名称、描述或 Mod ID"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>
      <div className="version-actions">
        <button
          className="button"
          disabled={!listing || busy}
          onClick={() =>
            void perform(() => nativeVersions.openDirectory(instanceId, "mods"))
          }
        >
          打开 Mod 文件夹
        </button>
        <button
          className="button"
          disabled={!listing || !writable || busy}
          onClick={() =>
            void perform(async () => {
              const path = await nativeLocalMods.chooseMod();
              if (!path) return;
              await nativeLocalMods.install(instanceId, path);
              setUpdates(undefined);
              await reloadRows();
            })
          }
        >
          从文件安装
        </button>
        <button
          className="button button-primary"
          disabled={busy || !writable}
          onClick={() => onBrowseMods(instanceId)}
        >
          <Download size={16} /> 下载新 Mod
        </button>
        <button
          className="button"
          disabled={!listing?.rows.length || busy || updatesDisabled}
          onClick={() =>
            void perform(async () => {
              setUpdateNotice("");
              const result = await nativeLocalMods.updates(instanceId);
              setUpdates(result.rows);
            })
          }
        >
          检查兼容更新
        </button>
        <button
          className="button"
          disabled={!visible.length}
          onClick={toggleVisible}
        >
          {allSelected ? "取消全选" : "全选当前结果"}
        </button>
      </div>
      <div className="version-actions" role="group" aria-label="筛选 Mod">
        {filters.map(([id, label]) => (
          <button
            key={id}
            className="button"
            aria-pressed={filter === id}
            onClick={() => setFilter(id)}
          >
            {label}{" "}
            {!listing || (id === "updates" && !updates)
              ? "—"
              : matching.filter((row) => includes(row, id)).length}
          </button>
        ))}
      </div>
      {error && !reviewId && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {listing?.issues?.map((issue) => (
        <p key={issue.path}>
          {issue.path} · {issue.message}
        </p>
      ))}
      {!listing ? (
        !error && <p role="status">正在读取本地 Mod…</p>
      ) : filter === "updates" && !updates ? (
        <p>检查兼容更新后可在这里查看结果。</p>
      ) : !visible.length ? (
        <p>当前筛选下没有 Mod。</p>
      ) : (
        <ul className="version-mods">
          {visible.map((row) => {
            const id = row.row_id;
            const update = byId.get(id);
            const contained =
              row.metadata.contained_mods ?? row.metadata.mod_ids ?? [];
            return (
              <li key={id}>
                <div className="version-mod-row">
                  <input
                    type="checkbox"
                    aria-label={`选择 ${row.metadata.name}`}
                    checked={selected.includes(id)}
                    onChange={(event) => {
                      const checked = event.target.checked;
                      setSelected((ids) =>
                        checked
                          ? [...ids, id]
                          : ids.filter((item) => item !== id),
                      );
                    }}
                  />
                  <span
                    className={`version-mod-name ${row.enabled ? "" : "disabled"}`}
                  >
                    <Box size={20} aria-hidden="true" />
                    <strong>{row.metadata.name}</strong>
                  </span>
                  <span>
                    {row.metadata.version ?? "—"}
                    {update?.state === "update_available" && (
                      <button
                        type="button"
                        className="version-update-link"
                        aria-label="有兼容更新"
                        title="查看兼容更新"
                        onClick={() => {
                          setError("");
                          setReviewId(id);
                        }}
                        disabled={!update.candidate || busy}
                      >
                        <ArrowUp size={13} aria-hidden="true" />
                      </button>
                    )}
                  </span>
                  <small>{row.enabled ? "已启用" : "已禁用"}</small>
                  <button
                    className="icon-button"
                    aria-label={`详情 ${row.metadata.name}`}
                    aria-expanded={expanded === id}
                    onClick={() =>
                      setExpanded(expanded === id ? undefined : id)
                    }
                  >
                    <Info size={16} />
                  </button>
                </div>
                {expanded === id && (
                  <>
                    <p className="version-mod-detail">
                      {row.file_name}
                      {row.metadata.description &&
                        ` · ${row.metadata.description}`}
                    </p>
                    {contained.length ? (
                      <p>包含的 Mod：{contained.join("、")}</p>
                    ) : null}
                    {update && (
                      <p>
                        {updateLabels[update.state]}
                        {update.message && ` · ${update.message}`}
                      </p>
                    )}
                    {update?.state === "update_available" &&
                      update.candidate && (
                        <p>
                          兼容候选 {update.candidate.version_number} ·{" "}
                          {update.candidate.file_name}
                        </p>
                      )}
                    {row.issues?.map((issue) => (
                      <p key={issue.code}>{issue.message}</p>
                    ))}
                    <div className="version-actions">
                      <button
                        className="button"
                        disabled={!row.disk_path || busy}
                        onClick={() =>
                          void perform(() =>
                            nativeLocalMods.reveal(instanceId, id),
                          )
                        }
                      >
                        定位文件
                      </button>
                      <button
                        className="button"
                        disabled={busy || !writable}
                        onClick={() =>
                          void perform(async () => {
                            const next = await nativeLocalMods.toggle(
                              instanceId,
                              id,
                              !row.enabled,
                            );
                            setListing(
                              (previous) =>
                                previous && {
                                  ...previous,
                                  rows: previous.rows.map((item) =>
                                    item.row_id === id ? next : item,
                                  ),
                                },
                            );
                          })
                        }
                      >
                        {row.enabled ? "禁用" : "启用"}
                      </button>
                      <button
                        className="button"
                        disabled={busy || !writable}
                        onClick={() => setRemoveId(id)}
                      >
                        删除
                      </button>
                    </div>
                  </>
                )}
                {removeId === id && (
                  <div
                    className="version-actions"
                    role="group"
                    aria-label={`确认删除 ${row.file_name}`}
                  >
                    <span>删除 {row.file_name}？</span>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() => setRemoveId(undefined)}
                    >
                      取消
                    </button>
                    <button
                      className="button"
                      disabled={busy}
                      onClick={() =>
                        void perform(async () => {
                          const result = await nativeLocalMods.remove(
                            instanceId,
                            id,
                          );
                          if (!result.removed)
                            throw new Error("后端未删除此 Mod 文件。");
                          setRemoveId(undefined);
                          setUpdates((items) =>
                            items?.filter((item) => item.row_id !== id),
                          );
                          await reloadRows();
                        })
                      }
                    >
                      确认删除
                    </button>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {reviewRow && candidate && (
        <Dialog
          title={`兼容更新 · ${reviewRow.metadata.name}`}
          onClose={closeReview}
          dismissible={!busy}
        >
          <div className="dialog-body form-stack">
            <p>当前版本 {reviewRow.metadata.version ?? "—"}</p>
            <p>
              候选版本 {candidate.version_number} · {candidate.file_name}
            </p>
            {verifiedSha1 ? (
              <p className="version-path">SHA-1 {candidate.checksum?.value}</p>
            ) : (
              <p>来源尚未提供可验证的 SHA-1。</p>
            )}
            {!writable && <p>共享 Mod 目录为只读。</p>}
            {writable && verifiedSha1 && !updateRequest && (
              <p>此候选缺少可提交的发行版身份，或版本设置已禁止更新。</p>
            )}
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
            <div className="version-actions">
              <button className="button" onClick={closeReview} disabled={busy}>
                返回 Mod 列表
              </button>
              <button
                className="button button-primary"
                disabled={busy || !updateRequest}
                onClick={() => {
                  if (!updateRequest) return;
                  void perform(async () => {
                    const result =
                      await nativeLocalMods.applyUpdate(updateRequest);
                    setListing(
                      (previous) =>
                        previous && {
                          ...previous,
                          rows: previous.rows.map((row) =>
                            row.row_id === updateRequest.row_id
                              ? result.row
                              : row,
                          ),
                        },
                    );
                    setUpdates((items) =>
                      items?.filter(
                        (item) => item.row_id !== updateRequest.row_id,
                      ),
                    );
                    setFilter("all");
                    setUpdateNotice(
                      `已更新 ${result.row.metadata.name} · ${result.row.metadata.version ?? candidate.version_number}`,
                    );
                    closeReview();
                  });
                }}
              >
                {busy ? "正在更新…" : "确认更新"}
              </button>
            </div>
          </div>
        </Dialog>
      )}
    </section>
  );
}
