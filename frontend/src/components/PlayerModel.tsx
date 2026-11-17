import { memo, useEffect, useRef, useState } from "react";
import { getErrorMessage } from "../lib/gateway";
import type { Account } from "../lib/types";
import { resolveSkin } from "../lib/skins";
import { VanillaScene, type View } from "../lib/vanilla26/scene";
import { inventoryPose } from "../lib/vanilla26/inventory";
import "./player-model.css";

type Props = {
  account: Account;
  onClick?: () => void;
  reduceMotion?: boolean;
  interactive?: boolean;
  yaw?: number;
  pitch?: number;
  showLayers?: boolean;
};
function PlayerModel({
  account,
  onClick,
  reduceMotion = false,
  interactive = false,
  yaw = 0,
  pitch = -8,
  showLayers = true,
}: Props) {
  const ref = useRef<HTMLCanvasElement>(null),
    renderer = useRef<VanillaScene | null>(null);
  const [error, setError] = useState("");
  const skin = resolveSkin(account);
  const current = useRef<View>({
    name: account.name,
    source: skin.source,
    slim: skin.model === "slim",
    layers: showLayers,
    yaw: 0,
    pitch: 8,
    bodyYaw: 0,
    headYaw: 0,
    headPitch: 0,
    distance: 2.65,
    inventory: !interactive,
  });
  useEffect(() => {
    let scene: VanillaScene;
    try {
      scene = new VanillaScene(ref.current!, current.current, (message) => {
        setError(message ? getErrorMessage(message) : "");
      });
      renderer.current = scene;
    } catch {
      setError("人物预览未能打开。请刷新预览，或检查设备是否支持图形加速。");
      return;
    }
    return () => {
      renderer.current = null;
      scene.dispose();
    };
  }, []);
  useEffect(() => {
    current.current = {
      ...current.current,
      name: account.name,
      source: skin.source,
      slim: skin.model === "slim",
      layers: showLayers,
      yaw: interactive ? yaw : 0,
      pitch: interactive ? -pitch : 8,
      bodyYaw: 0,
      headYaw: 0,
      headPitch: 0,
      distance: interactive ? 2.65 : 2.35,
      inventory: !interactive,
    };
    renderer.current?.update(current.current);
  }, [
    account.name,
    skin.source,
    skin.model,
    interactive,
    yaw,
    pitch,
    showLayers,
  ]);
  useEffect(() => {
    if (interactive) return;
    const element = ref.current!,
      media = matchMedia("(prefers-reduced-motion: reduce)"),
      mobile = matchMedia("(max-width:540px)");
    let remove = () => {};
    let pendingFrame: number | null = null;
    let pointerX = 0;
    let pointerY = 0;
    const cancelPose = () => {
      if (pendingFrame !== null) cancelAnimationFrame(pendingFrame);
      pendingFrame = null;
    };
    const reset = () => {
      cancelPose();
      current.current = {
        ...current.current,
        bodyYaw: 0,
        headYaw: 0,
        headPitch: 0,
        pitch: 0,
      };
      renderer.current?.update(current.current);
    };
    const updatePose = () => {
      pendingFrame = null;
      const rect = element.getBoundingClientRect();
      current.current = {
        ...current.current,
        ...inventoryPose(
          rect.width,
          rect.height,
          pointerX - rect.left,
          pointerY - rect.top,
        ),
      };
      renderer.current?.update(current.current);
    };
    const track = (event: PointerEvent) => {
      if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
      pointerX = event.clientX;
      pointerY = event.clientY;
      pendingFrame ??= requestAnimationFrame(updatePose);
    };
    const leave = (event: PointerEvent) => {
      if (!event.relatedTarget) reset();
    };
    const visibility = () => {
      if (document.hidden) reset();
    };
    const configure = () => {
      remove();
      reset();
      if (reduceMotion || media.matches || mobile.matches) return;
      window.addEventListener("pointermove", track, { passive: true });
      window.addEventListener("pointerout", leave, { passive: true });
      window.addEventListener("blur", reset);
      document.addEventListener("visibilitychange", visibility);
      remove = () => {
        cancelPose();
        window.removeEventListener("pointermove", track);
        window.removeEventListener("pointerout", leave);
        window.removeEventListener("blur", reset);
        document.removeEventListener("visibilitychange", visibility);
      };
    };
    configure();
    media.addEventListener("change", configure);
    mobile.addEventListener("change", configure);
    return () => {
      remove();
      media.removeEventListener("change", configure);
      mobile.removeEventListener("change", configure);
    };
  }, [interactive, reduceMotion]);
  return (
    <div
      className={"player-model" + (interactive ? " player-model--large" : "")}
    >
      <canvas
        ref={ref}
        className="vanilla-player-canvas"
        role="img"
        aria-label={
          account.name +
          (interactive ? " 的人物与铭牌" : " 的 Minecraft 物品栏人物")
        }
      />
      {error && (
        <span className="player-model-error" role="alert">
          {error}
        </span>
      )}
      {onClick && (
        <button
          className="player-model__open"
          onClick={onClick}
          aria-label={"预览玩家 " + account.name + " 的皮肤"}
          title="查看人物与更换皮肤"
        />
      )}
    </div>
  );
}
export default memo(PlayerModel);
