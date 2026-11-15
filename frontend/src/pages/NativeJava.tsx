import { useEffect, useId, useRef, useState } from "react";
import {
  Check,
  Download,
  FolderOpen,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { useNativeTransfers } from "../lib/nativeTransferActivity";
import VersionFacts from "../components/VersionFacts";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeJava,
  type JavaRelease,
  type JavaRuntime,
} from "../lib/nativeJavaGateway";

const MAJOR_SUGGESTIONS = [8, 16, 17, 21, 25];
const RUNTIME_SOURCES: Record<string, string> = {
  managed: "启动器管理",
  manual: "手动添加",
  scan: "扫描发现",
  PATH: "PATH",
  JAVA_HOME: "JAVA_HOME",
};
const IMAGE_TYPES = ["jre", "jdk"] as const;

export interface NativeJavaProps {
  onChanged?: () => void;
}

export default function NativeJava({ onChanged }: NativeJavaProps) {
  const completedJava = useNativeTransfers()
    .filter((task) => task.kind === "java" && task.state === "succeeded")
    .map((task) => task.execution_id)
    .sort()
    .join(",");
  const baseId = useId();
  const pathId = `${baseId}-path`;
  const majorId = `${baseId}-major`;
  const majorListId = `${baseId}-major-list`;
  const imageTypeId = `${baseId}-image-type`;
  const helpId = `${baseId}-help`;

  const [runtimes, setRuntimes] = useState<JavaRuntime[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [pathInput, setPathInput] = useState("");
  const [confirmId, setConfirmId] = useState<string | null>(null);

  const [majorInput, setMajorInput] = useState("21");
  const [imageType, setImageType] =
    useState<(typeof IMAGE_TYPES)[number]>("jre");
  const [earlyAccess, setEarlyAccess] = useState(false);
  const [cataloging, setCataloging] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [releases, setReleases] = useState<JavaRelease[] | null>(null);

  const mountedRef = useRef(true);
  const busyRef = useRef<string | null>(null);
  const pathRef = useRef<HTMLInputElement>(null);
  const catalogGenRef = useRef(0);
  const inventoryGenRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    let active = true;
    const generation = inventoryGenRef.current;
    nativeJava
      .list()
      .then(({ runtimes: next }) => {
        if (active && generation === inventoryGenRef.current) setRuntimes(next);
      })
      .catch((loadError: unknown) => {
        if (active && generation === inventoryGenRef.current)
          setError(getErrorMessage(loadError));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [completedJava]);

  async function run(label: string, work: () => Promise<string | null>) {
    if (busyRef.current) return;
    busyRef.current = label;
    setBusy(label);
    setError(null);
    setNotice(null);

    try {
      const message = await work();
      if (mountedRef.current && message) setNotice(message);
    } catch (runError) {
      if (mountedRef.current) setError(getErrorMessage(runError));
    } finally {
      if (busyRef.current === label) {
        busyRef.current = null;
        if (mountedRef.current) setBusy(null);
      }
    }
  }

  const scan = () =>
    run("scan", async () => {
      const { runtimes: next } = await nativeJava.scan();
      if (!mountedRef.current) return null;
      inventoryGenRef.current += 1;
      setRuntimes(next);
      onChanged?.();
      return `扫描完成，共发现 ${next.length} 个 Java 环境。`;
    });

  const add = () => {
    const path = pathInput.trim();
    if (!path) {
      setNotice(null);
      setError("请输入 Java 可执行文件路径。");
      pathRef.current?.focus();
      return;
    }
    void run("add", async () => {
      const { runtimes: next } = await nativeJava.add(path);
      if (!mountedRef.current) return null;
      inventoryGenRef.current += 1;
      setRuntimes(next);
      setPathInput("");
      onChanged?.();
      return "已登记外部 Java，未复制、移动或删除任何文件。";
    });
  };

  const browse = () =>
    run("browse", async () => {
      const selected = await nativeJava.choose();
      if (!mountedRef.current || !selected) return null;
      setPathInput(selected);
      return null;
    });

  const forget = (runtime: JavaRuntime) =>
    run(`forget:${runtime.path}`, async () => {
      const { runtimes: next } = await nativeJava.forget(runtime.path);
      if (!mountedRef.current) return null;
      inventoryGenRef.current += 1;
      setRuntimes(next);
      onChanged?.();
      return "已解除登记，未删除任何文件。";
    });

  const remove = (runtime: JavaRuntime) => {
    const id = runtime.managed_id;
    if (!id) return;
    void run(`remove:${id}`, async () => {
      await nativeJava.remove(id);
      if (!mountedRef.current) return null;
      inventoryGenRef.current += 1;
      setRuntimes((current) =>
        current.filter((item) => item.managed_id !== id),
      );
      setConfirmId(null);
      onChanged?.();
      return "已卸载受管 Java。";
    });
  };

  const install = (release: JavaRelease) =>
    run(`install:${release.id}`, async () => {
      await nativeJava.install(release);
      return "下载任务已提交，可到任务页查看进度；安装完成后列表会自动刷新。";
    });

  function resetCatalog() {
    catalogGenRef.current += 1;
    setCataloging(false);
    setCatalogError(null);
    setReleases(null);
  }

  async function queryCatalog() {
    if (cataloging || loading) return;

    const request = catalogGenRef.current + 1;
    catalogGenRef.current = request;
    setCatalogError(null);
    setReleases(null);

    const major = Number(majorInput);
    if (!Number.isInteger(major) || major < 1 || major > 100) {
      setCataloging(false);
      setCatalogError("主版本必须是 1 到 100 的整数。");
      return;
    }

    setCataloging(true);
    try {
      const result = await nativeJava.catalog(major, imageType, earlyAccess);
      if (mountedRef.current && request === catalogGenRef.current) {
        setReleases(result);
      }
    } catch (catalogRequestError) {
      if (mountedRef.current && request === catalogGenRef.current) {
        setCatalogError(getErrorMessage(catalogRequestError));
      }
    } finally {
      if (request === catalogGenRef.current && mountedRef.current) {
        setCataloging(false);
      }
    }
  }

  const installedIds = new Set(
    runtimes
      .map((runtime) => runtime.managed_id)
      .filter((id): id is string => id !== null),
  );

  return (
    <div className="java-layout">
      <div className="native-page-heading">
        <div>
          <h1>Java 环境</h1>
          <p>
            管理本机 Java 运行时。手动添加只登记外部路径，不会复制或删除文件。
          </p>
        </div>
        <div className="java-runtime-actions">
          <button
            type="button"
            className="button"
            onClick={() => void scan()}
            disabled={loading || busy !== null}
            aria-busy={busy === "scan"}
          >
            <RefreshCw size={16} aria-hidden="true" />
            {busy === "scan" ? "扫描中…" : "重新扫描"}
          </button>
        </div>
      </div>

      <p role="status" aria-live="polite" aria-atomic="true">
        {notice ?? ""}
      </p>

      {error ? (
        <p className="inline-error" role="alert" aria-atomic="true">
          {error}
        </p>
      ) : null}

      <section aria-label="已知 Java 环境">
        <h2>已知环境</h2>

        {loading ? (
          <p role="status">正在读取 Java 环境…</p>
        ) : runtimes.length === 0 ? (
          <p className="native-empty-row">
            未发现 Java 环境。可以点击“重新扫描”，或手动添加 Java
            可执行文件路径。
          </p>
        ) : (
          <div className="native-instance-list">
            {runtimes.map((runtime) => (
              <div className="native-instance-row" key={runtime.path}>
                <div>
                  <strong>{runtime.version ?? "版本未知"}</strong>
                  {" · "}
                  {runtime.vendor ?? "厂商未知"}
                  {" · "}
                  {runtime.architecture ?? "架构未知"}
                  {" · "}
                  {runtime.available ? "可用" : "不可用"}
                  {" · "}
                  {RUNTIME_SOURCES[runtime.source] ?? runtime.source}
                  {runtime.early_access ? " · 测试版" : ""}
                </div>

                <p className="java-runtime-path">
                  路径：<code>{runtime.path}</code>
                </p>

                {runtime.diagnostic ? <p>诊断：{runtime.diagnostic}</p> : null}

                <div className="java-runtime-actions">
                  {runtime.managed_id ? (
                    <button
                      type="button"
                      className="button"
                      onClick={() => setConfirmId(runtime.managed_id)}
                      disabled={loading || busy !== null}
                      aria-expanded={confirmId === runtime.managed_id}
                    >
                      <Trash2 size={16} aria-hidden="true" />
                      卸载
                    </button>
                  ) : null}

                  {runtime.source === "manual" ? (
                    <button
                      type="button"
                      className="button"
                      onClick={() => void forget(runtime)}
                      disabled={loading || busy !== null}
                    >
                      解除登记
                    </button>
                  ) : null}
                </div>

                {confirmId === runtime.managed_id && runtime.managed_id ? (
                  <div
                    className="java-runtime-actions"
                    role="group"
                    aria-label="确认卸载"
                  >
                    <span>
                      确认卸载此受管
                      Java？请先退出使用它的游戏，并更换固定使用它的版本设置。
                    </span>
                    <button
                      type="button"
                      className="button"
                      onClick={() => remove(runtime)}
                      disabled={loading || busy !== null}
                    >
                      {busy === `remove:${runtime.managed_id}`
                        ? "卸载中…"
                        : "确认卸载"}
                    </button>
                    <button
                      type="button"
                      className="button"
                      onClick={() => setConfirmId(null)}
                      disabled={busy !== null}
                    >
                      取消
                    </button>
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        )}
      </section>

      <section aria-label="添加外部 Java">
        <h2>添加外部 Java</h2>
        <form
          className="java-toolbar"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <label className="field" htmlFor={pathId}>
            <span>Java 可执行文件路径</span>
            <input
              id={pathId}
              ref={pathRef}
              type="text"
              value={pathInput}
              onChange={(event) => setPathInput(event.currentTarget.value)}
              placeholder="java 可执行文件路径"
              autoComplete="off"
              spellCheck={false}
              disabled={loading || busy !== null}
            />
          </label>

          <button
            type="button"
            className="button"
            onClick={() => void browse()}
            disabled={loading || busy !== null}
            aria-busy={busy === "browse"}
          >
            <FolderOpen size={16} aria-hidden="true" />
            {busy === "browse" ? "选择中…" : "浏览"}
          </button>

          <button
            type="submit"
            className="button"
            disabled={loading || busy !== null}
            aria-busy={busy === "add"}
          >
            <Plus size={16} aria-hidden="true" />
            {busy === "add" ? "添加中…" : "添加"}
          </button>
        </form>
        <p>外部手动登记仅保留路径引用，解除登记不会删除磁盘文件。</p>
      </section>

      <details>
        <summary>下载并安装 Java</summary>

        <form
          className="java-toolbar java-catalog-controls"
          onSubmit={(event) => {
            event.preventDefault();
            void queryCatalog();
          }}
        >
          <label className="field" htmlFor={majorId}>
            <span>主版本</span>
            <input
              id={majorId}
              type="number"
              min={1}
              max={100}
              step={1}
              inputMode="numeric"
              list={majorListId}
              value={majorInput}
              onChange={(event) => {
                resetCatalog();
                setMajorInput(event.currentTarget.value);
              }}
              aria-describedby={helpId}
            />
          </label>

          <datalist id={majorListId}>
            {MAJOR_SUGGESTIONS.map((major) => (
              <option key={major} value={major} />
            ))}
          </datalist>

          <label className="field" htmlFor={imageTypeId}>
            <span>包类型</span>
            <select
              id={imageTypeId}
              className="native-row-select"
              value={imageType}
              onChange={(event) => {
                const next = event.currentTarget.value;
                if (next !== "jre" && next !== "jdk") return;
                resetCatalog();
                setImageType(next);
              }}
              aria-describedby={helpId}
            >
              <option value="jre">JRE</option>
              <option value="jdk">JDK</option>
            </select>
          </label>

          <label>
            <input
              type="checkbox"
              checked={earlyAccess}
              onChange={(event) => {
                resetCatalog();
                setEarlyAccess(event.currentTarget.checked);
              }}
            />{" "}
            测试版
          </label>

          <button
            type="submit"
            className="button"
            disabled={cataloging || loading}
            aria-busy={cataloging}
          >
            {cataloging ? "查询中…" : "查询可用版本"}
          </button>
        </form>

        <p id={helpId}>
          选择游戏所需的 Java 主版本；查询结果来自 Temurin 官方。
        </p>

        {cataloging ? <p role="status">正在查询安装包…</p> : null}

        {catalogError ? (
          <p className="inline-error" role="alert">
            {catalogError}
          </p>
        ) : null}

        {releases !== null ? (
          releases.length === 0 ? (
            <p className="native-empty-row" role="status">
              当前平台没有符合条件的 Java 安装包，请调整条件后重新查询。
            </p>
          ) : (
            <div className="native-instance-list">
              {releases.map((release) => (
                <div
                  className="native-instance-row java-release-row"
                  key={release.id}
                >
                  <div>
                    <strong>Java {release.version}</strong>
                    {" · "}
                    {release.image_type.toUpperCase()}
                    {" · "}
                    {release.os}/{release.architecture}
                    <div>
                      <VersionFacts
                        published={release.published_at ?? undefined}
                        channel={release.release_channel}
                      />
                    </div>
                  </div>

                  <div className="java-runtime-actions">
                    {installedIds.has(release.id) ? (
                      <span>
                        <Check size={16} aria-hidden="true" /> 已安装
                      </span>
                    ) : (
                      <button
                        type="button"
                        className="button"
                        onClick={() => void install(release)}
                        disabled={loading || busy !== null}
                        aria-busy={busy === `install:${release.id}`}
                      >
                        <Download size={16} aria-hidden="true" />
                        {busy === `install:${release.id}` ? "提交中…" : "下载"}
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )
        ) : null}
      </details>
    </div>
  );
}
