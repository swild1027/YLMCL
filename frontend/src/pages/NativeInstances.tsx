import { useDeferredValue, useEffect, useMemo, useState } from "react";
import {
  Box,
  ChevronRight,
  PackagePlus,
  Play,
  Plus,
  Search,
  Settings2,
} from "lucide-react";
import NativeRuntime from "../components/NativeRuntime";
import Terrain from "../components/Terrain";
import { VersionCover, versionSubtitle } from "./NativeVersionLibrary";
import { getErrorMessage } from "../lib/gateway";
import { scheduleStartupProbe } from "../lib/startupProbe";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  describeEffectiveIsolation,
  describeInstanceInstallState,
  describeInstanceJava,
} from "../lib/instanceDisplay";
import "./secondary.css";
import "./native-product.css";

export default function NativeInstances({
  onCreate,
  onChooseVersion,
  onImport,
  onEdit,
  onInstall,
  onBrowseMods,
  onViewDiagnostics,
}: {
  onCreate: () => void;
  onChooseVersion: () => void;
  onImport: () => void;
  onEdit: (id: string, tab?: "overview" | "mods") => void;
  onInstall: (id: string) => void;
  onBrowseMods: (id: string) => void;
  onViewDiagnostics: (id: string) => void;
}) {
  const store = useNativeInstances();
  const [query, setQuery] = useState("");
  const [installError, setInstallError] = useState("");
  const search = useDeferredValue(query);
  const readError = store.error || store.launcherError;
  const recordCount = store.issues.length;
  const selected =
    store.instances.find((item) => item.id === store.selectedInstanceId) ??
    store.instances[0] ??
    null;
  const rows = useMemo(
    () =>
      store.instances.filter((item) =>
        `${item.name} ${versionSubtitle(item)}`
          .toLowerCase()
          .includes(search.trim().toLowerCase()),
      ),
    [store.instances, search],
  );
  const shortlist = rows.slice(0, 3);
  const visibleRows = search.trim()
    ? rows
    : selected && !shortlist.includes(selected)
      ? [...shortlist.slice(0, 2), selected]
      : shortlist;
  useEffect(() => {
    if (!store.loading && !store.refreshing) return scheduleStartupProbe();
  }, [store.loading, store.refreshing]);
  const select = async (id: string) => {
    try {
      await store.select(id);
    } catch {
      /* Store exposes the error and keeps the previous selection. */
    }
  };
  const install = async (id: string) => {
    setInstallError("");
    try {
      const result = await store.install(id);
      onInstall(result.job_id);
    } catch (cause) {
      setInstallError(getErrorMessage(cause));
    }
  };
  return (
    <section className="native-instances native-home" aria-label="开始游戏">
      <header className="native-page-heading">
        <div>
          <h1>开始游戏</h1>
        </div>
        {(selected || recordCount > 0) && (
          <div className="native-page-actions">
            <button className="button" onClick={onImport}>
              <PackagePlus size={16} /> 导入整合包
            </button>
            <button className="button" onClick={onCreate}>
              <Plus size={16} /> 下载游戏
            </button>
          </div>
        )}
      </header>
      {installError && (
        <p className="native-error" role="alert">
          {installError}
        </p>
      )}
      {readError && (
        <div className="native-error" role="alert">
          <span>{readError}</span>
          <button
            className="text-button"
            onClick={() => void store.refresh().catch(() => {})}
          >
            重试
          </button>
        </div>
      )}
      {recordCount > 0 && (
        <section
          className="native-record-notice"
          aria-labelledby="home-record-title"
        >
          <h2 id="home-record-title">{recordCount} 条实例记录需要检查</h2>
          <button
            type="button"
            className="button"
            onClick={() => onViewDiagnostics("")}
          >
            查看实例记录 <ChevronRight size={16} aria-hidden="true" />
          </button>
        </section>
      )}
      {selected && (
        <section
          className="native-current-instance"
          aria-label={`当前实例 ${selected.name}`}
        >
          <div className="native-world-art" aria-hidden="true">
            <Terrain cover="forest" />
            <VersionCover instance={selected} />
          </div>
          <div className="native-current-copy">
            <h2>{selected.name}</h2>
            <p>
              {versionSubtitle(selected)} ·{" "}
              {describeInstanceInstallState(selected)}
            </p>
            <dl className="native-instance-facts">
              <div>
                <dt>Java</dt>
                <dd>{describeInstanceJava(selected.java)}</dd>
              </div>
              <div>
                <dt>目录布局</dt>
                <dd>
                  {describeEffectiveIsolation(selected.effective_isolation)}
                </dd>
              </div>
            </dl>
          </div>
          <div className="native-current-actions">
            <NativeRuntime
              key={selected.id}
              instance={selected}
              compact
              onInstall={() => void install(selected.id)}
              onViewDiagnostics={() => onViewDiagnostics(selected.id)}
            />
            <div className="native-current-links">
              <button className="button" onClick={() => onEdit(selected.id)}>
                <Settings2 size={16} /> 管理实例
              </button>
              <button
                className="button"
                onClick={() =>
                  selected.source.id === "local-version"
                    ? onEdit(selected.id, "mods")
                    : onBrowseMods(selected.id)
                }
              >
                {selected.source.id === "local-version" ? "管理 Mod" : "获取模组"}
              </button>
            </div>
          </div>
        </section>
      )}
      {!selected && !store.loading && !store.refreshing && !readError && recordCount === 0 && (
        <section className="native-first-run">
          <div className="native-first-run-art" aria-hidden="true">
            <Terrain cover="forest" />
            <Box size={38} strokeWidth={1.4} />
          </div>
          <div className="native-first-run-copy">
            <h2>从第一个世界开始</h2>
            <p>选择 Minecraft 版本，或导入已有整合包。</p>
            <div className="native-first-run-actions">
              <button className="button button-primary" onClick={onCreate}>
                <Play size={16} /> 下载游戏
              </button>
              <button className="button" onClick={onImport}>导入本地整合包</button>
            </div>
            <button className="text-button" onClick={onChooseVersion}>
              查看本机版本 <ChevronRight size={14} />
            </button>
          </div>
        </section>
      )}
      {store.loading && <p className="native-list-loading" role="status">正在读取实例…</p>}
      {!!store.instances.length && <section className="native-library" aria-label="我的实例">
        <header className="native-section-heading">
          <div>
            <h2>
              我的实例 <span>{store.instances.length}</span>
            </h2>
          </div>
          <div className="native-page-actions native-library-actions">
            <label className="native-search">
              <Search size={15} />
              <input
                data-page-search
                aria-label="查找实例"
                placeholder="查找名称或版本"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
            <button className="button" onClick={onChooseVersion}>
              打开实例库 <ChevronRight size={16} />
            </button>
          </div>
        </header>
        {rows.length ? (
          <div className="native-instance-grid">
            {visibleRows.map((item) => (
              <div
                className={`native-instance-card ${selected?.id === item.id ? "selected" : ""}`}
                key={item.id}
              >
                <button
                  className="native-instance-select"
                  aria-pressed={selected?.id === item.id}
                  onClick={() => void select(item.id)}
                >
                  <VersionCover instance={item} />
                  <span className="native-instance-choice-copy">
                    <strong title={item.name}>{item.name}</strong>
                    <span>{versionSubtitle(item)}</span>
                    <small>{selected?.id === item.id ? "当前实例" : describeInstanceInstallState(item)}</small>
                  </span>
                </button>
                <button
                  className="icon-button"
                  aria-label={`管理 ${item.name}`}
                  onClick={() => onEdit(item.id)}
                >
                  <ChevronRight size={17} />
                </button>
              </div>
            ))}
          </div>
        ) : (
          <p className="native-empty-row">
            没有匹配的实例。{" "}
            <button className="text-button" onClick={() => setQuery("")}>清除搜索</button>
          </p>
        )}
      </section>}
    </section>
  );
}
