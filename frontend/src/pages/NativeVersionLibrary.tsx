import { useEffect, useState } from "react";
import {
  Box,
  FolderPlus,
  RefreshCw,
  Settings2,
  Trash2,
  Wrench,
} from "lucide-react";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import { describeInstanceComponents } from "../lib/instanceDisplay";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  startNativeVersionDiscovery,
  type VersionPoolList,
  type VersionPoolSnapshot,
  type VersionCategory,
  type LocalVersionEntry,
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
  const colors: Record<string, string> = {
    fabric: "#c2a983",
    forge: "#626c79",
    neoforge: "#ce834d",
    quilt: "#9771a8",
  };
  const color = broken
    ? "#bc3934"
    : loader
      ? (colors[loader] ?? "#778e82")
      : "#a47543";
  // Original YLMCL vector motifs, drawn for the managed version list.
  return (
    <svg className="version-cover" viewBox="0 0 32 32" aria-hidden="true">
      <path fill={color} d="M16 2 29 9v14l-13 7L3 23V9Z" />
      <path fill="#000" opacity=".22" d="M16 16 29 9v14l-13 7Z" />
      <path fill="#fff" opacity=".26" d="M16 2 29 9l-13 7L3 9Z" />
      {loader ? (
        <path
          fill="#fff"
          opacity=".8"
          d="m11 8 5-3 5 3-5 3Zm7 10 8-4v2l-8 4Z"
        />
      ) : (
        <path
          stroke="#513720"
          strokeWidth="1.4"
          fill="none"
          d="m8 7 13 7m-8-10 13 7M8 12l13-7m-8 10 13-7M6 14v7m6-4v7m8-5v7m6-10v7"
        />
      )}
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
        const type = path.endsWith(".png")
          ? "image/png"
          : path.endsWith(".webp")
            ? "image/webp"
            : "image/jpeg";
        url = URL.createObjectURL(new Blob([bytes], { type }));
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

function DiskVersionCover({
  entry,
  managedId,
}: {
  entry: LocalVersionEntry;
  managedId?: string;
}) {
  const id = entry.instance_id ?? managedId;
  const loaderId = entry.loader === "standard" ? undefined : entry.loader;
  if (entry.cover.kind === "player_image" && id) {
    return (
      <PlayerVersionCover
        key={entry.cover.image_path}
        instanceId={id}
        path={entry.cover.image_path}
        loaderId={loaderId}
      />
    );
  }
  return (
    <VersionCover
      loaderId={entry.cover.kind === "loader_default" ? loaderId : undefined}
      broken={entry.cover.kind === "broken"}
    />
  );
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
  query,
  selectedId,
  onSelect,
  onEdit,
  onInstall,
  onDelete,
}: {
  rows: InstanceSummary[];
  query: string;
  selectedId?: string;
  onSelect: (id: string) => void;
  onEdit: (id: string) => void;
  onInstall: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  const [snapshot, setSnapshot] = useState<VersionPoolList>();
  const [poolId, setPoolId] = useState("");
  const [scanId, setScanId] = useState("");
  const [scan, setScan] = useState<VersionScanStatus>();
  const [path, setPath] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const running = Boolean(scanId);
  const titles: Record<VersionCategory, string> = {
    mod_capable: "可安装 Mod",
    vanilla: "原版",
    broken: "错误版本",
  };
  useEffect(() => {
    let active = true;
    void startNativeVersionDiscovery()
      .catch(() => {})
      .then(() => nativeVersions.list())
      .then(
        (result) => {
          if (!active) return;
          setSnapshot(result);
          if (result.active_scan) {
            setScan(result.active_scan);
            if (result.active_scan.state === "scanning")
              setScanId(result.active_scan.scan_id);
          }
        },
        (cause) => {
          if (active) setError(getErrorMessage(cause));
        },
      );
    return () => {
      active = false;
    };
  }, []);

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

  async function register(path: string) {
    const result = await nativeVersions.add(path);
    setSnapshot((previous) => ({
      ...previous,
      pools: [
        ...(previous?.pools ?? []).filter(
          (item) => item.pool.pool_id !== result.pool.pool_id,
        ),
        result,
      ],
    }));
    setPoolId(result.pool.pool_id);
    setPath("");
  }

  const pools = mergePools(
    snapshot?.pools ?? [],
    scan?.scan_id === scanId ? scan.pools : [],
  );
  const pool = pools.get(poolId);
  const managed =
    pool?.pool.kind === "managed"
      ? rows.find((row) => row.id === poolId)
      : undefined;
  const localRows =
    pool?.versions.filter((row) =>
      [row.display_name, row.minecraft_version, row.loader].some((part) =>
        part?.toLowerCase().includes(query.trim().toLowerCase()),
      ),
    ) ?? [];

  return (
    <div className="version-library">
      <aside className="version-pools" aria-label="版本池">
        <h3>版本池</h3>
        <button
          className="button version-pool-current"
          aria-pressed={!poolId}
          onClick={() => setPoolId("")}
        >
          <Box size={16} /> YLMCL 管理版本
        </button>
        {[...pools.values()].map(({ pool: item }) => (
          <button
            key={item.pool_id}
            className="button version-pool-current"
            aria-pressed={poolId === item.pool_id}
            onClick={() => setPoolId(item.pool_id)}
          >
            <span>
              {item.name}
              <small>{item.root}</small>
            </span>
          </button>
        ))}
        <div className="version-actions">
          <button
            className="button"
            disabled={!snapshot || busy || running}
            onClick={() =>
              void perform(async () => {
                const result = await nativeVersions.start();
                setScanId(result.scan_id);
              })
            }
          >
            <RefreshCw size={15} /> 扫描本机
          </button>
          {running && (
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
              {cancelling ? "正在取消…" : "取消扫描"}
            </button>
          )}
        </div>
        <button
          className="button"
          disabled={busy || !snapshot}
          onClick={() =>
            void perform(async () => {
              const chosen = await nativeVersions.chooseRoot();
              if (chosen) await register(chosen);
            })
          }
        >
          <FolderPlus size={15} /> 添加已有文件夹
        </button>
        <details>
          <summary>输入目录路径</summary>
          <form
            className="form-stack"
            onSubmit={(event) => {
              event.preventDefault();
              if (path.trim()) void perform(() => register(path.trim()));
            }}
          >
            <label className="field">
              已有游戏根目录
              <input
                value={path}
                onChange={(event) => setPath(event.target.value)}
              />
            </label>
            <button
              className="button"
              disabled={busy || !snapshot || !path.trim()}
            >
              登记目录
            </button>
          </form>
        </details>
        {scan && (
          <small role="status">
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
            {scan.current && ` · ${scan.current}`}
          </small>
        )}
        {(error || scan?.error) && (
          <p className="inline-error" role="alert">
            {error || scan?.error}
          </p>
        )}
        {[...(snapshot?.issues ?? []), ...(scan?.issues ?? [])].map(
          (issue, index) => (
            <small key={index}>
              {issue.path} · {issue.message}
            </small>
          ),
        )}
      </aside>
      <div className="version-groups">
        {pool &&
          (Object.keys(titles) as VersionCategory[]).map((category) => {
            const entries = localRows.filter(
              (row) => row.category === category,
            );
            return (
              <details
                key={category}
                className="version-group"
                open={entries.length > 0}
              >
                <summary>
                  {titles[category]} <span>{entries.length}</span>
                </summary>
                {!entries.length && (
                  <p className="native-empty-row">此组暂无版本。</p>
                )}
                {entries.map((entry) => {
                  const id = entry.instance_id;
                  const content = (
                    <>
                      <strong>{entry.display_name}</strong>
                      <span>
                        {[
                          entry.minecraft_version,
                          entry.loader === "standard"
                            ? "原版"
                            : entry.loader && loaderLabel(entry.loader),
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                      {entry.issues?.map((issue) => (
                        <span key={issue.code}>{issue.message}</span>
                      ))}
                    </>
                  );
                  return (
                    <div
                      key={entry.version_id}
                      className={`native-instance-row ${id && selectedId === id ? "selected" : ""}`}
                    >
                      <DiskVersionCover
                        entry={entry}
                        managedId={
                          pool.pool.kind === "managed"
                            ? pool.pool.pool_id
                            : undefined
                        }
                      />
                      {id ? (
                        <button
                          className="native-row-select"
                          aria-pressed={selectedId === id}
                          onClick={() => onSelect(id)}
                        >
                          {content}
                        </button>
                      ) : (
                        <div className="native-row-select">{content}</div>
                      )}
                      {id && pool.pool.kind === "discovered" && (
                        <>
                          <button
                            className="button"
                            disabled={!entry.supported || !entry.json_valid}
                            onClick={() => onInstall(id)}
                          >
                            <Wrench size={14} /> 补全 / 校验
                          </button>
                          <button
                            className="icon-button"
                            aria-label={`删除 ${entry.display_name}`}
                            onClick={() => onDelete(id)}
                          >
                            <Trash2 size={16} />
                          </button>
                        </>
                      )}
                      {id && (
                        <button
                          className="icon-button"
                          aria-label={`设置 ${entry.display_name}`}
                          onClick={() => onEdit(id)}
                        >
                          <Settings2 size={17} />
                        </button>
                      )}
                    </div>
                  );
                })}
              </details>
            );
          })}
        {pool?.pool.kind === "discovered" && (
          <p className="native-empty-row">
            选择版本后可从首页启动。未登记的版本仍可查看磁盘诊断。
          </p>
        )}
        {(!pool || managed) && (
          <details className="version-group" open>
            <summary>
              已登记实例 <span>{managed ? 1 : rows.length}</span>
            </summary>
            {!rows.length && (
              <p className="native-empty-row">还没有已登记实例。</p>
            )}
            {(managed ? [managed] : rows).map((instance) => (
              <div
                className={`native-instance-row ${selectedId === instance.id ? "selected" : ""}`}
                key={instance.id}
              >
                <VersionCover instance={instance} />
                <button
                  className="native-row-select"
                  aria-pressed={selectedId === instance.id}
                  onClick={() => onSelect(instance.id)}
                >
                  <strong>{instance.name}</strong>
                  <span>{describeInstanceComponents(instance.components)}</span>
                </button>
                <button
                  className="button"
                  onClick={() => onInstall(instance.id)}
                >
                  <Wrench size={14} />{" "}
                  {instance.installed ? "补全 / 校验" : "安装"}
                </button>
                <button
                  className="icon-button"
                  disabled
                  aria-label={`删除 ${instance.name}（暂不可用）`}
                  title="等待版本删除接口"
                >
                  <Trash2 size={16} />
                </button>
                <button
                  className="icon-button"
                  aria-label={`设置 ${instance.name}`}
                  onClick={() => onEdit(instance.id)}
                >
                  <Settings2 size={17} />
                </button>
              </div>
            ))}
          </details>
        )}
      </div>
    </div>
  );
}
