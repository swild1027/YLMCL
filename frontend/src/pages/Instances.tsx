import { useDeferredValue, useMemo, useState } from "react";
import {
  Box,
  Grid2X2,
  List,
  Play,
  Plus,
  Search,
  Star,
  Upload,
} from "lucide-react";
import { useLauncher } from "../lib/store";
import type { Instance } from "../lib/types";
import Terrain from "../components/Terrain";
import VirtualList from "../components/VirtualList";
import VirtualGrid from "../components/VirtualGrid";
import type { HomeProps } from "./Home";

export default function Instances({
  selectedId,
  onSelect,
  onCreate,
  onManage,
  onLaunch,
  onImport,
}: HomeProps & { onImport: () => void }) {
  const { instances, loading } = useLauncher();
  const [query, setQuery] = useState("");
  const search = useDeferredValue(query);
  const [filter, setFilter] = useState("all");
  const [layout, setLayout] = useState("grid");
  const [sort, setSort] = useState("recent");
  const filtered = useMemo(
    () =>
      instances
        .filter(
          (i) =>
            (filter !== "favorite" || i.favorite) &&
            `${i.name} ${i.version} ${i.loader}`
              .toLowerCase()
              .includes(search.toLowerCase()),
        )
        .sort((a, b) =>
          sort === "name"
            ? a.name.localeCompare(b.name, "zh")
            : sort === "version"
              ? b.version.localeCompare(a.version, undefined, { numeric: true })
              : Number(b.favorite) - Number(a.favorite),
        ),
    [instances, search, filter, sort],
  );
  const row = (i: Instance) => (
    <div className="instance-list-row">
      <Terrain cover={i.cover} />
      <button className="instance-identity" onClick={() => onManage(i)}>
        <strong>{i.name}</strong>
        <span>
          {i.version} · {i.loader}
        </span>
      </button>
      <span className="row-memory">{i.memoryMb / 1024} GB 内存</span>
      <button
        className="icon-button"
        aria-label={`启动 ${i.name}`}
        onClick={() => onLaunch(i)}
      >
        <Play size={16} />
      </button>
    </div>
  );
  const card = (i: Instance, virtual = false) => (
    <article
      key={i.id}
      className="library-card"
      style={virtual ? { height: "100%" } : undefined}
    >
      <button className="library-open" onClick={() => onManage(i)}>
        <div
          className="instance-art"
          style={virtual ? { height: 112 } : undefined}
        >
          <Terrain cover={i.cover} />
          <span className="loader-label">{i.loader}</span>
          {i.favorite && (
            <Star className="favorite-star" size={14} fill="currentColor" />
          )}
        </div>
        <div className="instance-caption">
          <div>
            <strong>{i.name}</strong>
            <span>
              Minecraft {i.version} · {i.memoryMb / 1024} GB
            </span>
          </div>
        </div>
      </button>
      <div className="library-actions">
        <button className="text-button" onClick={() => onSelect(i.id)}>
          {(selectedId || instances[0]?.id) === i.id ? "当前实例" : "设为当前"}
        </button>
        <button
          className="icon-button"
          aria-label={`启动 ${i.name}`}
          onClick={() => onLaunch(i)}
        >
          <Play size={16} />
        </button>
      </div>
    </article>
  );
  return (
    <div>
      <header className="page-header">
        <div>
          <div className="eyebrow">每个世界，各自精彩</div>
          <h1>
            游戏实例<span className="subtle-count">{instances.length}</span>
          </h1>
        </div>
        <div className="button-group">
          <button className="button" onClick={onImport}>
            <Upload size={16} />
            导入
          </button>
          <button className="button button-primary" onClick={onCreate}>
            <Plus size={16} />
            创建实例
          </button>
        </div>
      </header>
      <div className="tabs">
        <button
          className={filter === "all" ? "active" : ""}
          onClick={() => setFilter("all")}
        >
          全部实例
        </button>
        <button
          className={filter === "favorite" ? "active" : ""}
          onClick={() => setFilter("favorite")}
        >
          <Star size={14} />
          收藏
        </button>
      </div>
      <div className="list-toolbar">
        <label className="search-field">
          <Search size={16} />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索名称、版本或加载器"
            aria-label="搜索实例"
          />
          <kbd>/</kbd>
        </label>
        <span className="muted result-count">{filtered.length} 个实例</span>
        <select
          aria-label="实例排序"
          value={sort}
          onChange={(e) => setSort(e.target.value)}
        >
          <option value="recent">收藏优先</option>
          <option value="name">名称排序</option>
          <option value="version">版本排序</option>
        </select>
        <div className="segmented">
          <button
            className={layout === "grid" ? "active" : ""}
            aria-label="网格视图"
            aria-pressed={layout === "grid"}
            onClick={() => setLayout("grid")}
          >
            <Grid2X2 size={16} />
          </button>
          <button
            className={layout === "list" ? "active" : ""}
            aria-label="列表视图"
            aria-pressed={layout === "list"}
            onClick={() => setLayout("list")}
          >
            <List size={16} />
          </button>
        </div>
      </div>
      {loading ? (
        <div className="instance-grid">
          {[0, 1, 2].map((i) => (
            <div key={i} className="card-skeleton skeleton" />
          ))}
        </div>
      ) : !filtered.length ? (
        <div className="empty-state">
          <Box size={30} />
          <h2>{instances.length ? "没有匹配的实例" : "还没有游戏实例"}</h2>
          <p>
            {instances.length
              ? "试试其他关键词，或切换到全部实例。"
              : "创建一个实例，开始你的方块世界。"}
          </p>
          <button
            className="button"
            onClick={
              instances.length
                ? () => {
                    setQuery("");
                    setFilter("all");
                  }
                : onCreate
            }
          >
            {instances.length ? "清除筛选" : "创建实例"}
          </button>
        </div>
      ) : layout === "list" ? (
        <VirtualList
          items={filtered}
          rowHeight={88}
          renderItem={row}
          ariaLabel="游戏实例"
        />
      ) : filtered.length > 36 ? (
        <VirtualGrid
          items={filtered}
          renderItem={(instance) => card(instance, true)}
          ariaLabel="游戏实例"
        />
      ) : (
        <div className="instance-grid library-grid">
          {filtered.map((instance) => card(instance))}
        </div>
      )}
    </div>
  );
}
