import Reveal from "../components/Reveal";
import { useEffect, useState } from "react";
import {
  Box,
  ChevronDown,
  Download,
  Folder,
  FolderOpen,
  FolderPlus,
  Heart,
  PackagePlus,
  RefreshCw,
  Search,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  startNativeVersionDiscovery,
  type VersionPoolList,
  type VersionPoolSnapshot,
  type LocalVersionEntry,
  type VersionCoverSource,
  type VersionScanStatus,
} from "../lib/nativeVersionsGateway";
import { loaderLabel } from "../lib/resourcePresentation";
import "./local-versions.css";

export function VersionCover({
  instance,
  loaderId,
  broken = false,
}: {
  instance?: InstanceSummary;
  loaderId?: string;
  broken?: boolean;
}) {
  const loader =
    loaderId ?? instance?.components.find((part) => part.id !== "game")?.id;
  if (loader && !broken) {
    return (
      <svg className="version-cover" viewBox="0 0 40 40" aria-hidden="true">
        {loader === "fabric" ? (
          <>
            <path fill="#6f493a" d="M5 9l18-5 12 9-3 18-17 5-10-8Z" />
            <path fill="#e8d4ad" d="M7 8l17-4 12 9-4 7-15 5-10-8Z" />
            <path fill="#a97958" d="M7 17l10 8 15-5v8l-16 6-9-8Z" />
            <path
              fill="none"
              stroke="#f6e4be"
              strokeWidth="2"
              d="m11 20 6 5 10-3m-17 3 7 6 12-4"
            />
          </>
        ) : loader === "quilt" ? (
          <>
            <rect x="4" y="4" width="32" height="32" rx="6" fill="#59438f" />
            <path fill="#e2c4ff" d="M10 10h9v9h-9zm11 11h9v9h-9z" />
            <path fill="#a985dc" d="M21 10h9v9h-9zm-11 11h9v9h-9z" />
            <path d="m25 24 9 9" stroke="#e2c4ff" strokeWidth="3" />
          </>
        ) : loader === "neoforge" ? (
          <>
            <path fill="#ac552b" d="M5 7l13 8h4l13-8-2 18-13 11L7 25Z" />
            <path fill="#f4a754" d="M6 7l14 13L34 7l-2 16-12 9-12-9Z" />
            <path
              fill="#50352c"
              d="M10 18l8 6-6-2zm20 0-8 6 6-2zm-13 9h6l-3 4z"
            />
          </>
        ) : (
          <>
            <path
              fill="#313b49"
              d="M4 9l11-3 20 5v6l-10 5-2 6 9 2v4l-17 4-9-4v-5l8-4-1-6-9-4Z"
            />
            <path
              fill="#8191a3"
              d="M4 9l11-3 20 5-12 6-19-3zm2 20 8-4 9 3 9 2-17 4z"
            />
            <path fill="#536170" d="M4 14l19 3 12-6v6l-10 5-2 6-9-3-1-6Z" />
          </>
        )}
      </svg>
    );
  }
  return (
    <svg className="version-cover" viewBox="0 0 40 40" aria-hidden="true">
      <path fill={broken ? "#f34031" : "#c28651"} d="M20 3 37 12 20 21 3 12Z" />
      <path fill={broken ? "#af201c" : "#9d5e34"} d="M3 12l17 9v17L3 29Z" />
      <path fill={broken ? "#801319" : "#6f452d"} d="M20 21l17-9v17l-17 9Z" />
      <path
        fill="none"
        stroke={broken ? "#ff7350" : "#593921"}
        strokeWidth="1.6"
        d="m9 9 17 9M14 6l17 9M9 15l17-9m-12 12 17-9"
      />
      <path
        fill="none"
        stroke={broken ? "#d53525" : "#dcab71"}
        strokeWidth="2.4"
        d="m6 19 11 6m-9-5v9m6-6v10m9-8 11-6m-8 5v8m5-11v8"
      />
      <path
        fill={broken ? "#780e15" : "#533624"}
        d="m4 27 16 8 16-8v2l-16 9-16-9Z"
      />
    </svg>
  );
}

