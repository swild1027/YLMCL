import {useWorkspace} from "../lib/personalWorkspace";
import { useDeferredValue, useEffect, useMemo, useState } from "react";
import {
  ChevronRight,
  PackagePlus,
  Play,
  Puzzle,
  Plus,
  Search,
  Settings2,
} from "lucide-react";
import NativeRuntime from "../components/NativeRuntime";
import {
  InstanceChoice,
  LaunchScene,
  ResourceLinks,
} from "../components/LaunchWorkspace";
import { VersionCover, versionSubtitle } from "../components/VersionArtwork";
import PlayerNote from "../components/PlayerNote";
import { getErrorMessage } from "../lib/gateway";
import { scheduleStartupProbe } from "../lib/startupProbe";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  describeInstanceInstallState,
} from "../lib/instanceDisplay";
import "./secondary.css";
import "./native-product.css";

export default function NativeInstances({
  onCreate,
  onChooseVersion,
  onImport,
  onEdit,
  onInstall,
  query,
  onQueryChange: setQuery,
  onViewDiagnostics,
}: {
  onCreate: () => void;
  onChooseVersion: () => void;
  onImport: () => void;
  onEdit: (id: string, tab?: "overview" | "mods") => void;
  onInstall: (id: string) => void;
  query: string;
  onQueryChange: (value: string) => void;
  onViewDiagnostics: (id: string, attempt?: string) => void;
}) {
  const store = useNativeInstances();
  const {layout}=useWorkspace();
  const [editingNote, setEditingNote] = useState(false);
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
  const library = layout.library && selected && (
          <section className="home-library" aria-label="我的实例">
            <header className="home-section-title">
              <h2>
                我的实例 <span>{store.instances.length}</span>
              </h2>
              <button className="text-button" onClick={onChooseVersion}>
                打开实例库 <ChevronRight size={15} />
              </button>
            </header>
            <label className="home-search">
              <Search size={16} />
              <input
                type="search"
                data-page-search
                aria-label="查找实例"
                placeholder="查找名称或版本"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </label>
            {rows.length ? (
              <div className="home-instance-list">
                {visibleRows.map((item) => (
                  <InstanceChoice
                    key={item.id}
                    name={item.name}
                    subtitle={
                      versionSubtitle(item) +
                      " · " +
                      describeInstanceInstallState(item)
                    }
                    artwork={<VersionCover instance={item} />}
                    selected={selected.id === item.id}
                    onSelect={() => void select(item.id)}
                    onManage={() => onEdit(item.id)}
                  />
                ))}
              </div>
            ) : (
              <p className="native-empty-row">
                没有匹配的实例。{" "}
                <button className="text-button" onClick={() => setQuery("")}>
                  清除搜索
                </button>
              </p>
            )}
          </section>
        );
  const resources = layout.resources && !store.loading && (
          <ResourceLinks
            instance={selected?.installed ? selected.id : undefined}
          />
        );
  const shelves = (layout.order === "library" ? [library, resources] : [resources, library]).filter(Boolean);
  return (
    <section className="native-instances native-home" data-launch-instance={selected?.id} aria-label="开始游戏">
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
      <div className="player-shelf" data-paired={Boolean(selected && shelves.length)}>
      {selected && (
        <LaunchScene
          current
          artwork={<VersionCover instance={selected} />}
          title={selected.name}
          meta={
            <>
              {versionSubtitle(selected)} <span>·</span>{" "}
              {describeInstanceInstallState(selected)}
            </>
          }
          footer={
            <>
              {selected.play_note && <button className="home-inline-note" onClick={() => setEditingNote(true)} title="编辑便签">{selected.play_note}</button>}
              <div className="launch-tools">
                <button className="button" onClick={() => onEdit(selected.id)}>
                  <Settings2 size={15} /> 管理实例
                </button>
                <button
                  className="button"
                  onClick={() => onEdit(selected.id, "mods")}
                >
                  <Puzzle size={15} /> 管理 Mod
                </button>
              </div>
            </>
          }
        >
          <NativeRuntime
            key={selected.id}
            instance={selected}
            compact
            onInstall={() => void install(selected.id)}
            onViewDiagnostics={(attempt) => onViewDiagnostics(selected.id, attempt)}
          />
        </LaunchScene>
      )}
      {!selected &&
        !store.loading &&
        !store.refreshing &&
        !readError &&
        recordCount === 0 && (
          <LaunchScene
            title="从第一个世界开始"
            meta="选择 Minecraft 版本，或导入已有整合包。"
            footer={
              <button className="text-button" onClick={onChooseVersion}>
                查看本机版本 <ChevronRight size={15} />
              </button>
            }
          >
            <button className="button button-primary" onClick={onCreate}>
              <Play size={16} /> 下载游戏
            </button>
            <button className="button" onClick={onImport}>
              导入本地整合包
            </button>
          </LaunchScene>
        )}
      {shelves[0] && <div className="shelf-companion">{shelves[0]}</div>}
      </div>
      {store.loading && (
        <p className="native-list-loading" role="status">
          正在读取实例…
        </p>
      )}

      {editingNote && selected && <PlayerNote key={selected.id} id={selected.id} previous={selected.play_note}
        onClose={() => setEditingNote(false)} onSave={() => { void store.refresh().catch(() => {}); }} />}
      {layout.note&&<p className="home-player-message">{layout.note}</p>}
      {shelves[1] && <div className="shelf-bottom">{shelves[1]}</div>}
    </section>
  );
}
