import { useEffect, useRef, useState } from "react";
import {
  Coffee,
  Download,
  FolderOpen,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import Dialog from "../components/Dialog";
import { useNativeTransfers } from "../lib/nativeTransferActivity";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  type LocalVersionEntry,
} from "../lib/nativeVersionsGateway";
import {
  DiskVersionCover,
  VersionCover,
  versionSubtitle,
} from "./NativeVersionLibrary";
import {
  displayJavaPath,
  nativeJava,
  type InstanceJavaStatus,
  type JavaDeletePreview,
  type JavaRelease,
  type JavaRuntime,
} from "../lib/nativeJavaGateway";

const PLAYER_MAJORS = [8, 16, 17, 21, 25];
const dateFormat = new Intl.DateTimeFormat("zh-CN", {
  dateStyle: "medium",
  timeStyle: "short",
});

function releaseDate(release: JavaRelease) {
  const date = release.published_at ? new Date(release.published_at) : null;
  return date && Number.isFinite(date.getTime())
    ? dateFormat.format(date)
    : "发布日期未知";
}

function channelLabel(release: JavaRelease) {
  return release.release_channel === "beta" ? "测试版" : "正式版";
}

function usable(runtimes: JavaRuntime[]) {
  return runtimes
    .filter((runtime) => runtime.available)
    .sort(
      (a, b) => (b.major ?? 0) - (a.major ?? 0) || a.path.localeCompare(b.path),
    );
}

function runtimeTitle(runtime: JavaRuntime) {
  const vendor = runtime.vendor?.trim();
  const version = runtime.major === null ? "Java" : "Java " + runtime.major;
  switch (vendor?.toLowerCase()) {
    case "microsoft":
      return version + " · Microsoft Build of OpenJDK";
    case "eclipse adoptium":
    case "temurin":
      return version + " · Eclipse Temurin";
    default:
      return vendor ? version + " · " + vendor : version;
  }
}

