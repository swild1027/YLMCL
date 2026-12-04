import { actionHint } from "../lib/actionHints";
import { ChevronRight, Shirt, Users } from "lucide-react";
import {
  accountKindLabel,
  nativeAccountKind,
} from "../lib/nativeAccountsGateway";
import AccountFace from "./AccountFace";
import { usesPreview } from "../lib/nativeAppearanceGateway";
import PlayerModel from "./PlayerModel";
import SkinAvatar from "./SkinAvatar";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import { useNativeAppearance } from "../lib/nativeAppearanceStore";
import type { AppearanceTarget } from "../lib/nativeAppearanceGateway";
import { defaultIdentitySkin } from "../lib/skins";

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
  const accounts = useNativeAccounts();
  const { selectedAccountId, selectedAccount } = accounts;
  const {
    selectedInstanceId,
    selectedInstance,
    loading: loadingInstances,
  } = useNativeInstances();
  const target = appearanceTarget(selectedAccountId, selectedInstanceId);
  const known =
    !accounts.loading &&
    (!accounts.error || !!selectedAccount) &&
    (!!selectedAccount || !loadingInstances);
  const { account, loading, error } = useNativeAppearance(target, known);
  const type = nativeAccountKind(selectedAccountId);
  const online = known && !!selectedAccount && type !== "offline";
  const preview = usesPreview(target);
  const pendingName = selectedAccountId
    ? selectedAccount?.player_name
    : selectedInstance?.identity.name;
  const uuid = (selectedAccountId ? selectedAccount?.player_uuid : selectedInstance?.identity.uuid) ?? "";
  // Keep the same canvas while resolving the new profile. Use only the new
  // identity's default, never the previous user's custom appearance.
  const picture = account ?? (known && pendingName && (loading || online && !preview)
    ? {name: pendingName, type, skin: /^[0-9a-f]{32}$/i.test(uuid.replaceAll("-", "")) ? defaultIdentitySkin(uuid) : undefined}
    : null);
  const provider = accountKindLabel(selectedAccountId);
  const label = !known
    ? accounts.error
      ? "账号状态不可用"
      : "正在确认身份"
    : online && !preview && (loading || error)
      ? error
        ? account
          ? "显示上次皮肤"
          : "暂用默认造型"
        : "同步皮肤中"
      : !account && picture && loading ? "正在读取造型" : provider;
  return (
    <div className="native-player-area">
      {picture ? (
        <PlayerModel
          account={picture}
          onClick={account || online ? () => onPlayer(target) : undefined}
          trackingPaused={trackingPaused}
        />
      ) : (
        <div className="player-model" aria-hidden="true" />
      )}
      {error && !online && (
        <p className="native-player-error" role="alert">
          {error}
        </p>
      )}
      <button
        className="native-player-identity"
        disabled={!known}
        {...actionHint(
          "打开衣柜，预览或更换这个玩家的皮肤。登录账号在下方单独管理。",
        )}
        onClick={() => onPlayer(target)}
      >
        {known && preview ? (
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
              (known ? pendingName : undefined) ??
              (loading ? "正在读取玩家" : "玩家外观")}
          </strong>
          <small
            title={
              error ||
              (online && label !== provider ? provider + " · " + label : label)
            }
          >
            {label}
          </small>
        </span>
        <Shirt size={17} />
      </button>
      <button className="native-account-link" onClick={onAccounts} aria-label="账号与启动身份" {...actionHint("管理账号与默认启动身份")}>
        <Users className="rail-accounts-icon" size={18} aria-hidden="true" /><span>账号与启动身份</span><ChevronRight size={14} />
      </button>
    </div>
  );
}
