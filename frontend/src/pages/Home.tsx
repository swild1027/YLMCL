import {
  ArrowRight,
  Box,
  ChevronRight,
  Clock3,
  Download,
  FolderOpen,
  Play,
  Plus,
  Settings2,
} from "lucide-react";
import { useLauncher } from "../lib/store";
import type { Instance } from "../lib/types";
import Terrain from "../components/Terrain";

export interface HomeProps {
  selectedId: string;
  onSelect: (id: string) => void;
  onCreate: () => void;
  onManage: (instance: Instance) => void;
  onLaunch: (instance: Instance) => void;
  onNavigate: (route: string) => void;
}
export default function Home({
  selectedId,
  onSelect,
  onCreate,
  onManage,
  onLaunch,
  onNavigate,
}: HomeProps) {
  const { instances, tasks, loading, account } = useLauncher();
  const selected = instances.find((i) => i.id === selectedId) ?? instances[0];
  return (
    <div className="home-page">
      <header className="page-header">
        <div>
          <div className="eyebrow">你的下一次冒险</div>
          <h1>
            开始游戏<span className="heading-dot">.</span>
          </h1>
        </div>
        <button className="button" onClick={onCreate}>
          <Plus size={16} />
          创建实例
        </button>
      </header>
      {loading ? (
        <div
          className="world-skeleton skeleton"
          aria-label="正在加载游戏实例"
        />
      ) : selected ? (
        <section className="world-panel" aria-label="当前游戏实例">
          <div className="world-art">
            <Terrain cover={selected.cover} />
            <span className="coordinate">OVERWORLD / {selected.version}</span>
          </div>
          <div className="world-content">
            <div className="world-status">
              <span className="status-dot" />
              已选择的世界
            </div>
            <h2>{selected.name}</h2>
            <p>
              {selected.description || "从一块方块开始，建造属于你的世界。"}
            </p>
            <div className="world-tags">
              <span>
                <Box size={13} />
                {selected.version}
              </span>
              <span>
                {selected.loader === "Vanilla" ? "原版" : selected.loader}
              </span>
              <span>
                <Clock3 size={13} />
                {selected.playTimeMinutes
                  ? `${(selected.playTimeMinutes / 60).toFixed(1)} 小时`
                  : "还未出发"}
              </span>
            </div>
          </div>
          <div className="world-launch">
            <div>
              <span className="muted">当前玩家</span>
              <strong>{account.name}</strong>
            </div>
            <button
              className="button button-primary launch-button"
              onClick={() => onLaunch(selected)}
            >
              <Play size={17} fill="currentColor" />
              启动游戏
              <ArrowRight size={16} />
            </button>
            <button
              className="icon-button world-manage"
              aria-label="管理当前实例"
              onClick={() => onManage(selected)}
            >
              <Settings2 size={19} />
            </button>
          </div>
        </section>
      ) : (
        <section className="empty-state">
          <Box size={32} />
          <h2>从第一个世界开始</h2>
          <p>创建一个游戏实例，把版本、模组和存档放在一起。</p>
          <button className="button button-primary" onClick={onCreate}>
            创建实例
          </button>
        </section>
      )}
      <section className="recent-section">
        <header className="section-heading">
          <div>
            <h2>
              我的实例 <span className="subtle-count">{instances.length}</span>
            </h2>
            <p>熟悉的世界，总在这里。</p>
          </div>
          <button
            className="text-button"
            onClick={() => onNavigate("instances")}
          >
            管理全部
            <ChevronRight size={14} />
          </button>
        </header>
        <div className="instance-grid">
          {loading
            ? [0, 1, 2].map((i) => (
                <div key={i} className="instance-card skeleton card-skeleton" />
              ))
            : instances.slice(0, 3).map((instance) => (
                <button
                  key={instance.id}
                  className={`instance-card ${selected?.id === instance.id ? "is-selected" : ""}`}
                  onClick={() => onSelect(instance.id)}
                  onDoubleClick={() => onManage(instance)}
                  aria-pressed={selected?.id === instance.id}
                >
                  <div className="instance-art">
                    <Terrain cover={instance.cover} />
                    <span className="loader-label">
                      {instance.loader === "Vanilla" ? "原版" : instance.loader}
                    </span>
                  </div>
                  <div className="instance-caption">
                    <div>
                      <strong>{instance.name}</strong>
                      <span>Minecraft {instance.version}</span>
                    </div>
                    <span className="selection-mark">
                      {selected?.id === instance.id ? (
                        "已选择"
                      ) : (
                        <ChevronRight size={16} />
                      )}
                    </span>
                  </div>
                </button>
              ))}
        </div>
      </section>
      <section className="home-bottom">
        <button
          className="discovery-row"
          onClick={() => onNavigate("resources")}
        >
          <span className="voxel-mark" aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
          <div>
            <span className="eyebrow">给世界加点新东西</span>
            <h2>下一种玩法，由你发现</h2>
            <p>整合包、模组、光影与资源包</p>
          </div>
          <ArrowRight size={22} />
        </button>
        <div className="quick-links">
          <button onClick={() => onNavigate("downloads")}>
            <Download size={17} />
            <div>
              <strong>下载任务</strong>
              <span>
                {
                  tasks.filter((t) =>
                    ["downloading", "queued", "paused"].includes(t.status),
                  ).length
                }{" "}
                个模拟任务
              </span>
            </div>
            <ChevronRight size={15} />
          </button>
          <button onClick={() => onNavigate("java")}>
            <FolderOpen size={17} />
            <div>
              <strong>运行环境</strong>
              <span>管理 Java 与版本兼容</span>
            </div>
            <ChevronRight size={15} />
          </button>
        </div>
      </section>
      <div className="home-footnote">
        <span>方块很小，世界很大。</span>
        <span>YLMCL / 让每次出发更简单</span>
      </div>
    </div>
  );
}
