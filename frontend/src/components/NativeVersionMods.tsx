import CatalogArtwork from "./CatalogArtwork";
import {useWorkspace} from "../lib/personalWorkspace";
import { actionHint } from "../lib/actionHints";
import "./mod-workshop.css";
import Reveal from "./Reveal";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import Dialog from "./Dialog";
import {
  ArrowUp,
  Box,
  Download,
  FolderOpen,
  Info,
  Search,
  Trash2,
} from "lucide-react";
import RowActions from "./RowActions";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { getErrorMessage } from "../lib/gateway";
import { backgroundDownload } from "../lib/nativeTransferActivity";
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
  const {modTitle}=useWorkspace();
  const [shared, setShared] = useState<boolean>();
  const writable = !external || shared === false;
  const [listing, setListing] = useState<LocalModListing>();
  const [updates, setUpdates] = useState<LocalModUpdate[]>();
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const filterButton = useRef<HTMLButtonElement>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [selected, setSelected] = useState<string[]>([]);
  const [expanded, setExpanded] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [switching, setSwitching] = useState<{ id: string; filter: Filter; pending: boolean }>();
  const [announcement, setAnnouncement] = useState("");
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

  const search = useDeferredValue(query.trim().toLowerCase());
  const matching = useMemo(
    () =>
      !search
        ? (listing?.rows ?? [])
        : (listing?.rows ?? []).filter((row) =>
            [
              row.metadata.name,
              row.file_name,
              row.metadata.description,
              ...(row.metadata.contained_mods ?? row.metadata.mod_ids ?? []),
            ].some((value) => value?.toLowerCase().includes(search)),
          ),
    [search, listing],
  );
  const byId = useMemo(
    () => new Map(updates?.map((item) => [item.row_id, item])),
    [updates],
  );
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
  const visible = matching.filter((row) => includes(row, filter) ||
    (switching?.filter === filter && switching.id === row.row_id));
  const selectedIds = useMemo(() => new Set(selected), [selected]);
  const selectedVisible = visible.filter((row) => selectedIds.has(row.row_id));
  const allSelected =
    visible.length > 0 && visible.every((row) => selectedIds.has(row.row_id));
  function toggleVisible() {
    const ids = visible.map((row) => row.row_id);
    const visibleIds = new Set(ids);
    setSelected((current) =>
      allSelected
        ? current.filter((id) => !visibleIds.has(id))
        : [...new Set([...current, ...ids])],
    );
  }
  async function toggleRow(row: LocalModRow) {
    const next = await nativeLocalMods.toggle(
      instanceId,
      row.row_id,
      !row.enabled,
    );
    setListing(
      (previous) =>
        previous && {
          ...previous,
          rows: previous.rows.map((item) =>
            item.row_id === row.row_id ? next : item,
          ),
        },
    );
  }
  async function switchMod(row: LocalModRow, button: HTMLButtonElement) {
    const item = button.closest("li");
    const leavesFilter = filter === "enabled" || filter === "disabled";
    setSwitching({ id: row.row_id, filter, pending: true });
    try {
      await toggleRow(row);
      setAnnouncement(`${row.metadata.name} 已${row.enabled ? "停用" : "启用"}`);
      if (!leavesFilter || !item?.isConnected) return;
      setSwitching({ id: row.row_id, filter, pending: false });
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches &&
          document.documentElement.dataset.reduceMotion !== "true") {
        // Let the switch settle before the remaining rows close the gap.
        const height = item.getBoundingClientRect().height + "px";
        const exit = item.animate([
          { height, opacity: 1 },
          { height, opacity: 1, offset: 0.42 },
          { height: "0px", opacity: 0 },
        ], { duration: 320, easing: "ease-in-out" });
        await exit.finished.catch(() => {});
      }
      if (document.activeElement === button) filterButton.current?.focus({ preventScroll: true });
    } finally {
      setSwitching(undefined);
    }
  }
  const viewport = useRef<HTMLDivElement>(null);
  const virtual = visible.length > 100;
  const virtualizer = useVirtualizer({
    count: visible.length,
    enabled: virtual,
    getScrollElement: () => viewport.current,
    getItemKey: (index) => visible[index].row_id,
    estimateSize: () => 74,
    overscan: 6,
  });
  const removal = listing?.rows.find((row) => row.row_id === removeId);
  return (
    <section className="version-mod-workspace" aria-label="Mod 管理">
      <header className="mod-workshop-heading">
        <h2>已安装的 Mod</h2>
        {listing && <span>{listing.rows.length} 个文件</span>}
        <button className="button mod-browse" disabled={busy || !writable}
          onClick={() => onBrowseMods(instanceId)}>
          <Download size={16} /> 下载新 Mod
        </button>
      </header>
      <div className="mod-workshop-tools">
        <label className="version-search">
          <Search size={18} aria-hidden="true" />
          <input
            data-page-search
            aria-label="搜索 Mod"
            placeholder="搜索名称、描述或标签"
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
            <FolderOpen size={16} /> 打开文件夹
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
        </div>
      </div>
      {updateNotice && (
        <p className="inline-success version-panel" role="status">
          {updateNotice}
        </p>
      )}
      {shared && (
        <p className="version-scope-note" role="status">
          此版本使用共享 Mod 目录。开启版本隔离后即可管理此版本的 Mod 文件。
        </p>
      )}
      {error && !reviewId && !removal && (
        <p className="inline-error version-panel" role="alert">
          {error}
        </p>
      )}
      <div className="mod-workshop-list">
        <span className="mod-announcement" aria-live="polite" aria-atomic="true">{announcement}</span>
        <div className="version-mod-filters" role="group" aria-label="筛选 Mod">
          {filters.map(([id, label]) => (
            <button
              key={id}
              ref={filter === id ? filterButton : undefined}
              aria-pressed={filter === id}
              onClick={() => setFilter(id)}
            >
              {label} (
              {!listing || (id === "updates" && !updates)
                ? "—"
                : matching.filter((row) => includes(row, id)).length}
              )
            </button>
          ))}
          <button
            className="mod-select-all"
            disabled={!visible.length || busy}
            onClick={toggleVisible}
          >
            {allSelected ? "取消全选" : "全选"}
          </button>
          <button
            className="version-check-updates"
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
        </div>
        {selectedVisible.length > 0 && writable && (
          <div
            className="version-actions version-mod-selection"
            aria-label="已选择的 Mod"
          >
            <span>已选 {selectedVisible.length} 项</span>
            <button
              className="button"
              disabled={busy || selectedVisible.every((row) => row.enabled)}
              onClick={() =>
                void perform(async () => {
                  for (const row of selectedVisible.filter(
                    (item) => !item.enabled,
                  ))
                    await toggleRow(row);
                })
              }
            >
              启用所选
            </button>
            <button
              className="button"
              disabled={busy || selectedVisible.every((row) => !row.enabled)}
              onClick={() =>
                void perform(async () => {
                  for (const row of selectedVisible.filter(
                    (item) => item.enabled,
                  ))
                    await toggleRow(row);
                })
              }
            >
              禁用所选
            </button>
          </div>
        )}
        {updatesDisabled && (
          <p className="version-help">
            此版本的设置已禁止检查和应用 Mod 更新。
          </p>
        )}
        {listing?.issues?.map((issue) => (
          <p className="version-help version-path" key={issue.path}>
            {issue.path} · {getErrorMessage(issue)}
          </p>
        ))}
        {!listing ? (
          !error && <p role="status">正在读取本地 Mod…</p>
        ) : filter === "updates" && !updates ? (
          <p className="version-empty">检查兼容更新后可在这里查看结果。</p>
        ) : !visible.length ? (
          <p className="version-empty">
            {listing.rows.length
              ? "当前筛选下没有 Mod。"
              : "这个版本还没有安装 Mod。"}
          </p>
        ) : (
          <div
            ref={viewport}
            style={
              virtual ? { maxHeight: "64vh", overflow: "auto" } : undefined
            }
          >
            <ul
              className="version-mods"
              style={
                virtual
                  ? { position: "relative", height: virtualizer.getTotalSize() }
                  : undefined
              }
            >
              {(virtual
                ? virtualizer.getVirtualItems().map((item) => item.index)
                : visible.map((_, i) => i)
              ).map((index, slot) => {
                const row = visible[index];
                const id = row.row_id;
                const title = modTitle === "file" ? row.file_name : row.metadata.name;
                const secondaryName = modTitle === "file" ? row.metadata.name : row.file_name;
                const description = [...new Set([secondaryName, row.metadata.description])]
                  .filter((part) => part && part !== title).join(" · ");
                const update = byId.get(id);
                const contained =
                  row.metadata.contained_mods ?? row.metadata.mod_ids ?? [];
                return (
                  <li
                    key={id}
                    data-exiting={(switching?.id === id && !switching.pending) || undefined}
                    data-index={index}
                    ref={virtual ? virtualizer.measureElement : undefined}
                    style={
                      virtual
                        ? {
                            position: "absolute",
                            top: 0,
                            left: 0,
                            width: "100%",
                            transform:
                              "translateY(" +
                              virtualizer.getVirtualItems()[slot].start +
                              "px)",
                          }
                        : undefined
                    }
                  >
                    <div
                      className={`version-mod-row${row.enabled ? "" : " disabled"}`}
                    >
                      <label className="mod-check-target">
                      <input
                        type="checkbox"
                        aria-label={`选择 ${row.metadata.name}`}
                        checked={selectedIds.has(id)}
                        onChange={(event) => {
                          const checked = event.target.checked;
                          setSelected((ids) =>
                            checked
                              ? [...ids, id]
                              : ids.filter((item) => item !== id),
                          );
                        }}
                      />
                      </label>
                      <span className="version-mod-art">
                        <CatalogArtwork project={{source: row.source_id, id: row.project_id, icon: row.project_icon_url}}>
                        {row.metadata.icon_digest ? (
                          <img
                            alt=""
                            loading="lazy"
                            src={
                              "http://raster.localhost/" +
                              row.metadata.icon_digest
                            }
                          />
                        ) : (
                          <Box size={26} strokeWidth={1.6} aria-hidden="true" />
                        )}
                        </CatalogArtwork>
                      </span>
                      <div className="version-mod-copy">
                        <div className="version-mod-title">
                          <strong>{title}</strong>
                          {row.metadata.version && <small>{row.metadata.version}</small>}
                          {update?.state === "update_available" && (
                            <button
                              type="button"
                              className="version-update-link"
                              aria-label="有兼容更新"
                              title="查看兼容更新"
                              disabled={!update.candidate || busy}
                              onClick={() => {
                                setError("");
                                setReviewId(id);
                              }}
                            >
                              <ArrowUp size={14} aria-hidden="true" />
                            </button>
                          )}
                        </div>
                        {description && <small title={description}>{description}</small>}
                      </div>
                      <div className="version-row-actions">
                        <button className="mod-power" aria-pressed={row.enabled}
                          {...actionHint(row.enabled ? "下次启动时不加载这个 Mod，文件仍保留，之后可以重新启用。" : "下次启动时重新加载这份已有的 Mod，不用再下载。")}
                          aria-label={`${row.enabled ? "禁用" : "启用"} ${row.metadata.name}`} disabled={!writable}
                          aria-disabled={busy || !writable}
                          onClick={(event) => {
                            const button = event.currentTarget;
                            if (!busy) void perform(() => switchMod(row, button));
                          }}>
                          <span className="mod-switch-track" aria-hidden="true"><i /></span>
                          {switching?.id === id && switching.pending ? "保存中" : row.enabled ? "已启用" : "已停用"}
                        </button>
                        <RowActions name={row.metadata.name}>
                        <button
                          className="version-icon-button"
                          aria-label={`详情 ${row.metadata.name}`}
                          aria-expanded={expanded === id}
                          title="详情"
                          onClick={() =>
                            setExpanded(expanded === id ? undefined : id)
                          }
                        >
                          <Info size={16} /> 详情
                        </button>
                        <button
                          className="version-icon-button"
                          aria-label={`打开文件位置 ${row.metadata.name}`}
                          title="打开文件位置"
                          disabled={busy}
                          onClick={() =>
                            void perform(() =>
                              nativeLocalMods.reveal(instanceId, id),
                            )
                          }
                        >
                          <FolderOpen size={16} /> 打开文件位置
                        </button>
                        <button
                          className="version-icon-button version-danger"
                          aria-label={`删除 ${row.metadata.name}`}
                          title="删除"
                          disabled={busy || !writable}
                          onClick={() => {
                            setError("");
                            setRemoveId(id);
                          }}
                        >
                          <Trash2 size={16} /> 删除 Mod
                        </button>
                        </RowActions>
                      </div>
                    </div>
                    <Reveal open={expanded === id}>
                      <div className="version-mod-detail">
                        <p>
                          {row.file_name}
                          {row.metadata.description &&
                            ` · ${row.metadata.description}`}
                        </p>
                        {!!contained.length && (
                          <p>包含的 Mod：{contained.join("、")}</p>
                        )}
                        {!!row.metadata.authors?.length && (
                          <p>作者：{row.metadata.authors.join("、")}</p>
                        )}
                        {update && (
                          <p>
                            {updateLabels[update.state]}
                            {update.message &&
                              ` · ${update.state === "check_failed" ? getErrorMessage(update.message) : update.message}`}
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
                          <p key={issue.code}>{getErrorMessage(issue)}</p>
                        ))}
                      </div>
                    </Reveal>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </div>
      {removal && (
        <Dialog
          title="删除 Mod"
          onClose={() => {
            setRemoveId(undefined);
            setError("");
          }}
        >
          <div className="dialog-body form-stack">
            <p>将从此版本的 Mod 文件夹删除 {removal.file_name}。</p>
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
            <div className="version-actions">
              <button
                className="button"
                disabled={busy}
                onClick={() => {
                  setRemoveId(undefined);
                  setError("");
                }}
              >
                取消
              </button>
              <button
                className="button button-danger"
                disabled={busy}
                onClick={() =>
                  void perform(async () => {
                    await nativeLocalMods.remove(instanceId, removal.row_id);
                    setRemoveId(undefined);
                    setUpdates((items) =>
                      items?.filter((item) => item.row_id !== removal.row_id),
                    );
                    await reloadRows();
                  })
                }
              >
                确认删除
              </button>
            </div>
          </div>
        </Dialog>
      )}

      {reviewRow && candidate && (
        <Dialog
          title={`兼容更新 · ${reviewRow.metadata.name}`}
          onClose={closeReview}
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
              <button className="button" onClick={closeReview}>
                返回 Mod 列表
              </button>
              <button
                className="button button-primary"
                disabled={busy || !updateRequest}
                onClick={() => {
                  if (!updateRequest) return;
                  closeReview();
                  backgroundDownload(async () => {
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
