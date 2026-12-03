import { actionHint } from "../lib/actionHints";
import { ChevronRight, Shirt } from "lucide-react";
import { useState } from "react";
import PlayerModel from "./PlayerModel";
import SkinAvatar from "./SkinAvatar";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { useNativeAppearance } from "../lib/nativeAppearanceStore";
import type { AppearanceTarget } from "../lib/nativeAppearanceGateway";

export function appearanceTarget(
  accountId: string,
  instanceId: string,
): AppearanceTarget {
  if (accountId) return { kind: "account", id: accountId };
  if (instanceId) return { kind: "instance", id: instanceId };
  return { kind: "offline" };
}

export default function NativePlayer({
  onAccounts,
  onPlayer,
  trackingPaused,
}: {
  onAccounts: () => void;
  onPlayer: (target: AppearanceTarget) => void;
  trackingPaused: boolean;
}) {
  const { selectedAccountId, selectedAccount } = useNativeAccounts();
  const { selectedInstanceId, selectedInstance } = useNativeInstances();
  const target = appearanceTarget(selectedAccountId, selectedInstanceId);
  const { account, loading, error } = useNativeAppearance(target);
  // Hold only the illustration while the next identity is being read. Commands
  // still use the new target; do not present the old identity as editable.
  const [portrait, setPortrait] = useState(account);
  if ((account || !loading) && account !== portrait) setPortrait(account);
  const picture = account ?? (loading ? portrait : null);
  const pendingName = selectedAccountId ? selectedAccount?.player_name : selectedInstance?.identity.name;
  return (
    <div className="native-player-area">
      {picture ? (
        <PlayerModel
          account={picture}
          decorative={!account}
          onClick={account ? () => onPlayer(target) : undefined}
          trackingPaused={trackingPaused}
        />
      ) : <div className="player-model" aria-hidden="true" />}
      {error && (
        <p className="native-player-error" role="alert">
          {error}
        </p>
      )}
      <button
        className="native-player-identity"
        {...actionHint("打开衣柜，预览或更换这个玩家的皮肤。登录账号在下方单独管理。")}
        onClick={() => onPlayer(target)}
      >
        {picture ? (
          <span aria-hidden="true"><SkinAvatar account={picture} /></span>
        ) : (
          <span className="skin-avatar" />
        )}
        <span>
          <strong>
            {account?.name ?? (loading ? pendingName || "正在读取玩家" : "玩家外观")}
          </strong>
          <small>
            {target.kind === "account"
              ? target.id.startsWith("littleskin-")
                ? "LittleSkin"
                : "微软正版"
              : "离线玩家"}
          </small>
        </span>
        <Shirt size={17} />
      </button>
      <button className="native-account-link" onClick={onAccounts}>
        账号与启动身份 <ChevronRight size={14} />
      </button>
    </div>
  );
}
