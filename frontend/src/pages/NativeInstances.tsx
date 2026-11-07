import { useDeferredValue, useEffect, useMemo, useState } from "react";
import {
  Box,
  ChevronRight,
  PackagePlus,
  Play,
  Plus,
  Search,
  Settings2,
  Wrench,
} from "lucide-react";
import NativeRuntime from "../components/NativeRuntime";
import Terrain from "../components/Terrain";
import VirtualList from "../components/VirtualList";
import { scheduleStartupProbe } from "../lib/startupProbe";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import {
  describeEffectiveIsolation,
  describeInstanceComponents,
  describeInstanceInstallState,
  describeInstanceJava,
} from "../lib/instanceDisplay";
import "./secondary.css";
import "./native-product.css";

export default function NativeInstances({
  home = false,
  onCreate,
  onImport,
  onEdit,
  onInstall,
  onBrowseMods,
}: {
  home?: boolean;
  onCreate: () => void;
  onImport: () => void;
  onEdit: (id: string) => void;
  onInstall: (id: string) => void;
  onBrowseMods: (id: string) => void;
}) {
  const store = useNativeInstances();
  const [query, setQuery] = useState("");
  const search = useDeferredValue(query);
  const selected =
    store.instances.find((item) => item.id === store.selectedInstanceId) ??
    store.instances[0] ??
    null;
  const rows = useMemo(
    () =>
      store.instances.filter((item) =>
        `${item.name} ${describeInstanceComponents(item.components)}`
          .toLowerCase()
          .includes(search.trim().toLowerCase()),
      ),
    [store.instances, search],
  );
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
  const install = async (instance: InstanceSummary) => {
    try {
      const result = await store.install(instance.id);
      onInstall(result.job_id);
    } catch {
      /* Store exposes the service failure. */
    }
  };
  return (
    <section
      className={`native-instances ${home ? "native-home" : ""}`}
      aria-label={home ? "开始游戏" : "游戏实例"}
    >
      <header className="native-page-heading">
        <div>
          <h1>{home ? "开始游戏" : "游戏实例"}</h1>
          <p>
            {home
              ? "选择一个世界，继续你的冒险。"
              : "独立管理每个游戏版本、模组和存档。"}
          </p>
        </div>
        <div className="native-page-actions">
          <button className="button" onClick={onImport}>
            <PackagePlus size={16} /> 导入整合包
          </button>
          <button className="button button-primary" onClick={onCreate}>
            <Plus size={16} /> 下载游戏
          </button>
        </div>
      </header>
      {(store.error || store.launcherError) && (
        <div className="native-error" role="alert">
          <span>{store.error || store.launcherError}</span>
          <button
            className="text-button"
            onClick={() => void store.refresh().catch(() => {})}
          >
            重试
          </button>
        </div>
      )}
      {home && selected && (
        <section
          className="native-current-instance"
          aria-label={`当前实例 ${selected.name}`}
        >
          <div className="native-world-art" aria-hidden="true">
            <Terrain cover="forest" />
          </div>
          <div className="native-current-copy">
            <h2>{selected.name}</h2>
            <p>
              {describeInstanceComponents(selected.components)} ·{" "}
              {describeInstanceInstallState(selected)}
            </p>
            <dl className="native-instance-facts">
              <div>
                <dt>启动身份</dt>
                <dd>{selected.identity.name}</dd>
              </div>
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
              onInstall={() => void install(selected)}
            />
            <button
              className="button"
              onClick={() => onBrowseMods(selected.id)}
            >
              获取模组
            </button>
            <button className="button" onClick={() => onEdit(selected.id)}>
              <Settings2 size={16} /> 管理实例
            </button>
          </div>
        </section>
      )}
      {home && !selected && !store.loading && !store.error && (
        <section className="native-first-run">
          <Box size={36} strokeWidth={1.25} />
          <div>
            <h2>从第一个世界开始</h2>
            <p>下载游戏，或直接把 .mrpack 整合包拖入窗口，开始安装。</p>
          </div>
          <div className="native-first-run-actions">
            <button className="button button-primary" onClick={onCreate}>
              <Play size={16} /> 下载游戏
            </button>
            <button className="button" onClick={onImport}>
              导入本地整合包
            </button>
          </div>
        </section>
      )}
      <section className="native-library" aria-label="我的实例">
        <header className="native-section-heading">
          <div>
            <h2>
              {home ? "我的实例" : "全部实例"}{" "}
              <span>{store.instances.length}</span>
            </h2>
            {home && <p>选择实例后即可安装、启动或管理。</p>}
          </div>
          <label className="native-search">
            <Search size={15} />
            <input
              aria-label="查找实例"
              placeholder="查找名称或版本"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>
        </header>
        {store.loading ? (
          <div className="native-list-loading" role="status">
            正在读取实例…
          </div>
        ) : rows.length ? (
          home ? (
            <div className="native-instance-grid">
              {rows.slice(0, 3).map((item) => (
                <div
                  className={`native-instance-card ${selected?.id === item.id ? "selected" : ""}`}
                  key={item.id}
                >
                  <button
                    className="native-instance-select"
                    aria-pressed={selected?.id === item.id}
                    onClick={() => void select(item.id)}
                  >
                    <Box size={23} strokeWidth={1.4} />
                    <strong>{item.name}</strong>
                    <span>{describeInstanceComponents(item.components)}</span>
                    <small>{describeInstanceInstallState(item)}</small>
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
            <VirtualList
              items={rows}
              rowHeight={76}
              maxVisibleRows={7}
              ariaLabel="真实实例列表"
              renderItem={(item) => (
                <div
                  className={`native-instance-row ${selected?.id === item.id ? "selected" : ""}`}
                >
                  <button
                    className="native-row-select"
                    onClick={() => void select(item.id)}
                    aria-pressed={selected?.id === item.id}
                  >
                    <strong>{item.name}</strong>
                    <span>
                      {describeInstanceComponents(item.components)} ·{" "}
                      {describeInstanceInstallState(item)}
                    </span>
                  </button>
                  <button
                    className="button"
                    onClick={() => onBrowseMods(item.id)}
                  >
                    获取模组
                  </button>
                  <button className="button" onClick={() => void install(item)}>
                    <Wrench size={14} />{" "}
                    {item.installed ? "校验 / 维修" : "安装"}
                  </button>
                  <button
                    className="icon-button"
                    aria-label={`管理 ${item.name}`}
                    onClick={() => onEdit(item.id)}
                  >
                    <Settings2 size={17} />
                  </button>
                </div>
              )}
            />
          )
        ) : (
          <p className="native-empty-row">
            {store.instances.length
              ? "没有匹配的实例。"
              : "还没有实例。创建或拖入一个整合包即可开始。"}
          </p>
        )}
      </section>
      {!!store.issues.length && (
        <details className="native-record-issues">
          <summary>
            {store.issues.length} 条实例记录需要处理（原文件保留）
          </summary>
          <ul>
            {store.issues.map((issue) => (
              <li key={issue.path}>
                <code>{issue.path}</code>
                <p>{issue.message}</p>
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}
