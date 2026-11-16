import { ChevronRight, Shirt } from "lucide-react";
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
  reduceMotion,
}: {
  onAccounts: () => void;
  onPlayer: (target: AppearanceTarget) => void;
  reduceMotion: boolean;
}) {
  const { selectedAccountId } = useNativeAccounts();
  const { selectedInstanceId } = useNativeInstances();
  const target = appearanceTarget(selectedAccountId, selectedInstanceId);
  const { account, loading, error } = useNativeAppearance(target);
  return (
    <div className="native-player-area">
      {account && !loading && !error && (
        <PlayerModel
          account={account}
          onClick={() => onPlayer(target)}
          reduceMotion={reduceMotion}
        />
      )}
      {error && (
        <p className="native-player-error" role="alert">
          {error}
        </p>
      )}
      <button
        className="native-player-identity"
        onClick={() => onPlayer(target)}
      >
        {account ? (
          <SkinAvatar account={account} />
        ) : (
          <span className="skin-avatar" />
        )}
        <span>
          <strong>
            {account?.name ?? (loading ? "正在读取玩家" : "玩家外观")}
          </strong>
          <small>
            {target.kind === "account"
              ? target.id.startsWith("littleskin-")
                ? "LittleSkin"
                : "微软正版"
              : "实例离线身份"}{" "}
            · 更换皮肤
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
