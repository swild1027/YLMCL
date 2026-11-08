import { ChevronRight, ShieldCheck, UserRound } from "lucide-react";
import { useNativeAccounts } from "../lib/nativeAccountStore";

export default function NativeAccountControls({
  onAccounts,
}: {
  onAccounts: () => void;
}) {
  const { selectedAccount, loading, refreshing, error } = useNativeAccounts();
  const checking = loading || refreshing;
  const unknown = checking || Boolean(error);
  const needsReauth = !unknown && (selectedAccount?.needs_reauth ?? false);
  const littleSkin =
    selectedAccount?.account_id.startsWith("littleskin-") ?? false;
  return (
    <button
      className={`native-account-control ${selectedAccount ? (littleSkin ? "provider-littleskin" : "provider-microsoft") : "provider-offline"} ${needsReauth || error ? "needs-reauth" : ""}`}
      onClick={onAccounts}
      aria-label="管理账号与启动身份"
    >
      <span className="account-provider-icon" aria-hidden="true">
        {selectedAccount && !littleSkin ? (
          <ShieldCheck size={19} />
        ) : (
          <UserRound size={19} />
        )}
      </span>
      <span className="native-account-copy">
        <strong>
          {checking
            ? "正在确认账号"
            : error
              ? "账号状态不可用"
              : (selectedAccount?.player_name ?? "实例离线身份")}
        </strong>
        <small>
          {needsReauth
            ? "需要重新授权"
            : unknown
              ? "不会假定离线身份"
              : selectedAccount
                ? `${littleSkin ? "LittleSkin" : "微软正版"} · 当前启动身份`
                : "未选择账号"}
        </small>
      </span>
      <ChevronRight size={15} aria-hidden="true" />
    </button>
  );
}
