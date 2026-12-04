import { blockImages } from "../lib/coverImages";
import {ActiveLandscape} from "./HomeLandscape";
import type { ReactNode } from "react";
import { Check, ChevronRight, Settings2 } from "lucide-react";
import { downloadHash } from "../lib/downloadCenter";
import ResourceItem from "./ResourceItem";
import "./launch-workspace.css";

export function LaunchScene({
  title,
  current,
  artwork,
  meta,
  children,
  footer,
}: {
  title: string;
  current?: boolean;
  artwork?: ReactNode;
  meta: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
}) {
  return (
    <section
      className="launch-scene"
      aria-label={current ? `当前实例 ${title}` : title}
    >
      <ActiveLandscape>
        <div className="launch-copy world-caption">
          <div className="world-identity">
            <span className="world-emblem" aria-hidden="true">{artwork ?? <img src={blockImages.grass} alt="" />}</span>
            <div className="world-typeset">
              {current && <span className="launch-context">当前实例</span>}
              <h2>{title}</h2>
              <div className="launch-meta">{meta}</div>
            </div>
          </div>
          <div className="launch-controls">{children}</div>
        </div>
      </ActiveLandscape>
      {footer && <div className="launch-details">{footer}</div>}
    </section>
  );
}

export function InstanceChoice({
  name,
  subtitle,
  artwork,
  selected,
  onSelect,
  onManage,
}: {
  name: string;
  subtitle: string;
  artwork: ReactNode;
  selected: boolean;
  onSelect: () => void;
  onManage: () => void;
}) {
  return (
    <div className="home-instance-row" data-selected={selected}>
      <button
        className="home-instance-select"
        aria-pressed={selected}
        onClick={onSelect}
      >
        <span className="home-instance-art" aria-hidden="true">
          {artwork}
        </span>
        <span className="home-instance-name">
          <strong title={name}>{name}</strong>
          <small title={subtitle}>{subtitle}</small>
        </span>
        {selected && (
          <span className="home-selected">
            <Check size={14} /> 当前
          </span>
        )}
      </button>
      <button
        className="icon-button"
        title={`管理 ${name}`}
        aria-label={`管理 ${name}`}
        onClick={onManage}
      >
        <Settings2 size={16} />
      </button>
    </div>
  );
}

export function ResourceLinks({ instance = "" }: { instance?: string }) {
  return (
    <section
      className="home-resources"
      aria-labelledby="home-resources-heading"
    >
      <header className="home-section-title">
        <h2 id="home-resources-heading">探索资源</h2>
      </header>
      <div className="home-resource-list">
        {(
          [
            ["modpack", "整合包", "从一套完整配置开始"],
            ["mod", "模组", "扩展玩法与游戏机制"],
            ["resourcepack", "材质包", "改变方块与物品的外观"],
          ] as const
        ).map(([category, name, detail]) => (
          <a
            key={category}
            href={
              "#" +
              downloadHash(category, category === "modpack" ? "" : instance)
            }
          >
            <ResourceItem category={category} size={32} />
            <span>
              <strong>{name}</strong>
              <small>{detail}</small>
            </span>
            <ChevronRight size={15} />
          </a>
        ))}
      </div>
    </section>
  );
}
