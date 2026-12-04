import { actionHint } from "../lib/actionHints";
import { ChevronRight, Shirt } from "lucide-react";
import {accountKindLabel} from "../lib/nativeAccountsGateway";
import AccountFace from "./AccountFace";
import { usesPreview } from "../lib/nativeAppearanceGateway";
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
  const picture = account;
  const pendingName = selectedAccountId
    ? selectedAccount?.player_name
    : selectedInstance?.identity.name;
  return (
    <div className="native-player-area">
      {picture ? (
        <PlayerModel
          account={picture}
          decorative={!account}
          onClick={account ? () => onPlayer(target) : undefined}
          trackingPaused={trackingPaused}
        />
      ) : (
        <div className="player-model" aria-hidden="true" />
      )}
      {error && (
        <p className="native-player-error" role="alert">
          {error}
        </p>
      )}
      <button
        className="native-player-identity"
        {...actionHint(
          "打开衣柜，预览或更换这个玩家的皮肤。登录账号在下方单独管理。",
        )}
        onClick={() => onPlayer(target)}
      >
        {usesPreview(target) ? (
          <AccountFace
            name={pendingName || "Player"}
            accountId={selectedAccountId || undefined}
            instanceId={selectedInstanceId || undefined}
          />
        ) : picture ? (
          <span aria-hidden="true">
            <SkinAvatar account={picture} />
          </span>
        ) : (
          <span className="skin-avatar" />
        )}
        <span>
          <strong>
            {account?.name ??
              pendingName ??
              (loading ? "正在读取玩家" : "玩家外观")}
          </strong>
          <small>
            {accountKindLabel(selectedAccountId)}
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
