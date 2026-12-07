import { useEffect, useState, type ReactNode } from "react";
import { useAssetUrl } from "../lib/mediaLibrary";
import { BLUE_CAMP, useWorkspace, type Workspace } from "../lib/personalWorkspace";
import { Play } from "lucide-react";
import type { InstanceSummary } from "../lib/nativeInstancesGateway";
import camp from "../assets/blue-camp.svg";
import valley from "../assets/taiga-valley.webp";

export function HomeLandscape({
  scene,
  override,
  children,
  preview = false,
  onPosition,
}: {
  scene: Workspace;
  override?: string;
  children: ReactNode;
  preview?: boolean;
  onPosition?: (x: number, y: number) => void;
}) {
  const asset = useAssetUrl(
    override || scene.picture === BLUE_CAMP ? "" : scene.picture,
  );
  const [broken, setBroken] = useState("");
  const image = override || (scene.picture === BLUE_CAMP ? camp : asset.url);
  const missing = asset.error || (image && image === broken);
  return (
    <div
      className={
        "launch-landscape personal-landscape" +
        (preview ? " scene-preview" : "")
      }
      onPointerDown={
        onPosition
          ? (e) => {
              const picture = e.currentTarget.querySelector(".scene-picture")?.getBoundingClientRect();
              if (e.button === 0 && picture && e.clientY <= picture.bottom) {
                e.currentTarget.setPointerCapture(e.pointerId);
              }
            }
          : undefined
      }
      onPointerMove={
        onPosition
          ? (e) => {
              if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
              const r = e.currentTarget.querySelector(".scene-picture")?.getBoundingClientRect();
              if (!r?.width || !r.height) return;
              onPosition(
                Math.max(
                  0,
                  Math.min(
                    100,
                    Math.round(((e.clientX - r.left) * 100) / r.width),
                  ),
                ),
                Math.max(
                  0,
                  Math.min(
                    100,
                    Math.round(((e.clientY - r.top) * 100) / r.height),
                  ),
                ),
              );
            }
          : undefined
      }
    >
      <img
        className="scene-picture"
        alt=""
        src={image && !missing ? image : valley}
        onError={() => {
          if (image) setBroken(image);
        }}
        style={{
          objectFit: scene.fit,
          objectPosition: scene.x + "% " + scene.y + "%",
          filter: "blur(" + scene.blur + "px)",
        }}
      />
      <div
        className="scene-shade"
        style={{ backgroundColor: "rgb(0 0 0 / " + scene.dim + "%)" }}
      />
      {children}
      {missing && (
        <small className="scene-missing">
          素材不可用，已显示山谷。
          <a href="#settings?section=appearance">重新选择</a>
        </small>
      )}
    </div>
  );
}
let lastHomePicture = "";
export function InstanceRibbon() {
  const scene = useWorkspace();
  const id =
    scene.rotate && scene.pictures.some((a) => a.id === lastHomePicture)
      ? lastHomePicture
      : scene.picture;
  const asset = useAssetUrl(id === BLUE_CAMP ? "" : id);
  return (
    <img
      className="instance-scene-ribbon"
      alt=""
      src={id === BLUE_CAMP ? camp : asset.url || valley}
      style={{
        objectPosition: scene.x + "% " + scene.y + "%",
        filter: "blur(" + scene.blur + "px)",
        opacity: 1 - scene.dim / 120,
      }}
    />
  );
}
export function ActiveLandscape({ children }: { children: ReactNode }) {
  const scene = useWorkspace();
  const [seed] = useState(Math.random);
  const picture =
    scene.rotate && scene.pictures.length
      ? scene.pictures[Math.floor(seed * scene.pictures.length)].id
      : scene.picture;
  useEffect(() => {
    lastHomePicture = picture;
  }, [picture]);
  return (
    <HomeLandscape scene={{ ...scene, picture }}>{children}</HomeLandscape>
  );
}

export function SceneSample({ game }: { game?: InstanceSummary | null }) {
  const parts = game?.components ?? [];
  const mc = parts.find((c) => c.id === "game" || c.id === "minecraft");
  const loader = parts.find((c) => c !== mc);
  return (
    <div className="launch-copy">
      <small>{game ? "当前实例" : "首页预览"}</small>
      <h2>{game?.name ?? "从第一个世界开始"}</h2>
      <p className="launch-meta">
        {mc
          ? "Minecraft " +
            mc.version +
            (loader ? " · " + loader.id + " " + loader.version : "")
          : "选择 Minecraft 版本，或导入已有整合包。"}
      </p>
      <span className="scene-play">
        <Play size={15} />
        {game?.installed ? "启动游戏" : game ? "安装 / 校验实例" : "下载游戏"}
      </span>
    </div>
  );
}
