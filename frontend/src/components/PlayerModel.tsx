import { memo, useEffect, useRef, useState } from "react";
import { getErrorMessage } from "../lib/gateway";
import type { Account } from "../lib/types";
import { resolveSkin } from "../lib/skins";
import { VanillaScene, type View } from "../lib/vanilla26/scene";
import { followInventoryPointer } from "../lib/vanilla26/followPointer";
import "./player-model.css";

type Props = {
  account: Account;
  onClick?: () => void;
  trackingPaused?: boolean;
  interactive?: boolean;
  yaw?: number;
  pitch?: number;
  showLayers?: boolean;
  decorative?: boolean;
};
function PlayerModel({
  account,
  onClick,
  trackingPaused = false,
  interactive = false,
  yaw = 0,
  pitch = -8,
  showLayers = true,
  decorative = false,
}: Props) {
  const ref = useRef<HTMLCanvasElement>(null),
    renderer = useRef<VanillaScene | null>(null);
  const [error, setError] = useState("");
  const skin = resolveSkin(account);
  // Preview controls turn the model in screen space. Orbit the camera the
  // other way so the visible face moves toward the drag or arrow direction.
  const cameraYaw = interactive ? -yaw : 0;
  const distance = interactive ? 2.4 : 2.35;
  const current = useRef<View>({
    name: account.name,
    source: skin.source,
    slim: skin.model === "slim",
    layers: showLayers,
    yaw: cameraYaw,
    pitch: interactive ? -pitch : 0,
    bodyYaw: 0,
    headYaw: 0,
    headPitch: 0,
    distance,
    inventory: !interactive,
  });
  useEffect(() => {
    const canvas = ref.current!;
    let startupFrame = 0;
    const dispose = () => {
      renderer.current?.dispose();
      renderer.current = null;
    };
    const initialize = () => {
      try {
        renderer.current = new VanillaScene(
          canvas,
          current.current,
          (message) => {
            setError(message ? getErrorMessage(message) : "");
          },
        );
      } catch {
        setError("人物预览未能打开。请刷新预览，或检查设备是否支持图形加速。");
      }
    };
    const lost = (event: Event) => {
      event.preventDefault();
      cancelAnimationFrame(startupFrame);
      dispose();
    };
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", initialize);
    if (interactive) {
      // A cold WebGL context can block the UI thread. Give the actual dialog
      // a frame to paint before starting its renderer, even with motion off.
      startupFrame = requestAnimationFrame(() => {
        startupFrame = requestAnimationFrame(initialize);
      });
    } else {
      initialize();
    }
    return () => {
      cancelAnimationFrame(startupFrame);
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", initialize);
      dispose();
    };
  }, [interactive]);
  useEffect(() => {
    current.current = {
      ...current.current,
      name: account.name,
      source: skin.source,
      slim: skin.model === "slim",
      layers: showLayers,
      yaw: cameraYaw,
      pitch: interactive ? -pitch : 0,
      bodyYaw: 0,
      headYaw: 0,
      headPitch: 0,
      distance,
      inventory: !interactive,
    };
    renderer.current?.update(current.current);
  }, [
    account.name,
    skin.source,
    skin.model,
    interactive,
    cameraYaw,
    distance,
    pitch,
    showLayers,
  ]);
  useEffect(() => {
    if (!interactive && !trackingPaused)
      return followInventoryPointer(point => renderer.current?.inventoryPointer(point));
  }, [interactive, trackingPaused]);
  return (
    <div
      className={"player-model" + (interactive ? " player-model--large" : "")}
      aria-hidden={decorative || undefined}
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
