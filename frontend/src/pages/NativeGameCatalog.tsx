import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  Box,
  Check,
  ChevronDown,
  ChevronRight,
  Search,
} from "lucide-react";
import NativeAcquireForm from "../components/NativeAcquireForm";
import { coverImage } from "../lib/coverImages";
import ResourceItem from "../components/ResourceItem";
import VersionFacts from "../components/VersionFacts";
import {
  gameCatalogGroup,
  type GameCatalogGroup,
} from "../lib/gameCatalogGroup";
import { getErrorMessage } from "../lib/gateway";
import { nativeCatalogGateway } from "../lib/nativeCatalogGateway";
import {
  canTryComponent,
  selectGameVersion,
  selectComponent,
  type CatalogSnapshot,
  type GameCatalogSnapshot,
} from "../lib/acquisition";

type GameVersion = GameCatalogSnapshot["versions"][number];
const loaderClasses = [
  ["fabric", "Fabric Loader"],
  ["forge", "Forge"],
  ["neoforge", "NeoForge"],
] as const;
type LoaderId = (typeof loaderClasses)[number][0];
type Lane = { snapshot?: CatalogSnapshot; error?: string };
const versionOrder = new Intl.Collator("en", {
  numeric: true,
  sensitivity: "base",
});
const groups = [
  ["release", "正式版"],
  ["snapshot", "测试版与快照"],
  ["special", "特殊版本"],
  ["historical", "历史版本"],
  ["unknown", "其他版本"],
] as const;
type ChooseVersion = (id: string, trigger: HTMLButtonElement) => void;

function VersionBlock({
  channel,
  featured = false,
  size,
}: {
  channel?: GameCatalogGroup;
  featured?: boolean;
  size: number;
}) {
  if (!featured && (!channel || channel === "unknown"))
    return <Box size={size} aria-hidden="true" />;
  const block =
    channel === "special"
      ? "endStone"
      : featured
        ? "mycelium"
        : channel === "snapshot"
          ? "sand"
          : channel === "historical"
            ? "dirt"
            : undefined;
  return <ResourceItem category="game" block={block} size={size} />;
}

function ReleaseRow({
  item,
  onChoose,
  featured = false,
}: {
  item: GameVersion;
  onChoose: ChooseVersion;
  featured?: boolean;
}) {
  const group = gameCatalogGroup(item);
  return (
    <li>
      <button
        className="game-release-row"
        onClick={(event) => onChoose(item.id, event.currentTarget)}
      >
        <VersionBlock
          channel={group}
          featured={featured}
          size={featured ? 40 : 32}
        />
        <span>
          <strong>{item.id}</strong>
          <VersionFacts published={item.released} channel={group} />
        </span>
        <ChevronRight
          className="release-row-forward"
          size={16}
          aria-hidden="true"
        />
      </button>
    </li>
  );
}

