import { memo, useEffect, useRef, useState } from "react";
import type { Account } from "../lib/types";
import { resolveSkin } from "../lib/skins";
import { VanillaScene, type View } from "../lib/vanilla26/scene";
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
  });
  useEffect(() => {
    let scene: VanillaScene;
    try {
      scene = new VanillaScene(ref.current!, current.current, setError);
      renderer.current = scene;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "原版预览未能创建。");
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
    let frame = 0,
      x = 0,
      y = 0,
      remove = () => {};
    const reset = () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      current.current = {
        ...current.current,
        bodyYaw: 0,
        headYaw: 0,
        headPitch: 0,
      };
      renderer.current?.update(current.current);
    };
    const apply = () => {
      frame = 0;
      const rect = element.getBoundingClientRect(),
        dx = Math.max(
          -1,
          Math.min(
            1,
            (x - rect.left - rect.width / 2) / Math.max(180, innerWidth * 0.42),
          ),
        ),
        dy = Math.max(
          -1,
          Math.min(
            1,
            (y - rect.top - rect.height * 0.4) /
              Math.max(150, innerHeight * 0.42),
          ),
        );
      current.current = {
        ...current.current,
        bodyYaw: dx * 16,
        headYaw: dx * 18,
        headPitch: dy * 15,
      };
      renderer.current?.update(current.current);
    };
    const track = (event: PointerEvent) => {
      if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
      x = event.clientX;
      y = event.clientY;
      if (!frame) frame = requestAnimationFrame(apply);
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
      if (frame) cancelAnimationFrame(frame);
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
        aria-label={account.name + " 的 Java 26.2 原版规则人物与铭牌"}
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
