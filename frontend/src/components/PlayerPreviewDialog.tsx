import Reveal from "./Reveal";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  ChevronLeft,
  ChevronRight,
  RotateCcw,
  Shirt,
  Users,
} from "lucide-react";
import Dialog from "./Dialog";
import PlayerModel from "./PlayerModel";
import SkinChangePanel from "./SkinChangePanel";
import { useLauncher } from "../lib/store";
import { resolveSkin, accountIdentity } from "../lib/skins";
import type { Account } from "../lib/types";
import "./skin-preview.css";

export default function PlayerPreviewDialog({
  profile,
  profiles,
  skinPanel,
  unavailable,
  onClose,
  onAccounts,
}: {
  profile: Account;
  profiles?: Account[];
  skinPanel?: ReactNode;
  unavailable?: string;
  onClose: () => void;
  onAccounts: () => void;
}) {
  const { accounts: previewAccounts } = useLauncher("accounts");
  const accounts = profiles ?? previewAccounts;
  const account =
    accounts.find(
      (item) => accountIdentity(item) === accountIdentity(profile),
    ) ?? profile;
  const [yaw, setYaw] = useState(0),
    [pitch, setPitch] = useState(-8),
    [layers, setLayers] = useState(true),
    [change, setChange] = useState(false);
  const drag = useRef<{
    id: number;
    x: number;
    y: number;
    yaw: number;
    pitch: number;
  } | null>(null);
  const frame = useRef(0);
  const queued = useRef({ yaw: 0, pitch: -8 });
  useEffect(
    () => () => {
      if (frame.current) cancelAnimationFrame(frame.current);
    },
    [],
  );
  const end = () => {
    drag.current = null;
    if (frame.current) {
      cancelAnimationFrame(frame.current);
      frame.current = 0;
      setYaw(queued.current.yaw);
      setPitch(queued.current.pitch);
    }
  };
  const skin = resolveSkin(account);
  return (
    <Dialog
      title="玩家外观"
      onClose={() => {
        end();
        onClose();
      }}
      wide
    >
      <div className="skin-preview-layout">
        <div className="skin-preview-main">
          <div className="skin-preview-heading">
            <div>
              <h3>{account.name}</h3>
              <p>
                {account.type === "offline"
                  ? "离线玩家"
                  : account.type === "microsoft"
                    ? "微软正版"
                    : "LittleSkin"}{" "}
                {!unavailable && (
                  <>· {skin.model === "slim" ? "纤细模型" : "经典模型"}</>
                )}
              </p>
            </div>
          </div>
          <div
            className="skin-orbit"
            role="group"
            tabIndex={0}
            aria-label="人物三维预览，拖拽或使用方向键旋转"
            onKeyDown={(event) => {
              if (
                ![
                  "ArrowLeft",
                  "ArrowRight",
                  "ArrowUp",
                  "ArrowDown",
                  "Home",
                ].includes(event.key)
              )
                return;
              event.preventDefault();
              if (event.key === "Home") {
                setYaw(0);
                setPitch(-8);
              } else if (event.key === "ArrowLeft") setYaw((v) => v - 15);
              else if (event.key === "ArrowRight") setYaw((v) => v + 15);
              else
                setPitch((v) =>
                  Math.max(
                    -65,
                    Math.min(65, v + (event.key === "ArrowUp" ? -10 : 10)),
                  ),
                );
            }}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              drag.current = {
                id: event.pointerId,
                x: event.clientX,
                y: event.clientY,
                yaw,
                pitch,
              };
              queued.current = { yaw, pitch };
              event.currentTarget.setPointerCapture(event.pointerId);
            }}
            onPointerMove={(event) => {
              const start = drag.current;
              if (!start || start.id !== event.pointerId) return;
              queued.current = {
                yaw: start.yaw + (event.clientX - start.x) * 0.7,
                pitch: Math.max(
                  -65,
                  Math.min(65, start.pitch - (event.clientY - start.y) * 0.4),
                ),
              };
              if (!frame.current)
                frame.current = requestAnimationFrame(() => {
                  frame.current = 0;
                  setYaw(queued.current.yaw);
                  setPitch(queued.current.pitch);
                });
            }}
            onPointerUp={end}
            onPointerCancel={end}
            onLostPointerCapture={() => {
              drag.current = null;
            }}
          >
            {unavailable ? (
              <p role="status">{unavailable}</p>
            ) : (
              <PlayerModel
                account={account}
                interactive
                yaw={yaw}
                pitch={pitch}
                showLayers={layers}
              />
            )}
          </div>
          <div className="skin-orbit-controls">
            <button
              className="icon-button"
              aria-label="向左旋转人物"
              onClick={() => setYaw((v) => v - 45)}
            >
              <ChevronLeft size={17} />
            </button>
            <span>{Math.round(((yaw % 360) + 360) % 360)}°</span>
            <button
              className="icon-button"
              aria-label="向右旋转人物"
              onClick={() => setYaw((v) => v + 45)}
            >
              <ChevronRight size={17} />
            </button>
            <button
              className="text-button"
              onClick={() => {
                setYaw(0);
                setPitch(-8);
              }}
            >
              <RotateCcw size={13} />
              复位
            </button>
          </div>
          <p className="skin-orbit-help">
            拖拽查看 360° · 方向键旋转 · Home 复位
          </p>
          <label className="skin-layer-toggle">
            <input
              type="checkbox"
              checked={layers}
              onChange={(event) => setLayers(event.target.checked)}
            />
            显示帽子与服装外层
          </label>
        </div>
        <aside className="skin-preview-info">
          <h3>{skinPanel ? "我的衣柜" : "当前皮肤"}</h3>
          <p className="skin-label">
            {unavailable ? "尚未取得皮肤" : skin.label}
          </p>
          {!skinPanel && (
            <p>
              {account.skin
                ? skin.origin === "account"
                  ? "账号缓存皮肤"
                  : "此身份的本地外观"
                : account.type === "offline"
                  ? "尚未设置本地皮肤，使用默认 Steve。"
                  : "在线皮肤尚未同步，目前显示默认 Steve。"}
            </p>
          )}
          {!skinPanel && (
            <button
              className="button button-primary"
              onClick={() => setChange((v) => !v)}
              aria-expanded={change}
            >
              <Shirt size={16} />
              更换皮肤
            </button>
          )}
          {skinPanel}
          <button
            className="button"
            onClick={() => {
              end();
              onAccounts();
            }}
          >
            <Users size={16} />
            账号管理
          </button>
          {!skinPanel && (
            <Reveal open={change}>
              <SkinChangePanel
                key={accountIdentity(account)}
                account={account}
              />
            </Reveal>
          )}
        </aside>
      </div>
    </Dialog>
  );
}