function PlayerVersionCover({
  instanceId,
  path,
  loaderId,
}: {
  instanceId: string;
  path: string;
  loaderId?: string;
}) {
  const [src, setSrc] = useState("");
  useEffect(() => {
    let active = true;
    let url: string | undefined;
    void nativeVersions
      .readCover(instanceId, path)
      .then((bytes) => {
        if (!active) return;
        // PCL's Logo.png can contain a JPEG or GIF. The service accepts only
        // raster headers and the image decoder reads the actual format.
        url = URL.createObjectURL(new Blob([bytes]));
        setSrc(url);
      })
      .catch(() => {});
    return () => {
      active = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [instanceId, path]);

  return src ? (
    <img
      className="version-cover"
      src={src}
      alt=""
      onError={() => setSrc("")}
    />
  ) : (
    <VersionCover loaderId={loaderId} />
  );
}

export function VersionArtwork({
  cover,
  instanceId,
  loaderId,
}: {
  cover: VersionCoverSource;
  instanceId?: string;
  loaderId?: string;
}) {
  if (
    (cover.kind === "player_image" || cover.kind === "custom_image") &&
    instanceId
  ) {
    return (
      <PlayerVersionCover
        key={cover.image_path}
        instanceId={instanceId}
        path={cover.image_path}
        loaderId={loaderId}
      />
    );
  }
  return (
    <VersionCover
      loaderId={cover.kind === "loader_default" ? loaderId : undefined}
      broken={cover.kind === "broken"}
    />
  );
}

function DiskVersionCover({
  entry,
  managedId,
}: {
  entry: LocalVersionEntry;
  managedId?: string;
}) {
  return (
    <VersionArtwork
      cover={entry.cover}
      instanceId={entry.instance_id ?? managedId}
      loaderId={entry.loader === "standard" ? undefined : entry.loader}
    />
  );
}

export function versionSubtitle(instance: InstanceSummary) {
  return instance.components
    .map(({ id, version }) =>
      id === "game" ? `Minecraft ${version}` : `${loaderLabel(id)} ${version}`,
    )
    .join(" · ");
}

function mergePools(
  registered: VersionPoolSnapshot[],
  scanned: VersionPoolSnapshot[],
) {
  const pools = new Map(registered.map((item) => [item.pool.pool_id, item]));
  for (const item of scanned) {
    const previous = pools.get(item.pool.pool_id);
    if (
      !previous ||
      item.pool.kind === "managed" ||
      (item.pool.last_scan_unix_ms ?? 0) >=
        (previous.pool.last_scan_unix_ms ?? 0)
    ) {
      pools.set(item.pool.pool_id, item);
    }
  }
  return pools;
}

export default function NativeVersionLibrary({
  rows,
  selectedId,
  revision,
  onSelect,
  onEdit,
  onInstall,
  onDelete,
  onImport,
  onDownload,
}: {
  rows: InstanceSummary[];
  selectedId: string;
  revision: number;
  onSelect: (id: string) => Promise<void>;
  onEdit: (id: string) => void;
  onInstall: (id: string) => Promise<void>;
  onDelete: (id: string) => void;
  onImport: () => void;
  onDownload: () => void;
}) {
  const [snapshot, setSnapshot] = useState<VersionPoolList>();
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [searchExpanded, setSearchExpanded] = useState<Record<string, boolean>>(
    {},
  );
  const [scanId, setScanId] = useState("");
  const [scan, setScan] = useState<VersionScanStatus>();
  const [query, setQuery] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const running = Boolean(scanId);

  useEffect(() => {
    let active = true;
    void startNativeVersionDiscovery()
      .catch(() => {})
      .then(() => nativeVersions.list())
      .then(
        (result) => {
          if (!active) return;
          setSnapshot(result);
          setScan(result.active_scan);
          setScanId(
            result.active_scan?.state === "scanning"
              ? result.active_scan.scan_id
              : "",
          );
        },
        (cause) => {
          if (active) setError(getErrorMessage(cause));
        },
      );
    return () => {
      active = false;
    };
  }, [revision]);

  useEffect(() => {
    if (!scanId) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const result = await nativeVersions.status(scanId);
        if (!active) return;
        setScan(result);
        if (result.state === "scanning") {
          timer = setTimeout(poll, 750);
          return;
        }
        setSnapshot(
          (previous) =>
            previous && {
              ...previous,
              pools: [...mergePools(previous.pools, result.pools).values()],
            },
        );
        setScanId("");
        setCancelling(false);
      } catch (cause) {
        if (!active) return;
        setError(getErrorMessage(cause));
        setScanId("");
        setCancelling(false);
      }
    }
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [scanId]);

  async function perform(action: () => Promise<void>) {
    setError("");
    setBusy(true);
    try {
      await action();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  async function addFolder() {
    const chosen = await nativeVersions.chooseRoot();
    if (!chosen) return;
    const result = await nativeVersions.add(chosen);
    setSnapshot((previous) => ({
      ...previous,
      pools: [
        ...(previous?.pools ?? []).filter(
          (item) => item.pool.pool_id !== result.pool.pool_id,
        ),
        result,
      ],
    }));
    setQuery("");
    setExpanded((previous) => ({ ...previous, [result.pool.pool_id]: true }));
  }

  const pools = mergePools(
    snapshot?.pools ?? [],
    scan?.scan_id === scanId ? scan.pools : [],
  );
  const folders = [...pools.values()].filter(
    (item) => item.pool.kind === "discovered",
  );
  const defaultPoolId =
    folders.find((item) =>
      item.versions.some((row) => row.instance_id === selectedId),
    )?.pool.pool_id ??
    (rows.length ? "managed" : (folders[0]?.pool.pool_id ?? "managed"));
  const managedRows = rows.map((instance) => {
    const entries = pools.get(instance.id)?.versions;
    const entry = entries?.find((item) => item.instance_id === instance.id);
    return {
      id: instance.id,
      name: instance.name,
      subtitle: versionSubtitle(instance),
      entry,
      cover: entry ? (
        <DiskVersionCover
          key={revision}
          entry={entry}
          managedId={instance.id}
        />
      ) : (
        <VersionCover instance={instance} />
      ),
      pending: !instance.installed,
      category:
        entry?.category ??
        (instance.components.some((part) => part.id !== "game")
          ? "mod_capable"
          : "vanilla"),
    };
  });
  const search = query.trim().toLowerCase();
  const match = (row: { name: string; subtitle: string }) =>
    (row.name + " " + row.subtitle).toLowerCase().includes(search);
  const sources = [
    {
      id: "managed",
      name: "YLMCL 管理版本",
      root: undefined,
      versions: managedRows.filter(match),
    },
    ...folders.map(({ pool, versions }) => ({
      id: pool.pool_id,
      name: pool.name,
      root: pool.root,
      versions: versions
        .map((entry) => ({
          id: entry.instance_id,
          name: entry.display_name,
          subtitle: [
            entry.minecraft_version && "Minecraft " + entry.minecraft_version,
            entry.loader === "standard"
              ? "原版"
              : entry.loader &&
                [loaderLabel(entry.loader), entry.loader_version]
                  .filter(Boolean)
                  .join(" "),
          ]
            .filter(Boolean)
            .join(" · "),
          entry,
          cover: <DiskVersionCover key={revision} entry={entry} />,
          pending: false,
          category: entry.category,
        }))
        .filter(match),
    })),
  ].filter((source) => !search || source.versions.length);
  const groups = [
    ["mod_capable", "可安装 Mod"],
    ["vanilla", "原版"],
    ["broken", "错误版本"],
  ] as const;

  return (
    <section
      className="version-library"
      aria-labelledby="version-library-title"
    >
      <header className="native-page-heading version-library-heading">
        <div>
          <h1 id="version-library-title">游戏实例</h1>
          <p>从本机目录选择、启动或管理你的 Minecraft 版本。</p>
        </div>
        <div className="native-page-actions">
          <button className="button" onClick={onImport}>
            <PackagePlus size={16} /> 导入整合包
          </button>
          <button className="button button-primary" onClick={onDownload}>
            <Download size={16} /> 下载游戏
          </button>
        </div>
      </header>
      <div className="version-library-toolbar">
        <div className="version-search version-library-search">
          <Search size={17} aria-hidden="true" />
          <input
            aria-label="查找版本"
            placeholder="搜索所有目录中的版本"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setSearchExpanded({});
            }}
          />
          {query && (
            <button
              type="button"
              className="version-icon-button"
              aria-label="清除搜索"
              onClick={() => setQuery("")}
            >
              <X size={15} />
            </button>
          )}
        </div>
        <div className="version-library-actions">
          <button
            className="button"
            disabled={busy}
            onClick={() => void perform(addFolder)}
          >
            <FolderPlus size={16} /> 添加已有文件夹
          </button>
          {running ? (
            <button
              className="button"
              disabled={busy || cancelling}
              onClick={() =>
                void perform(async () => {
                  setCancelling(true);
                  try {
                    await nativeVersions.cancel(scanId);
                  } catch (cause) {
                    setCancelling(false);
                    throw cause;
                  }
                })
              }
            >
              <X size={18} /> {cancelling ? "正在取消…" : "取消扫描"}
            </button>
          ) : (
            <button
              className="button"
              disabled={busy || !snapshot}
              onClick={() =>
                void perform(async () => {
                  const result = await nativeVersions.start();
                  setScanId(result.scan_id);
                })
              }
            >
              <RefreshCw size={18} /> 扫描本机
            </button>
          )}
        </div>
      </div>
      <div className="version-library-meta">
        <span>
          {search ? "匹配目录" : "实例目录"} <strong>{sources.length}</strong>
        </span>
        {scan && (
          <p className="version-scan-status" role="status">
            {
              {
                scanning: "扫描中",
                completed: "扫描完成",
                cancelled: "扫描已取消",
                failed: "扫描失败",
              }[scan.state]
            }
            {" · "}
            {scan.directories_visited} 个目录
            {scan.current && <small title={scan.current}>{scan.current}</small>}
          </p>
        )}
      </div>
      <div className="version-groups">
        {(error || scan?.error) && (
          <p className="inline-error version-panel" role="alert">
            {error || scan?.error}
          </p>
        )}
        {!snapshot && !error && <p role="status">正在读取版本库…</p>}
        {snapshot && !sources.length && (
          <p className="version-panel version-empty">
            没有匹配的版本。可以试试游戏版本号或加载器名称。
          </p>
        )}
        {snapshot &&
          sources.map((source) => {
            const open = search
              ? (searchExpanded[source.id] ?? true)
              : (expanded[source.id] ?? source.id === defaultPoolId);
            const Icon = source.root ? (open ? FolderOpen : Folder) : Box;
            const panelId = "version-source-" + encodeURIComponent(source.id);
            return (
              <section className="version-source" key={source.id}>
                <button
                  type="button"
                  className="version-source-toggle"
                  aria-expanded={open}
                  aria-controls={panelId}
                  onClick={() =>
                    (search ? setSearchExpanded : setExpanded)((previous) => ({
                      ...previous,
                      [source.id]: !open,
                    }))
                  }
                >
                  <Icon size={21} aria-hidden="true" />
                  <span className="version-source-name">
                    <strong>{source.name}</strong>
                    {source.root && (
                      <small title={source.root}>{source.root}</small>
                    )}
                  </span>
                  <small className="version-source-count">
                    {source.versions.length} 个版本
                  </small>
                  <ChevronDown size={16} aria-hidden="true" />
                </button>
                <Reveal
                  id={panelId}
                  open={open}
                  className="version-source-body"
                >
                  {source.versions.length ? (
                    groups.map(([category, label]) => {
                      const entries = source.versions.filter(
                        (row) => row.category === category,
                      );
                      if (!entries.length) return null;
                      return (
                        <details
                          key={category + Boolean(search)}
                          className="version-panel version-group"
                          open={
                            Boolean(search) ||
                            category !== "broken" ||
                            entries.length === source.versions.length
                          }
                        >
                          <summary>
                            <span>
                              {label} <small>({entries.length})</small>
                            </span>
                            <ChevronDown size={18} aria-hidden="true" />
                          </summary>
                          {entries.map(
                            ({ id, name, subtitle, entry, cover, pending }) => (
                              <div
                                key={id ?? entry?.version_id}
                                className={`version-row${id && selectedId === id ? " selected" : ""}`}
                              >
                                <button
                                  className="version-row-select"
                                  aria-pressed={!!id && selectedId === id}
                                  disabled={
                                    !id || busy || category === "broken"
                                  }
                                  onClick={() =>
                                    id && void perform(() => onSelect(id))
                                  }
                                >
                                  {cover}
                                  <span className="version-row-copy">
                                    <strong>
                                      {name}
                                      {entry?.favorite && (
                                        <Heart
                                          className="version-favorite"
                                          size={14}
                                          fill="currentColor"
                                          aria-label="已收藏"
                                        />
                                      )}
                                    </strong>
                                    <small>
                                      {subtitle}
                                      {pending &&
                                        (subtitle ? " · 待安装" : "待安装")}
                                    </small>
                                    {entry?.description && (
                                      <small>{entry.description}</small>
                                    )}
                                    {entry?.issues?.map((issue) => (
                                      <small
                                        className="version-row-issue"
                                        key={issue.code}
                                      >
                                        {issue.message}
                                      </small>
                                    ))}
                                  </span>
                                </button>
                                {id && (
                                  <div className="version-row-actions">
                                    {pending && (
                                      <button
                                        className="button"
                                        disabled={busy}
                                        onClick={() =>
                                          void perform(() => onInstall(id))
                                        }
                                      >
                                        继续安装
                                      </button>
                                    )}
                                    <button
                                      className="version-icon-button version-danger"
                                      aria-label={`删除 ${name}`}
                                      title="删除版本"
                                      onClick={() => onDelete(id)}
                                    >
                                      <Trash2 size={17} />
                                    </button>
                                    <button
                                      className="version-icon-button"
                                      aria-label={`设置 ${name}`}
                                      title="版本设置"
                                      onClick={() => onEdit(id)}
                                    >
                                      <Settings size={19} />
                                    </button>
                                  </div>
                                )}
                              </div>
                            ),
                          )}
                        </details>
                      );
                    })
                  ) : (
                    <p className="version-empty">此目录暂无版本。</p>
                  )}
                </Reveal>
              </section>
            );
          })}
        {snapshot?.issues?.length || scan?.issues?.length ? (
          <details className="version-panel version-diagnostics">
            <summary>部分位置未能读取</summary>
            <ul>
              {[...(snapshot?.issues ?? []), ...(scan?.issues ?? [])].map(
                (issue) => (
                  <li key={issue.path + issue.message}>
                    {issue.path} · {issue.message}
                  </li>
                ),
              )}
            </ul>
          </details>
        ) : null}
      </div>
    </section>
  );
}
