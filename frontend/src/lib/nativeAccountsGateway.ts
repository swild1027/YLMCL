// ARCH-BOUNDARY(account wire): Rust serde in ylmcl-contract is authoritative.
// Safe summaries and short-lived device display data only; secrets stay in AppService.
import type { CommandError } from "./tauriGateway";

export type AuthState =
  | "waiting_for_user"
  | "verifying"
  | "succeeded"
  | "rejected"
  | "failed"
  | "expired"
  | "cancelled";

export const nativeAccountKind = (id?: string) =>
  !id || id.startsWith("offline-")
    ? "offline"
    : id.startsWith("littleskin-")
      ? "littleskin"
      : "microsoft";
export const accountKindLabel = (id?: string) =>
  ({ offline: "离线身份", littleskin: "LittleSkin", microsoft: "微软正版" })[
    nativeAccountKind(id)
  ];

export interface AccountSummary {
  account_id: string;
  player_name: string;
  player_uuid: string;
  needs_reauth: boolean;
}

export interface AccountsResponse {
  accounts: AccountSummary[];
  selected_account_id?: string;
}

export interface AuthAttemptSnapshot {
  attempt_id: string;
  state: AuthState;
  user_code: string;
  verification_uri: string;
  expires_in_seconds: number;
  interval_seconds: number;
  account?: AccountSummary;
  error?: CommandError;
}

export interface StartAuthRequest {
  client_id?: string;
}

export interface NativeAccountsGateway {
  list(): Promise<AccountsResponse>;
  createOffline(name: string): Promise<AccountsResponse>;
  start(request?: StartAuthRequest): Promise<AuthAttemptSnapshot>;
  status(attemptId: string): Promise<AuthAttemptSnapshot>;
  cancel(attemptId: string): Promise<AuthAttemptSnapshot>;
  select(accountId: string): Promise<AccountsResponse>;
  clearSelection(): Promise<AccountsResponse>;
  remove(accountId: string): Promise<AccountsResponse>;
  copyVerificationCode(attemptId: string): Promise<void>;
  openVerification(attemptId: string): Promise<void>;
  startLittleSkin(request: {
    username: string;
    password: string;
  }): Promise<LittleSkinLogin>;
  selectLittleSkinProfile(request: {
    attempt_id: string;
    profile_id: string;
  }): Promise<LittleSkinLogin>;
}

export type LittleSkinLogin =
  | { state: "ready"; accounts: AccountsResponse }
  | {
      state: "choose_profile";
      attempt_id: string;
      profiles: { id: string; name: string }[];
    };

export const nativeAccounts: NativeAccountsGateway = {
  async list() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("list_accounts");
  },
  async start(request = {}) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("start_auth", { request });
  },
  async status(attemptId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("auth_status", { request: { attempt_id: attemptId } });
  },
  async cancel(attemptId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("cancel_auth", { request: { attempt_id: attemptId } });
  },
  async createOffline(name) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("create_offline_account", { name });
  },
  async select(accountId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("select_account", { request: { account_id: accountId } });
  },
  async clearSelection() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("clear_account_selection");
  },
  async remove(accountId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("remove_account", { request: { account_id: accountId } });
  },
  async copyVerificationCode(attemptId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("copy_auth_code", { attemptId });
  },
  async openVerification(attemptId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("open_auth_verification", { attemptId });
  },
  async startLittleSkin(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("start_littleskin", { request });
  },
  async selectLittleSkinProfile(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("select_littleskin_profile", { request });
  },
};