function VersionGroup({
  title,
  versions,
  onChoose,
}: {
  title: string;
  versions: GameVersion[];
  onChoose: ChooseVersion;
}) {
  const [expanded, setExpanded] = useState(false);
  const [limit, setLimit] = useState(40);
  if (!versions.length) return null;
  return (
    <details
      className="game-catalog-group"
      onToggle={(e) => setExpanded(e.currentTarget.open)}
    >
      <summary>
        <strong>{title}</strong>
        <span>{versions.length} 个版本</span>
        <ChevronDown size={18} />
      </summary>
      {expanded && (
        <>
          <ul className="game-release-list">
            {versions.slice(0, limit).map((item) => (
              <ReleaseRow key={item.id} item={item} onChoose={onChoose} />
            ))}
          </ul>
          {versions.length > limit && (
            <button
              className="button catalog-more"
              onClick={() => setLimit((n) => n + 80)}
            >
              显示更多版本
            </button>
          )}
        </>
      )}
    </details>
  );
}
export default function NativeGameCatalog({
  onOpenJob,
}: {
  onOpenJob: (id: string) => void;
}) {
  const [games, setGames] = useState<GameCatalogSnapshot | null>(null);
  const [gameError, setGameError] = useState("");
  const [gameReload, setGameReload] = useState(0);
  const [query, setQuery] = useState("");
  const [searchLimit, setSearchLimit] = useState(40);
  const opener = useRef<{ element: HTMLButtonElement; scrollTop: number }>(
    null,
  );
  const backButton = useRef<HTMLButtonElement>(null);
  const [selection, setSelection] = useState({
    gameVersion: "",
    componentId: "",
    componentVersion: "",
  });
  const remembered = useRef(new Map<string, typeof selection>());
  const version = selection.gameVersion;
  const [lanes, setLanes] = useState<{
    version: string;
    entries: Partial<Record<LoaderId, Lane>>;
  }>();
  const [reload, setReload] = useState({ version: "", attempt: 0 });
  const [opened, setOpened] = useState<Record<string, boolean>>({});
  const [limits, setLimits] = useState<Record<string, number>>({});
  useEffect(() => {
    let active = true;
    setGames(null);
    setGameError("");
    nativeCatalogGateway
      .games({})
      .then((value) => {
        if (active) setGames(value);
      })
      .catch((error) => {
        if (active) setGameError(getErrorMessage(error));
      });
    return () => {
      active = false;
    };
  }, [gameReload]);
  useEffect(() => {
    let active = true;
    if (!version) return;
    setLanes({ version, entries: {} });
    for (const [id] of loaderClasses) {
      const publish = (lane: Lane) => {
        if (active)
          setLanes((old) => ({
            version,
            entries: {
              ...(old?.version === version ? old.entries : {}),
              [id]: lane,
            },
          }));
      };
      void nativeCatalogGateway
        .components(
          { game_version: version, component_ids: [id] },
          reload.version === version && reload.attempt > 0,
        )
        .then(
          (snapshot) => publish({ snapshot }),
          (error) => publish({ error: getErrorMessage(error) }),
        );
    }
    return () => {
      active = false;
    };
  }, [version, reload]);
  function retry() {
    setReload((old) => ({ version, attempt: old.attempt + 1 }));
  }
  function choose(id: string, trigger?: HTMLButtonElement) {
    if (trigger)
      opener.current = {
        element: trigger,
        scrollTop: trigger.closest(".center-pane")?.scrollTop ?? 0,
      };
    if (version) remembered.current.set(version, selection);
    if (reload.version) setReload({ version: "", attempt: 0 });
    setOpened({});
    setLimits({});
    setSelection(
      remembered.current.get(id) ?? selectGameVersion(selection, id),
    );
  }
  useLayoutEffect(() => {
    if (version) {
      backButton.current?.closest(".center-pane")?.scrollTo(0, 0);
      backButton.current?.focus({ preventScroll: true });
    } else if (opener.current) {
      const { element, scrollTop } = opener.current;
      element.closest(".center-pane")?.scrollTo(0, scrollTop);
      element.focus({ preventScroll: true });
      opener.current = null;
    }
  }, [version]);
  const current = lanes?.version === version ? lanes.entries : {};
  const available = (id: LoaderId) =>
    current[id]?.snapshot?.components.find(
      (entry) =>
        entry.id === id && canTryComponent(entry) && !!entry.versions?.length,
    );
  const selectedId = selection.componentId as LoaderId;
  const selectedLane = current[selectedId];
  const selectionNotice =
    selection.componentId &&
    !!selectedLane?.snapshot &&
    !available(selectedId)?.versions?.includes(selection.componentVersion);
  const allDone = loaderClasses.every(([id]) => current[id]);
  const failures = Object.values(current).flatMap(
    (lane) => lane.snapshot?.failures ?? [],
  );
  const errors = loaderClasses.flatMap(([id, name]) =>
    current[id]?.error ? [{ id, name, error: current[id].error }] : [],
  );
  const chosenGame = games?.versions.find((item) => item.id === version);
  const chosenGroup = chosenGame && gameCatalogGroup(chosenGame);
  const latest = [games?.latest_release, games?.latest_snapshot]
    .filter((id, index, ids) => id && ids.indexOf(id) === index)
    .flatMap((id) => games?.versions.find((item) => item.id === id) ?? []);
  const needle = query.trim().toLowerCase();
  const matches = needle
    ? (games?.versions.filter((item) =>
        item.id.toLowerCase().includes(needle),
      ) ?? [])
    : [];
  return (
    <section
      aria-label="游戏版本目录"
      className="game-acquisition"
      data-configuring={!!version}
    >
      <div className="game-catalog-list" hidden={Boolean(version)}>
        {(games || !gameError) && (
          <label className="catalog-search-input game-version-search">
            <Search size={17} aria-hidden="true" />
            <input
              type="search"
              aria-label="搜索游戏版本"
              disabled={!games}
              placeholder="搜索版本，如 1.21.1"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setSearchLimit(40);
              }}
            />
          </label>
        )}
        {!games && !gameError && (
          <div className="game-catalog-loading">
            <p role="status">正在读取游戏版本…</p>
            <div aria-hidden="true">
              <i />
              <i />
              <i />
            </div>
          </div>
        )}
        {gameError && (
          <p role="alert">
            版本目录读取失败：{gameError}{" "}
            <button
              className="button"
              onClick={() => setGameReload((n) => n + 1)}
            >
              重试
            </button>
          </p>
        )}
        {needle && games && (
          <section className="game-search-results" aria-label="版本搜索结果">
            <h2>
              {matches.length
                ? `${matches.length} 个匹配版本`
                : "没有匹配的游戏版本"}
            </h2>
            {matches.length > 0 && (
              <ul className="game-release-list">
                {matches.slice(0, searchLimit).map((item) => (
                  <ReleaseRow key={item.id} item={item} onChoose={choose} />
                ))}
              </ul>
            )}
            {matches.length > searchLimit && (
              <button
                className="button catalog-more"
                onClick={() => setSearchLimit((limit) => limit + 80)}
              >
                显示更多版本
              </button>
            )}
            {!matches.length && (
              <button className="text-button" onClick={() => setQuery("")}>
                清除搜索
              </button>
            )}
          </section>
        )}
        {!needle && latest.length > 0 && (
          <section className="game-latest" aria-label="最新版本">
            <h3>最新版本</h3>
            <ul className="game-release-list">
              {latest.map((item) => (
                <ReleaseRow
                  key={item.id}
                  item={item}
                  onChoose={choose}
                  featured
                />
              ))}
            </ul>
          </section>
        )}
        {!needle &&
          games &&
          groups.map(([channel, title]) => (
            <VersionGroup
              key={channel}
              title={title}
              versions={games.versions.filter(
                (item) => gameCatalogGroup(item) === channel,
              )}
              onChoose={choose}
            />
          ))}
        {games?.empty_reason && <p role="status">{games.empty_reason}</p>}
      </div>
      {version && (
        <>
          <header className="game-chosen-header">
            <button
              className="button catalog-back"
              ref={backButton}
              aria-label="返回游戏版本列表"
              onClick={() => choose("")}
            >
              <ArrowLeft size={18} />
              返回
            </button>
            <VersionBlock channel={chosenGroup} size={52} />
            <div>
              <h3>Minecraft {version}</h3>
              <VersionFacts
                published={chosenGame?.released}
                channel={chosenGroup}
              />
            </div>
          </header>
        </>
      )}
      <div className="install-bench">
        <NativeAcquireForm
          version={version}
          componentId={selection.componentId}
          componentVersion={selection.componentVersion}
          onOpenJob={onOpenJob}
          blockedReason={
            !selection.componentId
              ? undefined
              : !selectedLane
                ? "正在核对所选加载器版本…"
                : !selectedLane.snapshot
                  ? "未能核对加载器版本。可重试读取组件，或清除加载器后安装原版。"
                  : selectionNotice
                    ? "所选加载器版本已不可用。请重选，或清除加载器后安装原版。"
                    : undefined
          }
        />
      </div>
      {version && (
        <section className="game-components" aria-label="基础组件选择">
          <div
            className="game-components-heading"
            id="loader-heading"
            tabIndex={-1}
          >
            <div>
              <h3>模组加载器</h3>
              <p>想玩纯原版？无需添加。玩模组时再选对应的加载器。</p>
            </div>
            {selection.componentId && (
              <button
                className="button"
                onClick={() =>
                  setSelection((old) => ({
                    ...old,
                    componentId: "",
                    componentVersion: "",
                  }))
                }
              >
                清除组件
              </button>
            )}
          </div>
          {selectionNotice && (
            <div className="journey-warning">
              <p role="status">
                此前选择的组件版本已不可用，请重新选择组件或确认安装纯净原版。
              </p>
              <button
                type="button"
                className="button"
                onClick={() =>
                  setSelection((old) => ({
                    ...old,
                    componentId: "",
                    componentVersion: "",
                  }))
                }
              >
                确认改装原版
              </button>
            </div>
          )}
          {loaderClasses.map(([loaderId, name]) => {
            const lane = current[loaderId];
            const entry = available(loaderId);
            const selected = selection.componentId === loaderId;
            const versions = (entry?.versions ?? []).slice().sort((a, b) => {
              const base = versionOrder.compare(
                b.split("-")[0],
                a.split("-")[0],
              );
              return (
                base ||
                Number(a.includes("-")) - Number(b.includes("-")) ||
                versionOrder.compare(b, a)
              );
            });
            return (
              <details
                className="game-catalog-group component-group"
                key={loaderId}
                open={opened[loaderId] ?? false}
                onToggle={(e) => {
                  const open = e.currentTarget.open;
                  setOpened((old) =>
                    old[loaderId] === open ? old : { ...old, [loaderId]: open },
                  );
                }}
              >
                <summary>
                  <img
                    className="loader-art"
                    src={coverImage(loaderId, false)}
                    width={32}
                    height={32}
                    alt=""
                  />
                  <strong>{name}</strong>
                  <span className={selected ? "component-chosen" : undefined}>
                    {!lane
                      ? "查询中…"
                      : lane.error
                        ? "暂不可用"
                        : selected
                          ? selection.componentVersion
                          : entry
                            ? "不添加"
                            : "无兼容版本"}
                  </span>
                  <ChevronDown size={18} />
                </summary>
                {opened[loaderId] && (
                  <>
                    {!lane && (
                      <p className="loader-lane-status" role="status">
                        正在查询 {name} 的发行版本…
                      </p>
                    )}
                    {lane?.snapshot && !entry && (
                      <p className="loader-lane-status">没有可选发行版。</p>
                    )}
                    {entry && (
                      <ul
                        className="game-release-list"
                        aria-label={`${name}版本`}
                      >
                        <li>
                          <button
                            className="component-version-row"
                            aria-pressed={!selected}
                            onClick={() => {
                              if (selected)
                                setSelection((old) => ({
                                  ...old,
                                  componentId: "",
                                  componentVersion: "",
                                }));
                            }}
                          >
                            <span>不添加 {name}</span>
                            {!selected && <Check size={17} />}
                          </button>
                        </li>
                        {versions.slice(0, limits[loaderId] ?? 12).map((id) => {
                          const info = entry.version_details?.find(
                            (item) => item.version === id,
                          );
                          const checked =
                            selected && selection.componentVersion === id;
                          return (
                            <li key={id}>
                              <button
                                className="component-version-row"
                                aria-pressed={checked}
                                onClick={() =>
                                  setSelection((old) =>
                                    selectComponent(old, entry, id),
                                  )
                                }
                              >
                                <span>
                                  <strong>{id}</strong>
                                  <VersionFacts
                                    published={info?.published_at}
                                    channel={info?.release_channel}
                                  />
                                </span>
                                {checked && (
                                  <Check size={18} aria-hidden="true" />
                                )}
                              </button>
                            </li>
                          );
                        })}
                      </ul>
                    )}
                    {versions.length > (limits[loaderId] ?? 12) && (
                      <button
                        className="button catalog-more"
                        onClick={() =>
                          setLimits((old) => ({
                            ...old,
                            [loaderId]: (old[loaderId] ?? 12) + 24,
                          }))
                        }
                      >
                        显示更多版本
                      </button>
                    )}
                  </>
                )}
              </details>
            );
          })}
          {errors.length > 0 && (
            <div className="loader-source-problem">
              <p role="alert">
                {errors.map((row) => row.name + "：" + row.error).join("；")}
              </p>
              <button className="button" onClick={retry}>
                重试
              </button>
            </div>
          )}
          {failures.length > 0 && (
            <details className="catalog-source-errors">
              <summary>部分组件来源暂时不可用</summary>
              {failures.map((failure, i) => (
                <p role="alert" key={i}>
                  {getErrorMessage(failure)}
                </p>
              ))}
              <button className="button" onClick={retry}>
                重新读取组件
              </button>
            </details>
          )}
          {allDone &&
            !errors.length &&
            !failures.length &&
            !loaderClasses.some(([id]) => available(id)) && (
              <p className="muted">
                此版本暂无可安装的附加组件，可以直接安装原版。
              </p>
            )}
        </section>
      )}
    </section>
  );
}