export default function NativeJava() {
  const { instances, selectedInstanceId } = useNativeInstances();
  const completedJava = useNativeTransfers()
    .filter((task) => task.kind === "java" && task.state === "succeeded")
    .map((task) => task.execution_id)
    .sort()
    .join(",");

  const [runtimes, setRuntimes] = useState<JavaRuntime[]>([]);
  const [statuses, setStatuses] = useState<InstanceJavaStatus[]>([]);
  const [covers, setCovers] = useState<LocalVersionEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [statusError, setStatusError] = useState("");
  const [notice, setNotice] = useState("");
  const [preview, setPreview] = useState<JavaDeletePreview | null>(null);
  const [statusRevision, refreshStatuses] = useState(0);
  const inventoryGeneration = useRef(0);
  const attemptedAutoScan = useRef(false);
  const mounted = useRef(false);
  const activeAction = useRef(false);

  const [catalogOpen, setCatalogOpen] = useState(false);
  const [targetId, setTargetId] = useState<string | null>(null);
  const [pickedMajor, setPickedMajor] = useState<number | null>(null);
  const [image, setImage] = useState<"auto" | "jre" | "jdk">("auto");
  const [earlyAccess, setEarlyAccess] = useState(false);
  const [catalogRevision, retryCatalog] = useState(0);
  const [catalogError, setCatalogError] = useState("");
  const [releases, setReleases] = useState<JavaRelease[] | null>(null);
  const [releaseId, setReleaseId] = useState("");
  const catalogPanel = useRef<HTMLDetailsElement>(null);

  const activeTargetId = targetId ?? selectedInstanceId;
  const target = statuses.find((row) => row.instance_id === activeTargetId);
  const major = pickedMajor ?? target?.recommended_major ?? null;
  const majors = [
    ...new Set([...PLAYER_MAJORS, ...(target?.compatible_majors ?? [])]),
  ].sort((a, b) => a - b);
  const release = releases?.find(
    (item) =>
      item.id === releaseId &&
      item.major === major &&
      (item.release_channel === "beta") === earlyAccess &&
      (image === "auto" || image === item.image_type),
  );
  const installed =
    release && runtimes.some((runtime) => runtime.managed_id === release.id);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    let active = true;
    const generation = inventoryGeneration.current;
    const current = () => active && generation === inventoryGeneration.current;
    void (async () => {
      try {
        let inventory = await nativeJava.list();
        if (!current()) return;
        if (
          !attemptedAutoScan.current &&
          !inventory.runtimes.some((runtime) => runtime.available)
        ) {
          attemptedAutoScan.current = true;
          inventory = await nativeJava.scan();
          if (!current()) return;
          if (inventory.failures)
            setNotice("有 " + inventory.failures + " 个候选未通过运行探测。");
        }
        setRuntimes(usable(inventory.runtimes));
      } catch (cause) {
        if (current()) setError(getErrorMessage(cause));
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [completedJava]);

  useEffect(() => {
    if (loading || busy || instances.length === 0) return;
    let active = true;
    setStatusError("");
    void nativeJava
      .instanceStatuses()
      .then((next) => {
        if (active) setStatuses(next);
      })
      .catch((cause: unknown) => {
        if (active) setStatusError(getErrorMessage(cause));
      });
    return () => {
      active = false;
    };
  }, [loading, busy, instances, runtimes, statusRevision]);

  useEffect(() => {
    if (instances.length === 0) return;
    let active = true;
    void nativeVersions
      .list()
      .then(({ pools }) => {
        if (active) setCovers(pools.flatMap((pool) => pool.versions));
      })
      .catch(() => {
        /* built-in version artwork remains available */
      });
    return () => {
      active = false;
    };
  }, [instances]);

  useEffect(() => {
    setReleases(null);
    setReleaseId("");
    setCatalogError("");
    if (!catalogOpen || major === null) return;
    let active = true;
    void (async () => {
      try {
        let next = await nativeJava.catalog(
          major,
          image === "jdk" ? "jdk" : "jre",
          earlyAccess,
        );
        if (!active) return;
        if (image === "auto" && next.length === 0)
          next = await nativeJava.catalog(major, "jdk", earlyAccess);
        if (!active) return;
        setReleases(next);
        setReleaseId(next[0]?.id ?? "");
      } catch (cause) {
        if (active) setCatalogError(getErrorMessage(cause));
      }
    })();
    return () => {
      active = false;
    };
  }, [catalogOpen, major, image, earlyAccess, catalogRevision]);

  async function run(label: string, action: () => Promise<void>) {
    if (activeAction.current) return;
    activeAction.current = true;
    setBusy(label);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (cause) {
      if (mounted.current) setError(getErrorMessage(cause));
    } finally {
      activeAction.current = false;
      if (mounted.current) setBusy("");
    }
  }

  async function replaceInventory(request: ReturnType<typeof nativeJava.list>) {
    ++inventoryGeneration.current;
    const { runtimes: next, failures } = await request;
    const available = usable(next);
    if (mounted.current) setRuntimes(available);
    return { available, failures };
  }

  function chooseTarget(instanceId: string) {
    setTargetId(instanceId);
    setPickedMajor(null);
    setImage("auto");
    setEarlyAccess(false);
  }

  return (
    <div className="java-layout">
      <header className="native-page-heading java-heading">
        <div>
          <h1>Java 环境</h1>
          {error && !preview && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p className="java-feedback" role="status">
              {notice}
            </p>
          )}
        </div>
        <div className="java-heading-actions">
          <button
            className="button"
            disabled={!!busy || loading}
            onClick={() =>
              void run("scan", async () => {
                const { available, failures } = await replaceInventory(
                  nativeJava.scan(),
                );
                setNotice(
                  "找到 " +
                    available.length +
                    " 个可用环境" +
                    (failures ? "，" + failures + " 个未通过探测。" : "。"),
                );
              })
            }
          >
            <RefreshCw size={16} /> {busy === "scan" ? "正在扫描…" : "重新扫描"}
          </button>
          <button
            className="button"
            disabled={!!busy || loading}
            onClick={() =>
              void run("add", async () => {
                const path = await nativeJava.choose();
                if (path) {
                  await replaceInventory(nativeJava.add(path));
                  setNotice("已添加 Java。");
                }
              })
            }
          >
            <Plus size={16} /> 添加 Java
          </button>
        </div>
      </header>

      <section aria-label="已知 Java 环境" className="java-section">
        {loading ? (
          <p role="status">正在查找 Java…</p>
        ) : runtimes.length === 0 ? (
          <p className="java-empty">
            未找到可运行的 Java。可以添加本机 Java，或为游戏下载安装。
          </p>
        ) : (
          <ul className="java-list">
            {runtimes.map((runtime) => (
              <li className="java-row" key={runtime.path}>
                <span className="java-runtime-cover" aria-hidden="true">
                  <Coffee size={18} />
                  {runtime.major !== null && <span>{runtime.major}</span>}
                </span>
                <div className="java-row-copy">
                  <strong>{runtimeTitle(runtime)}</strong>
                  <span className="java-runtime-build">
                    <span>{runtime.version}</span>
                    {runtime.architecture && (
                      <span>
                        {" "}
                        ·{" "}
                        {runtime.architecture === "x86_64"
                          ? "x64"
                          : runtime.architecture === "aarch64"
                            ? "ARM64"
                            : runtime.architecture}
                      </span>
                    )}
                  </span>
                  <span
                    className="java-runtime-path"
                    title={displayJavaPath(runtime.path)}
                  >
                    {displayJavaPath(runtime.path)}
                  </span>
                </div>
                <div className="java-row-actions">
                  <button
                    className="button button-quiet"
                    title="打开所在文件夹"
                    aria-label={"打开 Java " + runtime.version + " 所在文件夹"}
                    disabled={!!busy}
                    onClick={() =>
                      void run("folder", () =>
                        nativeJava.openFolder(runtime.path),
                      )
                    }
                  >
                    <FolderOpen size={16} /> <span>打开所在文件夹</span>
                  </button>
                  <button
                    className="button button-quiet"
                    aria-label={"删除 Java " + runtime.version}
                    disabled={!!busy}
                    onClick={() =>
                      void run("preview", async () =>
                        setPreview(
                          await nativeJava.deletePreview(runtime.path),
                        ),
                      )
                    }
                  >
                    <Trash2 size={16} /> <span>删除</span>
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section
        aria-labelledby="java-instances-title"
        className="java-section java-instances-section"
      >
        <h2 id="java-instances-title">游戏实例</h2>
        {statusError && (
          <p className="inline-error" role="alert">
            {statusError}
          </p>
        )}
        {instances.length === 0 ? (
          <p className="java-empty">还没有游戏实例。</p>
        ) : (
          <ul className="java-instance-grid">
            {instances.map((instance) => {
              const row = statuses.find(
                (status) => status.instance_id === instance.id,
              );
              const cover = covers.find(
                (entry) => entry.instance_id === instance.id,
              );
              const pinnedMissing = row?.configured_path && !row.runtime;
              const selectedPath =
                row?.runtime?.path ?? row?.configured_path ?? "";
              const mismatch =
                row?.runtime?.major &&
                row.compatible_majors.length > 0 &&
                !row.compatible_majors.includes(row.runtime.major);
              return (
                <li className="java-instance" key={instance.id}>
                  {cover ? (
                    <DiskVersionCover entry={cover} />
                  ) : (
                    <VersionCover instance={instance} />
                  )}
                  <div className="java-row-copy">
                    <strong>{cover?.display_name ?? instance.name}</strong>
                    <span>{versionSubtitle(instance)}</span>
                  </div>
                  <select
                    aria-label={
                      (cover?.display_name ?? instance.name) + " 的 Java"
                    }
                    disabled={!!busy || !row}
                    value={row?.configured_path ? selectedPath : ""}
                    onChange={(event) => {
                      const path = event.target.value || null;
                      void run("switch", async () => {
                        await nativeJava.setForInstance(instance.id, path);
                        refreshStatuses((value) => value + 1);
                        setNotice("已更新实例的 Java。");
                      });
                    }}
                  >
                    <option value="">
                      {row?.configured_path
                        ? "自动选择"
                        : row?.runtime
                          ? "自动 · Java " + row.runtime.version
                          : row?.recommended_major
                            ? "自动 · 需要 Java " + row.recommended_major
                            : "自动选择"}
                    </option>
                    {pinnedMissing && (
                      <option value={selectedPath} disabled>
                        已设路径不可用
                      </option>
                    )}
                    {row?.configured_path &&
                      row.runtime &&
                      !runtimes.some(
                        (runtime) => runtime.path === selectedPath,
                      ) && (
                        <option value={selectedPath}>
                          {runtimeTitle(row.runtime)} · {row.runtime.version}
                        </option>
                      )}
                    {runtimes.map((runtime) => (
                      <option key={runtime.path} value={runtime.path}>
                        {runtimeTitle(runtime) +
                          " · " +
                          runtime.version +
                          (row?.compatible_majors.length &&
                          runtime.major &&
                          !row.compatible_majors.includes(runtime.major)
                            ? " · 不匹配"
                            : "")}
                      </option>
                    ))}
                  </select>
                  {row && !row.runtime && row.recommended_major && (
                    <button
                      className="button button-quiet"
                      onClick={() => {
                        chooseTarget(instance.id);
                        if (catalogPanel.current) {
                          catalogPanel.current.open = true;
                          catalogPanel.current.scrollIntoView({
                            block: "nearest",
                          });
                          catalogPanel.current
                            .querySelector("summary")
                            ?.focus({ preventScroll: true });
                        }
                      }}
                    >
                      下载 Java {row.recommended_major}
                    </button>
                  )}
                  {mismatch ? (
                    <span className="java-instance-note">
                      需要 Java {row.compatible_majors.join(" / ")}
                    </span>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <details
        className="java-section java-catalog"
        ref={catalogPanel}
        onToggle={(event) => setCatalogOpen(event.currentTarget.open)}
      >
        <summary>下载并安装 Java</summary>
        <div className="java-catalog-fields">
          <label>
            适用游戏
            <select
              aria-label="适用游戏"
              value={activeTargetId}
              onChange={(event) => chooseTarget(event.target.value)}
            >
              <option value="">直接选 Java 版本</option>
              {instances.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            主版本
            <select
              aria-label="主版本"
              value={major ?? ""}
              onChange={(event) =>
                setPickedMajor(Number(event.target.value) || null)
              }
            >
              <option value="" disabled>
                选择 Java 主版本
              </option>
              {majors.map((item) => (
                <option key={item} value={item}>
                  {"Java " +
                    item +
                    (target?.recommended_major === item ? " · 推荐" : "")}
                </option>
              ))}
            </select>
          </label>
          <label>
            具体版本
            <select
              aria-label="具体版本"
              value={releaseId}
              onChange={(event) => setReleaseId(event.target.value)}
              disabled={!releases?.length}
            >
              {!releases?.length && (
                <option value="">
                  {major === null
                    ? "请先选择主版本"
                    : catalogError
                      ? "读取失败"
                      : releases
                        ? "没有可下载的包"
                        : "正在查询…"}
                </option>
              )}
              {releases?.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.version} · {channelLabel(item)} · {releaseDate(item)}
                </option>
              ))}
            </select>
          </label>
        </div>
        {catalogError && (
          <div className="java-row-actions">
            <p className="inline-error" role="alert">
              {catalogError}
            </p>
            <button
              className="button"
              onClick={() => retryCatalog((value) => value + 1)}
            >
              重试
            </button>
          </div>
        )}
        {target?.compatible_majors.length &&
        major !== null &&
        !target.compatible_majors.includes(major) ? (
          <p className="inline-error">
            此游戏需要 Java {target.compatible_majors.join(" / ")}
            。所选版本不匹配。
          </p>
        ) : null}
        {release && (
          <div className="java-catalog-result">
            <span>
              {release.image_type.toUpperCase()} · {channelLabel(release)} ·{" "}
              {release.published_at ? (
                <time dateTime={release.published_at}>
                  {releaseDate(release)}
                </time>
              ) : (
                releaseDate(release)
              )}
              {image === "auto" &&
                release.image_type === "jdk" &&
                " · 当前来源无对应 JRE"}
            </span>
            <button
              className="button button-primary"
              disabled={!!busy || Boolean(installed)}
              onClick={() =>
                void run("install", async () => {
                  await nativeJava.install(release);
                  setNotice("已提交 Java 安装，可在下载任务中查看进度。");
                })
              }
            >
              <Download size={16} /> {installed ? "已安装" : "下载并安装"}
            </button>
          </div>
        )}
        <details className="java-advanced">
          <summary>高级选项</summary>
          <div className="java-catalog-fields">
            <label>
              包类型
              <select
                value={image}
                onChange={(event) =>
                  setImage(event.target.value as typeof image)
                }
              >
                <option value="auto">自动 · 优先 JRE</option>
                <option value="jre">JRE · 运行游戏</option>
                <option value="jdk">JDK · 含开发工具</option>
              </select>
            </label>
            <label>
              发布渠道
              <select
                value={earlyAccess ? "test" : "stable"}
                onChange={(event) =>
                  setEarlyAccess(event.target.value === "test")
                }
              >
                <option value="stable">正式版</option>
                <option value="test">测试版</option>
              </select>
            </label>
          </div>
        </details>
      </details>

      {preview && (
        <Dialog
          title={"删除 Java " + (preview.version ?? "")}
          onClose={() => {
            if (!busy) setPreview(null);
          }}
        >
          <div className="dialog-body">
            <p>将删除此安装目录。</p>
            <p className="java-runtime-path">{displayJavaPath(preview.root)}</p>
            {preview.instances.length > 0 && (
              <p>
                以下实例固定使用这套 Java，删除后需要重新选择。
                {preview.instances.join("、")}
              </p>
            )}
            {error && (
              <p className="inline-error" role="alert">
                {error}
              </p>
            )}
          </div>
          <footer className="dialog-actions">
            <button
              className="button"
              disabled={!!busy}
              onClick={() => {
                setError("");
                setPreview(null);
              }}
            >
              取消
            </button>
            <button
              className="button button-danger"
              disabled={!!busy}
              onClick={() =>
                void run("delete", async () => {
                  await replaceInventory(nativeJava.remove(preview));
                  setPreview(null);
                  setNotice("已删除 Java。");
                })
              }
            >
              {busy === "delete" ? "正在删除…" : "确认删除"}
            </button>
          </footer>
        </Dialog>
      )}
    </div>
  );
}
