import { actionHint } from "../lib/actionHints";
import { useEffect, useRef, useState } from "react";
import {
  Coffee,
  Download,
  FolderOpen,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { describeJava } from "../lib/launchDefaults";
import Dialog from "../components/Dialog";
import javaRuntimeArt from "../assets/java-runtime.png";
import { useDownloadTaskObservation } from "../lib/nativeTransferActivity";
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
} from "../components/VersionArtwork";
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

function javaErrorDetail(cause: unknown) {
  if (typeof cause === "string" && cause.trim()) return cause;
  if (
    cause &&
    typeof cause === "object" &&
    "message" in cause &&
    typeof cause.message === "string" &&
    cause.message.trim()
  ) return cause.message;
  return getErrorMessage(cause);
}

function JavaReadError({ label, detail }: { label: string; detail: string }) {
  return (
    <div className="java-read-error">
      <p className="inline-error" role="alert">{label}</p>
      <details>
        <summary>查看读取原因</summary>
        <p>{detail}</p>
      </details>
    </div>
  );
}

export default function NativeJava({ onEdit }: { onEdit: (id: string) => void }) {
  const { instances } = useNativeInstances();
  const completedJava = useDownloadTaskObservation(state => state.java_revision);

  const [runtimes, setRuntimes] = useState<JavaRuntime[]>([]);
  const [statuses, setStatuses] = useState<InstanceJavaStatus[]>([]);
  const [covers, setCovers] = useState<LocalVersionEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [inventoryError, setInventoryError] = useState("");
  const [statusError, setStatusError] = useState("");
  const [notice, setNotice] = useState("");
  const [preview, setPreview] = useState<JavaDeletePreview | null>(null);
  const [statusRevision, refreshStatuses] = useState(0);
  const inventoryGeneration = useRef(0);
  const attemptedAutoScan = useRef(false);
  const mounted = useRef(false);
  const activeAction = useRef(false);

  const [catalogOpen, setCatalogOpen] = useState(false);
  const [major, setMajor] = useState<number | null>(null);
  const [image, setImage] = useState<"auto" | "jre" | "jdk">("auto");
  const [earlyAccess, setEarlyAccess] = useState(false);
  const [catalogRevision, retryCatalog] = useState(0);
  const [catalogError, setCatalogError] = useState("");
  const [releases, setReleases] = useState<JavaRelease[] | null>(null);
  const [releaseId, setReleaseId] = useState("");
  const catalogPanel = useRef<HTMLDetailsElement>(null);
  const inventoryKnown = !loading && !inventoryError;

  const majors =
    major !== null && !PLAYER_MAJORS.includes(major)
      ? [...PLAYER_MAJORS, major].sort((a, b) => a - b)
      : PLAYER_MAJORS;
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
          inventory = await nativeJava.discover();
          if (!current()) return;
          if (inventory.failures)
            setNotice("有 " + inventory.failures + " 个候选未通过运行探测。");
        }
        setRuntimes(usable(inventory.runtimes));
        setInventoryError("");
      } catch (cause) {
        if (current()) setInventoryError(javaErrorDetail(cause));
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [completedJava]);

  useEffect(() => {
    if (!inventoryKnown || busy || instances.length === 0) return;
    let active = true;
    setStatusError("");
    void nativeJava
      .instanceStatuses()
      .then((next) => {
        if (active) setStatuses(next);
      })
      .catch((cause: unknown) => {
        if (active) setStatusError(javaErrorDetail(cause));
      });
    return () => {
      active = false;
    };
  }, [inventoryKnown, busy, instances, runtimes, statusRevision]);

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
      if (mounted.current) {
        if (label === "scan") setInventoryError(javaErrorDetail(cause));
        else setError(getErrorMessage(cause));
      }
    } finally {
      activeAction.current = false;
      if (mounted.current) setBusy("");
    }
  }

  async function replaceInventory(request: ReturnType<typeof nativeJava.list>) {
    ++inventoryGeneration.current;
    const { runtimes: next, failures } = await request;
    const available = usable(next);
    if (mounted.current) {
      setRuntimes(available);
      setInventoryError("");
    }
    return { available, failures };
  }

  function openJavaDownloads(recommended?: number) {
    if (recommended !== undefined) {
      setMajor(recommended);
      setImage("auto");
      setEarlyAccess(false);
    }
    const panel = catalogPanel.current;
    if (panel) {
      panel.open = true;
      panel.scrollIntoView({ block: "start" });
      panel.querySelector("summary")?.focus({ preventScroll: true });
    }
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
        <header className="java-section-heading">
          <h2>
            本机 Java{inventoryKnown && <small> · {runtimes.length} 个</small>}
          </h2>
          <button className="button" onClick={() => openJavaDownloads()}>
            <Download size={16} aria-hidden="true" /> 下载 Java
          </button>
        </header>
        {loading ? (
          <p role="status">正在查找 Java…</p>
        ) : inventoryError ? (
          <JavaReadError
            label="无法读取本机 Java 清单。"
            detail={inventoryError}
          />
        ) : runtimes.length === 0 ? (
          <p className="java-empty">
            未找到可运行的 Java。你可以下载安装，或添加本机已有的 Java。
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
                    aria-label={"删除 Java " + runtime.version + " 的安装目录"}
                    {...actionHint("从电脑移除这套 Java。下一步会先列出目录和固定使用它的实例，不会立刻删除。")}
                    disabled={!!busy}
                    onClick={() =>
                      void run("preview", async () =>
                        setPreview(
                          await nativeJava.deletePreview(runtime.path),
                        ),
                      )
                    }
                  >
                    <Trash2 size={16} /> <span>删除安装目录…</span>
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
        {inventoryKnown && statusError && (
          <JavaReadError
            label="无法读取实例的 Java 状态。"
            detail={statusError}
          />
        )}
        {instances.length === 0 ? (
          <p className="java-empty">还没有游戏实例。</p>
        ) : (
          <ul className="java-instance-grid">
            {instances.map((instance) => {
              const row =
                inventoryKnown && !statusError
                  ? statuses.find((status) => status.instance_id === instance.id)
                  : undefined;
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
              const attention = Boolean(pinnedMissing || mismatch || row?.policy_issue || (row && !row.runtime));
              const status = !row ? "未取得匹配结果" : row.policy_issue ? "选择策略需要检查"
                : pinnedMissing ? "指定路径不可用" : mismatch ? "Java 版本不匹配"
                : row.runtime ? "当前使用 Java " + (row.runtime.major ?? row.runtime.version)
                : row.recommended_major ? "缺少 Java " + row.recommended_major : "未找到运行环境";
              return (
                <li className="java-instance" key={instance.id} data-attention={attention}>
                  {cover ? (
                    <DiskVersionCover entry={cover} />
                  ) : (
                    <VersionCover instance={instance} />
                  )}
                  <div className="java-row-copy">
                    <button
                      type="button"
                      className="java-instance-name"
                      title="打开版本设置"
                      onClick={() => onEdit(instance.id)}
                    >
                      {cover?.display_name ?? instance.name}
                    </button>
                    <span>{versionSubtitle(instance)}</span>
                  </div>
                  <span className="java-match-result">{status}</span>
                  {row && (
                    <select
                      aria-label={(cover?.display_name ?? instance.name) + " 的 Java"}
                      disabled={!!busy}
                      value={row.selection && !["auto","path"].includes(row.selection.kind) ? "version-policy" : row.selection?.kind==="auto" ? "" : row.configured_path ? selectedPath : ""}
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
                        {row.selection ? "跟随启动器" : row.configured_path
                          ? "自动选择"
                          : row.runtime
                            ? "自动 · Java " + row.runtime.version
                            : row.recommended_major
                              ? "自动 · 需要 Java " + row.recommended_major
                              : "自动选择"}
                      </option>
                      {row.selection && !["auto","path"].includes(row.selection.kind) && <option value="version-policy">{describeJava(row.selection)}</option>}
                      {pinnedMissing && row.selection?.kind!=="bundled" && (
                        <option value={selectedPath} disabled>
                          已设路径不可用
                        </option>
                      )}
                      {row.configured_path &&
                        row.runtime &&
                        !runtimes.some((runtime) => runtime.path === selectedPath) && (
                          <option value={selectedPath}>
                            {runtimeTitle(row.runtime)} · {row.runtime.version}
                          </option>
                        )}
                      {runtimes.map((runtime) => (
                        <option key={runtime.path} value={runtime.path}>
                          {runtimeTitle(runtime) +
                            " · " +
                            runtime.version +
                            (row.compatible_majors.length &&
                            runtime.major &&
                            !row.compatible_majors.includes(runtime.major)
                              ? " · 不匹配"
                              : "")}
                        </option>
                      ))}
                    </select>
                  )}
                  {row?.policy_issue && <span className="java-instance-note">{row.policy_issue}</span>}
                  {row && row.selection?.kind!=="bundled" && !row.runtime && row.recommended_major && (
                    <button
                      className="button button-quiet"
                      onClick={() => {
                        if (row.recommended_major)
                          openJavaDownloads(row.recommended_major);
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
        <div className="java-catalog-fields java-download-fields">
          <div className="java-download-brand">
            <img src={javaRuntimeArt} width={44} height={44} alt="" />
            <div>
              <strong>Eclipse Temurin</strong>
              <span>{major === null ? "OpenJDK 发行版" : "Java " + major}</span>
            </div>
          </div>
          <label>
            主版本
            <select
              aria-label="主版本"
              value={major ?? ""}
              onChange={(event) => setMajor(Number(event.target.value) || null)}
            >
              <option value="" disabled>
                选择 Java 主版本
              </option>
              {majors.map((item) => (
                <option key={item} value={item}>
                  {"Java " + item}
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
          <div className="java-catalog-problem">
            <div role="alert">
              <strong>无法读取 Java 版本列表</strong>
              <p>{catalogError}</p>
            </div>
            <button
              className="button"
              onClick={() => retryCatalog((value) => value + 1)}
            >
              重新查询
            </button>
          </div>
        )}
        {releases?.length === 0 && (
          <p className="java-feedback" role="status">
            当前没有符合条件的安装包。可以选择其他 Java
            主版本，或在高级选项中更换包类型和发布渠道。
          </p>
        )}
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
          <footer className="dialog-footer">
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
