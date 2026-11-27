import {
  ChevronRight,
  Clock3,
  PackagePlus,
  Play,
  Plus,
  Settings2,
  UserRound,
} from "lucide-react";
import {
  InstanceChoice,
  LaunchScene,
  ResourceLinks,
} from "../components/LaunchWorkspace";
import { useLauncher } from "../lib/store";
import type { Instance } from "../lib/types";
import Terrain from "../components/Terrain";

export interface HomeProps {
  selectedId: string;
  onSelect: (id: string) => void;
  onCreate: () => void;
  onImport: () => void;
  onManage: (instance: Instance) => void;
  onLaunch: (instance: Instance) => void;
  onNavigate: (route: string) => void;
}
export default function Home({
  selectedId,
  onSelect,
  onCreate,
  onManage,
  onImport,
  onLaunch,
  onNavigate,
}: HomeProps) {
  const { instances, loading, account } = useLauncher("instances", "loading", "account");
  const selected = instances.find((i) => i.id === selectedId) ?? instances[0];
  const shortlist = instances.slice(0, 3);
  if (selected && !shortlist.includes(selected))
    shortlist[shortlist.length - 1] = selected;
  return (
    <div className="home-page">
      <header className="page-header">
        <h1>开始游戏</h1>
        {selected && (
          <div className="button-group">
            <button className="button" onClick={onImport}>
              <PackagePlus size={16} /> 导入整合包
            </button>
            <button className="button" onClick={onCreate}>
              <Plus size={16} /> 下载游戏
            </button>
          </div>
        )}
      </header>
      {loading ? (
        <div
          className="world-skeleton skeleton"
          aria-label="正在加载游戏实例"
        />
      ) : selected ? (
        <LaunchScene
          current
          title={selected.name}
          meta={
            <>
              Minecraft {selected.version} <span>·</span>{" "}
              {selected.loader === "Vanilla" ? "原版" : selected.loader}
            </>
          }
          footer={
            <>
              <dl className="scene-facts">
                <div>
                  <dt>
                    <UserRound size={15} /> 当前玩家
                  </dt>
                  <dd>{account.name}</dd>
                </div>
                <div>
                  <dt>
                    <Clock3 size={15} /> 游玩时长
                  </dt>
                  <dd>
                    {selected.playTimeMinutes
                      ? (selected.playTimeMinutes / 60).toFixed(1) + " 小时"
                      : "尚未游玩"}
                  </dd>
                </div>
              </dl>
              <button className="button" onClick={() => onManage(selected)}>
                <Settings2 size={15} /> 管理当前实例
              </button>
            </>
          }
        >
          <button
            className="button button-primary"
            onClick={() => onLaunch(selected)}
          >
            <Play size={16} /> 启动游戏
          </button>
          {selected.description && (
            <p className="launch-note">{selected.description}</p>
          )}
        </LaunchScene>
      ) : (
        <LaunchScene
          title="从第一个世界开始"
          meta="选择 Minecraft 版本，或导入已有整合包。"
        >
          <button className="button button-primary" onClick={onCreate}>
            <Play size={16} /> 下载游戏
          </button>
          <button className="button" onClick={onImport}>
            导入本地整合包
          </button>
        </LaunchScene>
      )}
      {!loading && (
        <div className={selected ? "home-columns" : "home-columns empty"}>
          {selected && (
            <section className="home-library" aria-label="我的实例">
              <header className="home-section-title">
                <h2>
                  我的实例 <span>{instances.length}</span>
                </h2>
                <button
                  className="text-button"
                  onClick={() => onNavigate("instances")}
                >
                  打开实例库 <ChevronRight size={15} />
                </button>
              </header>
              <div className="home-instance-list">
                {shortlist.map((item) => (
                  <InstanceChoice
                    key={item.id}
                    name={item.name}
                    subtitle={`Minecraft ${item.version} · ${item.loader === "Vanilla" ? "原版" : item.loader}`}
                    artwork={<Terrain cover={item.cover} />}
                    selected={selected.id === item.id}
                    onSelect={() => onSelect(item.id)}
                    onManage={() => onManage(item)}
                  />
                ))}
              </div>
            </section>
          )}
          <ResourceLinks />
        </div>
      )}
    </div>
  );
}
