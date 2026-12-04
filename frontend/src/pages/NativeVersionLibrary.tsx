import { useWorkspace } from "../lib/personalWorkspace";
import CatalogArtwork from "../components/CatalogArtwork";
import VersionRows from "../components/VersionRows";
import { coverImage } from "../lib/coverImages";
import RowActions from "../components/RowActions";
import Dialog from "../components/Dialog";
import NativeRuntime from "../components/NativeRuntime";
import VersionPoolPicker from "../components/VersionPoolPicker";
import { useEffect, useMemo, useState } from "react";
import {
  Check,
  Download,
  FolderPlus,
  Heart,
  Play,
  House,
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
  const fallback = <img className="version-cover" src={coverImage(loader, broken)} alt="" />;
  const [cover, setCover] = useState<VersionCoverSource>();
  const id = instance?.id;
  useEffect(() => {
    let active = true;
    setCover(undefined);
    if (id) void nativeVersions.cover(id).then(value => {
      if (active) setCover(value);
    }).catch(() => {});
    return () => { active = false; };
  }, [id]);
  return id && cover
    ? <VersionArtwork packName={instance?.name} game={instance?.components.find(p => p.id === "game" || p.id === "minecraft")?.version} cover={cover} instanceId={id} loaderId={loader} />
    : fallback;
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
const versionIssueLabels: Record<string, string> = {
  unreadable_version_json: "版本文件无法读取",
  invalid_version_json: "版本文件格式异常",
  id_mismatch: "版本编号和文件夹名称不一致",
  missing_parent: "缺少父版本",
  missing_client_jar: "缺少客户端 JAR",
  unsupported_loader: "此加载器暂不支持启动",
  registration_failed: "此版本未能登记",
};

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
  packName,
  game,
  instanceId,
  loaderId,
}: {
  cover: VersionCoverSource;
  packName?: string;
  game?: string;
  instanceId?: string;
  loaderId?: string;
}) {
  const preferredSource = useWorkspace().catalog;
  if (
    (cover.kind === "player_image" || cover.kind === "custom_image") &&
    instanceId
  ) {
    return (
      <PlayerVersionCover
        key={cover.image_path}
        instanceId={instanceId}
        path={cover.image_path}
  const [exclusionsDraft, setExclusionsDraft] = useState<string>();
  const [exclusionsError, setExclusionsError] = useState("");
  const [candidateLimit, setCandidateLimit] = useState(12);
  const [ignoredScanId, setIgnoredScanId] = useState<string>();
        loaderId={loaderId}
      />
    );
  }
  const fallback = <VersionCover loaderId={cover.kind === "loader_default" ? loaderId : undefined} broken={cover.kind === "broken"} />;
  if (cover.kind === "broken" || (!packName && !cover.platform)) return fallback;
  return (
    <CatalogArtwork className="version-cover"
      project={cover.platform && {source: cover.platform.source, id: cover.platform.project_id}}
      legacyPack={packName ? { name: packName, game, preferredSource } : undefined}>
      {fallback}
    </CatalogArtwork>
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
      packName={entry.version_id}
      game={entry.minecraft_version}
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
  async function saveExclusions() {
    if (exclusionsDraft === undefined || busy) return;
    setExclusionsError("");
    const roots = exclusionsDraft.split(/\r?\n/).map(line=>line.trim()).filter(Boolean);
    setBusy(true);
    try {
      await nativeVersions.setDiscoveryExclusions(roots);
    } catch (cause) {
      setExclusionsError(getErrorMessage(cause));
      setBusy(false);
      return;
    }
    setIgnoredScanId(status?.scan_id);
    setSnapshot(undefined);
    setPoolId(ALL_INSTANCES);
    setExclusionsDraft(undefined);
    try {
      await onReload();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  const candidates = useMemo(() => {
    if (!status || status.scan_id === ignoredScanId) return [];
    const added = new Set(snapshot?.pools.map(row => row.pool.root));
    return (status.candidates ?? []).filter(path => !added.has(path));
  }, [status, snapshot, ignoredScanId]);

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
  onReload,
  onSelect,
  onViewDiagnostics,
  onEdit,
  onInstall,
  onDelete,
  onImport,
  onDownload,
}: {
  const nameCounts = new Map<string,number>();
  for (const row of currentRows) nameCounts.set(row.name,(nameCounts.get(row.name) ?? 0) + 1);
  rows: InstanceSummary[];
  instancesLoading: boolean;
  instancesError: string;
  selectedId: string;
  revision: number;
  scan: NativeVersionScan;
  onReload: () => Promise<void>;
  onSelect: (id: string) => Promise<void>;
  onViewDiagnostics: (id: string, attempt?: string) => void;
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
  const [launchTarget, setLaunchTarget] = useState<InstanceSummary>();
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

  async function addFolder(path?: string) {
    const chosen = path ?? (await nativeVersions.chooseRoot());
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
    await onReload();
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
            <button className="button" disabled={busy || scan.running || !snapshot} onClick={()=>{
              setExclusionsError("");
              setExclusionsDraft((snapshot?.excluded_roots ?? []).join("\n"));
            }}>管理扫描排除目录</button>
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
      {exclusionsDraft !== undefined && (
        <Dialog title="管理扫描排除目录" onClose={()=>setExclusionsDraft(undefined)} busy={busy}>
          <form onSubmit={event=>{event.preventDefault();void saveExclusions();}}>
            <div className="dialog-body form-stack">
              <p>排除后，此目录及子目录里的本地实例将从版本库隐藏，后续扫描也会跳过。不会删文件、存档或登记记录。</p>
              <label className="field">
                排除目录（每行一个绝对路径）
                <textarea rows={6} value={exclusionsDraft} onChange={event=>setExclusionsDraft(event.target.value)} />
              </label>
              <button type="button" className="button" onClick={async ()=>{
                try {
                  const root=await nativeVersions.chooseRoot();
                  if(root) setExclusionsDraft(old=>[old?.trim(),root].filter(Boolean).join("\n"));
                } catch(cause) {setExclusionsError(getErrorMessage(cause));}
              }}>选择文件夹</button>
              <p className="muted">移除某一行并保存，即可恢复显示。</p>
              {exclusionsError && <p className="inline-error" role="alert">{exclusionsError}</p>}
            </div>
            <footer className="dialog-footer">
              <button type="button" className="button" onClick={()=>setExclusionsDraft(undefined)} disabled={busy}>取消</button>
              <button className="button button-primary" disabled={busy}>保存排除目录</button>
            </footer>
          </form>
        </Dialog>
      )}
      {candidates.length > 0 && (
        <details className="version-scan-candidates">
          <summary>待确认的目录 · {candidates.length} 个</summary>
          <p className="muted">深度扫描只列出候选。确认是你要玩的游戏目录后，再加入版本库。</p>
          <ul>
            {candidates.slice(0,candidateLimit).map(root=>(
              <li key={root}>
                <span title={root}>{root}</span>
                <button className="button" disabled={busy} onClick={()=>void perform(()=>addFolder(root))}>加入版本库</button>
              </li>
            ))}
          </ul>
          {candidates.length > candidateLimit && <button className="button" onClick={()=>setCandidateLimit(n=>n+24)}>显示更多目录</button>}
        </details>
      )}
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
      {launchTarget && <Dialog title={`启动 ${launchTarget.name}`} onClose={() => setLaunchTarget(undefined)}>
        <div className="dialog-body"><NativeRuntime key={launchTarget.id} instance={launchTarget} compact autoStart
          onViewDiagnostics={(attempt) => { setLaunchTarget(undefined); onViewDiagnostics(launchTarget.id, attempt); }} /></div>
      </Dialog>}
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
            <FolderPlus size={16} /> 查找本机版本
          </summary>
          <div className="version-library-actions">
            <button
              className="button"
              disabled={busy}
              onClick={() => void perform(() => addFolder())}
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
                  title="查找其他 Minecraft 目录，确认后才加入版本库"
                  disabled={busy}
                  onClick={() => void perform(() => {setCandidateLimit(12);return scan.start(true);})}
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
                        {(nameCounts.get(name) ?? 0) > 1 && (instance?.game_dir || entry?.version_dir) && (
                          <small className="version-row-location" title={instance?.game_dir ?? entry?.version_dir}>
                            {instance?.game_dir ?? entry?.version_dir}
                          </small>
                        )}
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
          <div className="inline-error version-panel" role="alert">
            <p>{message}</p>
            {(instancesError || poolError) && (
              <button className="button" disabled={busy} onClick={() => void perform(onReload)}>
                重新读取版本库
              </button>
            )}
          </div>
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
              </summary>
              <VersionRows items={entries} itemKey={row => row.id ?? row.entry!.version_dir}
                render={({ id, instance, name, subtitle, entry, pending }) => (
                  <div
                    key={id ?? entry?.version_dir}
                    className={`version-row${id && selectedId === id ? " selected" : ""}`}
                  >
                    <button
                      className="version-row-select"
                      title={
                        id && category !== "broken"
                          ? "打开实例详情"
                          : undefined
                      }
                      disabled={!id || busy || category === "broken"}
                      onClick={() => id && onEdit(id)}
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
                          <span>{name}</span>
                          {id && selectedId === id && <span className="version-home-mark"><Check size={13} />首页游戏</span>}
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
                          <small className="version-row-issue" key={issue.code} title={issue.message}>
                            {versionIssueLabels[issue.code] ?? "版本文件需要检查"}
                          </small>
                        ))}
                      </span>
                    </button>
                    {id && (
                      <div className="version-row-actions">
                        {category !== "broken" && instance?.installed && !entry?.issues?.some(issue=>issue.code === "missing_client_jar" || issue.code === "unsupported_loader") && <button className="button row-play" aria-label={`启动 ${name}`}
                            title="启动这份游戏" onClick={() => setLaunchTarget(instance)}><Play size={15} />启动</button>}
                        {pending && (
                          <button
                            className="button"
                            disabled={busy}
                            onClick={() => void perform(() => onInstall(id))}
                          >
                            继续安装
                          </button>
                        )}
                        <RowActions name={name}>
                          {category !== "broken" && <button title="设为首页并前往" aria-label={`设为首页游戏 ${name}`}
                            aria-pressed={selectedId === id} disabled={busy}
                            onClick={() => void perform(() => onSelect(id))}><House size={16} />设为首页并前往</button>}
                        <button
                          className="version-danger"
                          aria-label={`删除 ${name}`}
                          title="删除版本"
                          onClick={() => onDelete(id)}
                        >
                          <Trash2 size={16} /> 删除游戏
                        </button>
                        <button
                          aria-label={`设置 ${name}`}
                          title="版本设置"
                          onClick={() => onEdit(id)}
                        >
                          <Settings size={16} /> 实例设置
                        </button>
                        </RowActions>
                      </div>
                    )}
                  </div>
                )} />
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
