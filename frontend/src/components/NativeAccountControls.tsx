import { ChevronRight, ShieldCheck, UserRound } from "lucide-react";
import {accountKindLabel,nativeAccountKind} from "../lib/nativeAccountsGateway";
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
  const kind=nativeAccountKind(selectedAccount?.account_id);
  return (
    <button
      className={`native-account-control ${"provider-"+kind} ${needsReauth || error ? "needs-reauth" : ""}`}
      onClick={onAccounts}
      aria-label="管理账号与启动身份"
    >
      <span className="account-provider-icon" aria-hidden="true">
        {kind==="microsoft" ? (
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
                ? `${accountKindLabel(selectedAccount?.account_id)} · 当前启动身份`
                : "未选择账号"}
        </small>
      </span>
      <ChevronRight size={15} aria-hidden="true" />
    </button>
  );
}
