import VersionPoolPicker from "../components/VersionPoolPicker";
import { useEffect, useMemo, useState } from "react";
import {
  ChevronDown,
  Download,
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
  type VersionPoolList,
  type LocalVersionEntry,
  type VersionCategory,
  type VersionCoverSource,
} from "../lib/nativeVersionsGateway";
import type { NativeVersionScan } from "../lib/useNativeVersionScan";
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

export function DiskVersionCover({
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

const ALL_INSTANCES = "all";
const MANAGED_INSTANCES = "managed";

type LibraryRow = {
  id?: string;
  instance?: InstanceSummary;
  entry?: LocalVersionEntry;
  name: string;
  subtitle: string;
  pending: boolean;
  category: VersionCategory;
};

function registeredRow(
  instance: InstanceSummary,
  entry: LocalVersionEntry | undefined,
): LibraryRow {
  return {
    id: instance.id,
    instance,
    entry,
    name: instance.name,
    subtitle: versionSubtitle(instance),
    pending: instance.source.id !== "local-version" && !instance.installed,
    category:
      entry?.category ??
      (instance.components.some((part) => part.id !== "game")
        ? "mod_capable"
        : "vanilla"),
  };
}

function folderRow(entry: LocalVersionEntry): LibraryRow {
  const loader =
    entry.loader === "standard"
      ? "原版"
      : entry.loader &&
        [loaderLabel(entry.loader), entry.loader_version]
          .filter(Boolean)
          .join(" ");
  return {
    id: entry.instance_id,
    entry,
    name: entry.display_name,
    subtitle: [
      entry.minecraft_version && "Minecraft " + entry.minecraft_version,
      loader,
    ]
      .filter(Boolean)
      .join(" · "),
    pending: false,
    category: entry.category,
  };
}

export default function NativeVersionLibrary({
  rows,
  instancesLoading,
  instancesError,
  selectedId,
  revision,
  scan,
  onRootAdded,
  onSelect,
  onEdit,
  onInstall,
  onDelete,
  onImport,
  onDownload,
}: {
  rows: InstanceSummary[];
  instancesLoading: boolean;
  instancesError: string;
  selectedId: string;
  revision: number;
  scan: NativeVersionScan;
  onRootAdded: () => Promise<void>;
  onSelect: (id: string) => Promise<void>;
  onEdit: (id: string) => void;
  onInstall: (id: string) => Promise<void>;
  onDelete: (id: string) => void;
  onImport: () => void;
  onDownload: () => void;
}) {
  const [snapshot, setSnapshot] = useState<VersionPoolList>();
  const [poolId, setPoolId] = useState(ALL_INSTANCES);
  const [query, setQuery] = useState("");
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [error, setError] = useState("");
  const [poolError, setPoolError] = useState("");
  const [busy, setBusy] = useState(false);
  const { status } = scan;

  useEffect(() => {
    let active = true;
    void nativeVersions.list().then(
      (result) => {
        if (!active) return;
        setSnapshot(result);
        setPoolError("");
      },
      (cause) => {
        if (active) setPoolError("版本池读取失败。" + getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [revision]);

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
    setFavoritesOnly(false);
    setPoolId(
      result.pool.kind === "managed" ? MANAGED_INSTANCES : result.pool.pool_id,
    );
    // A newly registered folder is also used by Home, Java and launch.
    await onRootAdded().catch(() => {});
  }

  const pools = useMemo(() => {
    const byId = new Map(
      snapshot?.pools?.map((item) => [item.pool.pool_id, item]),
    );
    if (status?.state === "scanning") {
      // Persisted pools include the saved overrides. Preview newly found roots
      // while the scanner is running, then reload the registry when it settles.
      for (const item of status.pools) {
        if (!byId.has(item.pool.pool_id)) byId.set(item.pool.pool_id, item);
      }
    }
    return [...byId.values()];
  }, [snapshot, status]);
  const { allRows, managedRows } = useMemo(() => {
    const entries = new Map<string, LocalVersionEntry>();
    for (const pool of pools) {
      for (const entry of pool.versions) {
        if (entry.instance_id) entries.set(entry.instance_id, entry);
      }
    }
    const allRows = rows.map((instance) =>
      registeredRow(instance, entries.get(instance.id)),
    );
    return {
      allRows,
      managedRows: allRows.filter(
        ({ instance }) => instance?.source.id !== "local-version",
      ),
    };
  }, [pools, rows]);
  const search = query.trim().toLowerCase();
  const sources = [
    {
      id: ALL_INSTANCES,
      name: "全部实例",
      count: allRows.length,
    },
    {
      id: MANAGED_INSTANCES,
      name: "YLMCL 管理版本",
      count: managedRows.length,
    },
    ...pools
      .filter(({ pool }) => pool.kind === "discovered")
      .map(({ pool, versions }) => ({
        id: pool.pool_id,
        name: pool.name,
        root: pool.root,
        count: versions.length,
      })),
  ];
  const current = sources.find((source) => source.id === poolId) ?? sources[0];
  const currentFolder = pools.find(({ pool }) => pool.pool_id === current.id);
  const currentRows =
    current.id === ALL_INSTANCES
      ? allRows
      : current.id === MANAGED_INSTANCES
        ? managedRows
        : (currentFolder?.versions.map(folderRow) ?? []);
  const visibleRows = currentRows.filter(
    ({ name, subtitle, entry }) =>
      (!search || (name + " " + subtitle).toLowerCase().includes(search)) &&
      (!favoritesOnly || entry?.favorite),
  );
  const loading = instancesLoading && !currentFolder;
  const message =
    error || scan.error || status?.error || instancesError || poolError;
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
        </div>
        <div className="version-library-actions">
          <button className="button" onClick={onImport}>
            <PackagePlus size={16} /> 导入整合包
          </button>
          <button className="button button-primary" onClick={onDownload}>
            <Download size={16} /> 下载游戏
          </button>
        </div>
      </header>
      <div className="version-library-toolbar">
        <VersionPoolPicker
          pools={sources}
          current={current}
          onSelect={(id) => {
            if (id !== current.id) setQuery("");
            setPoolId(id);
          }}
        />
        <div className="version-search version-library-search">
          <Search size={17} aria-hidden="true" />
          <input
            data-page-search
            aria-label="查找版本"
            placeholder={
              current.id === ALL_INSTANCES ? "搜索全部实例" : "搜索当前版本池"
            }
            value={query}
            onChange={(event) => setQuery(event.target.value)}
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
        <button
          className="button version-favorite-filter"
          aria-pressed={favoritesOnly}
          onClick={() => setFavoritesOnly((value) => !value)}
        >
          <Heart size={16} aria-hidden="true" /> 仅收藏
        </button>
      </div>
      <div className="version-directory-tools">
        <details>
          <summary>
            <FolderPlus size={16} /> 查找本机版本 <ChevronDown size={14} />
          </summary>
          <div className="version-library-actions">
            <button
              className="button"
              disabled={busy}
              onClick={() => void perform(addFolder)}
            >
              <FolderPlus size={16} /> 添加已有文件夹
            </button>
            {!scan.running && (
              <>
                <button
                  className="button"
                  disabled={busy}
                  onClick={() => void perform(() => scan.start(false))}
                >
                  <RefreshCw size={18} /> 扫描已知目录
                </button>
                <button
                  className="button"
                  title="扫描固定磁盘，查找其他 Minecraft 目录"
                  disabled={busy}
                  onClick={() => void perform(() => scan.start(true))}
                >
                  深度扫描
                </button>
              </>
            )}
          </div>
        </details>
        {scan.running && (
          <button
            className="button"
            disabled={busy || scan.cancelling}
            onClick={() => void perform(scan.cancel)}
          >
            <X size={18} /> {scan.cancelling ? "正在取消…" : "取消扫描"}
          </button>
        )}
      </div>
      <div className="version-library-meta">
        <span>
          {search || favoritesOnly
            ? "筛选结果"
            : current.id === ALL_INSTANCES
              ? "已登记"
              : "当前版本池"}
          {!loading &&
            (!instancesError || currentFolder || currentRows.length > 0) && (
              <strong>{visibleRows.length} 个版本</strong>
            )}
        </span>
        {status && (
          <p className="version-scan-status" role="status">
            {
              {
                scanning: "扫描中",
                completed: "扫描完成",
                cancelled: "扫描已取消",
                failed: "扫描失败",
              }[status.state]
            }
            {" · "}
            {status.scope === "fixed_volumes" ? "固定磁盘" : "已知目录"}
            {" · "}
            {status.directories_visited} 个目录
            {status.current && (
              <small title={status.current}>{status.current}</small>
            )}
          </p>
        )}
      </div>
      <div className="version-groups page-enter" key={current.id}>
        {message && (
          <p className="inline-error version-panel" role="alert">
            {message}
          </p>
        )}
        {loading && <p role="status">正在读取版本库…</p>}
        {!loading && !visibleRows.length && !instancesError && (
          <div className="version-panel version-empty">
            <p>
              {search
                ? "没有匹配的版本。可以试试游戏版本号或加载器名称。"
                : favoritesOnly
                  ? "此目录没有已收藏的版本。"
                  : current.id === ALL_INSTANCES
                    ? "暂无已登记的实例。可以添加已有文件夹或下载游戏。"
                    : "此目录暂无版本。"}
            </p>
            {(search || favoritesOnly) && (
              <button
                className="text-button"
                onClick={() => {
                  setQuery("");
                  setFavoritesOnly(false);
                }}
              >
                清除筛选
              </button>
            )}
          </div>
        )}
        {groups.map(([category, label]) => {
          const entries = visibleRows.filter(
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
                entries.length === visibleRows.length
              }
            >
              <summary>
                <span>
                  {label} <small>({entries.length})</small>
                </span>
                <ChevronDown size={18} aria-hidden="true" />
              </summary>
              {entries.map(
                ({ id, instance, name, subtitle, entry, pending }) => (
                  <div
                    key={id ?? entry?.version_dir}
                    className={`version-row${id && selectedId === id ? " selected" : ""}`}
                  >
                    <button
                      className="version-row-select"
                      title={
                        id && category !== "broken"
                          ? "设为当前实例并返回开始游戏"
                          : undefined
                      }
                      aria-pressed={!!id && selectedId === id}
                      disabled={!id || busy || category === "broken"}
                      onClick={() => id && void perform(() => onSelect(id))}
                    >
                      {entry ? (
                        <DiskVersionCover
                          key={revision}
                          entry={entry}
                          managedId={id}
                        />
                      ) : (
                        <VersionCover instance={instance} />
                      )}
                      <span className="version-row-copy">
                        <strong
                          title={entry?.version_dir ?? instance?.game_dir}
                        >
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
                          {pending && (subtitle ? " · 待安装" : "待安装")}
                        </small>
                        {entry?.description && (
                          <small>{entry.description}</small>
                        )}
                        {entry?.issues?.map((issue) => (
                          <small className="version-row-issue" key={issue.code}>
                            {getErrorMessage(issue)}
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
                            onClick={() => void perform(() => onInstall(id))}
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
        })}
        {snapshot?.issues?.length || status?.issues?.length ? (
          <details className="version-panel version-diagnostics">
            <summary>部分位置未能读取</summary>
            <ul>
              {[...(snapshot?.issues ?? []), ...(status?.issues ?? [])].map(
                (issue) => (
                  <li key={issue.path + issue.message}>
                    <code>{issue.path}</code>
                    <p>{issue.message}</p>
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
