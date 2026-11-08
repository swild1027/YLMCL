import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  ChevronRight,
  Copy,
  ExternalLink,
  KeyRound,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
  UserRound,
} from "lucide-react";
import Dialog from "./Dialog";
import { nativeAccounts } from "../lib/nativeAccountsGateway";
import type { AuthAttemptSnapshot } from "../lib/nativeAccountsGateway";
import {
  cancelActiveAuthAttempt,
  isTerminalAuthState,
  observeAuthAttempt,
} from "../lib/authAttemptObserver";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { createAuthStartController } from "../lib/authStartController";
import { getErrorMessage } from "../lib/gateway";
import "./account-native.css";

export default function NativeAccountDialog({
  onClose,
  notify,
}: {
  onClose: () => void;
  notify: (message: string) => void;
}) {
  const {
    accounts,
    selectedAccountId,
    loading,
    refreshing,
    error: storeError,
    refresh,
    selectAccount,
    clearSelection,
    removeAccount,
  } = useNativeAccounts();
  const [attempt, setAttempt] = useState<AuthAttemptSnapshot | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [removing, setRemoving] = useState("");
  const [littleSkinOpen, setLittleSkinOpen] = useState(false);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [profileChoice, setProfileChoice] = useState<{
    attempt_id: string;
    profiles: { id: string; name: string }[];
  } | null>(null);
  const startController = useRef<ReturnType<
    typeof createAuthStartController
  > | null>(null);
  const observation = useRef<AbortController | null>(null);
  if (!startController.current)
    startController.current = createAuthStartController(nativeAccounts);
  useEffect(() => () => startController.current?.invalidate(), []);

  useEffect(() => {
    if (!attempt || isTerminalAuthState(attempt.state)) return;
    observation.current?.abort();
    const controller = new AbortController();
    observation.current = controller;
    let latest = attempt;
    void observeAuthAttempt(
      nativeAccounts,
      attempt,
      controller.signal,
      (snapshot) => {
        latest = snapshot;
        setAttempt(snapshot);
      },
    )
      .then(async (snapshot) => {
        if (snapshot.state === "succeeded") await refresh();
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setError(getErrorMessage(cause));
      });
    return () => {
      if (observation.current === controller) observation.current = null;
      controller.abort();
      void cancelActiveAuthAttempt(nativeAccounts, latest).catch((cause) => {
        console.error("Microsoft authorization cancellation failed", cause);
      });
    };
  }, [attempt?.attempt_id, refresh]);

  async function startAuthorization() {
    setBusy("start");
    setError("");
    setNotice("");
    try {
      const snapshot = await startController.current!.start();
      if (snapshot) setAttempt(snapshot);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy("");
    }
  }

  async function startLittleSkin() {
    setBusy("littleskin");
    setError("");
    const secret = password;
    setPassword("");
    try {
      const result = await nativeAccounts.startLittleSkin({
        username: username.trim(),
        password: secret,
      });
      if (result.state === "choose_profile") setProfileChoice(result);
      else {
        await refresh();
        setLittleSkinOpen(false);
        setUsername("");
        setNotice("LittleSkin 账号已添加。");
      }
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy("");
    }
  }
  async function selectLittleSkinProfile(profileId: string) {
    if (!profileChoice) return;
    setBusy(`profile:${profileId}`);
    setError("");
    try {
      await nativeAccounts.selectLittleSkinProfile({
        attempt_id: profileChoice.attempt_id,
        profile_id: profileId,
      });
      await refresh();
      setProfileChoice(null);
      setLittleSkinOpen(false);
      setUsername("");
      setNotice("LittleSkin 角色已添加。");
    } catch (cause) {
      setProfileChoice(null);
      setError(getErrorMessage(cause));
    } finally {
      setBusy("");
    }
  }

  async function choose(accountId: string, playerName: string) {
    setBusy(`select:${accountId}`);
    setError("");
    try {
      await selectAccount(accountId);
      notify(`已将 ${playerName} 设为启动身份`);
      setAttempt(null);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy("");
    }
  }

  const closeDialog = () => {
    startController.current?.invalidate();
    onClose();
  };
  const returnToAccounts = () => {
    startController.current?.invalidate();
    setAttempt(null);
  };
  const activeAttempt = attempt && !isTerminalAuthState(attempt.state);
  return (
    <Dialog title="账号与启动身份" wide onClose={closeDialog}>
      <div className="native-account-layout">
        <header className="native-account-intro">
          <div>
            <p className="eyebrow">MICROSOFT / LITTLESKIN</p>
            <h3>{attempt ? "完成微软设备授权" : "选择下一次启动的身份"}</h3>
            <p>微软授权与 LittleSkin 登录由本地应用服务完成。</p>
          </div>
          <span className="provider-badge provider-microsoft">
            <ShieldCheck size={15} /> 账号管理
          </span>
        </header>

        {(error || storeError) && (
          <p className="inline-error" role="alert">
            {error || storeError}
          </p>
        )}
        {notice && (
          <p className="inline-success" role="status">
            {notice}
          </p>
        )}

        {attempt ? (
          <section
            className="device-auth-workspace"
            aria-busy={activeAttempt ?? false}
          >
            {attempt.state === "succeeded" && attempt.account ? (
              <div className="auth-result auth-success">
                <ShieldCheck size={28} />
                <div>
                  <h3>授权已完成</h3>
                  <p>
                    {attempt.account.player_name} ·{" "}
                    {attempt.account.player_uuid}
                  </p>
                </div>
                <button
                  className="button button-primary"
                  disabled={busy !== ""}
                  onClick={() =>
                    void choose(
                      attempt.account!.account_id,
                      attempt.account!.player_name,
                    )
                  }
                >
                  <Check size={16} /> 使用此账号
                </button>
              </div>
            ) : ["failed", "rejected", "expired", "cancelled"].includes(
                attempt.state,
              ) ? (
              <div className="auth-result auth-failure">
                <AlertTriangle size={27} />
                <div>
                  <h3>
                    {attempt.state === "rejected"
                      ? "授权被拒绝"
                      : attempt.state === "expired"
                        ? "设备码已过期"
                        : attempt.state === "cancelled"
                          ? "授权已取消"
                          : "授权未完成"}
                  </h3>
                  <p>{attempt.error?.message ?? "可以开始一次新的授权。"}</p>
                </div>
                <button
                  className="button button-primary"
                  disabled={busy !== ""}
                  onClick={() => void startAuthorization()}
                >
                  <RefreshCw size={16} /> 重新授权
                </button>
              </div>
            ) : (
              <>
                <ol className="device-auth-steps">
                  <li className="complete">
                    <span>1</span> 已获取设备码
                  </li>
                  <li className="current">
                    <span>2</span> 在微软页面输入代码
                  </li>
                  <li>
                    <span>3</span> 返回启动器完成确认
                  </li>
                </ol>
                <div className="device-code-panel">
                  <span>本次授权代码</span>
                  <div>
                    <code>{attempt.user_code}</code>
                    <button
                      className="icon-button"
                      aria-label="复制微软授权代码"
                      onClick={async () => {
                        try {
                          await navigator.clipboard.writeText(
                            attempt.user_code,
                          );
                          setNotice("授权代码已复制。");
                          setError("");
                        } catch {
                          setError("无法访问剪贴板，请手动选择并复制代码。");
                        }
                      }}
                    >
                      <Copy size={18} />
                    </button>
                  </div>
                  <small>
                    有效期约 {Math.ceil(attempt.expires_in_seconds / 60)}{" "}
                    分钟，实际状态以应用服务为准。
                  </small>
                </div>
                <div className="device-verification-actions">
                  <button
                    className="button button-primary"
                    disabled={busy !== ""}
                    onClick={async () => {
                      setBusy("open");
                      setError("");
                      try {
                        await nativeAccounts.openVerification(
                          attempt.attempt_id,
                        );
                        setNotice("已在系统浏览器打开微软授权页。");
                      } catch (cause) {
                        setError(getErrorMessage(cause));
                      } finally {
                        setBusy("");
                      }
                    }}
                  >
                    <ExternalLink size={16} /> 打开微软授权页
                  </button>
                  <code>{attempt.verification_uri}</code>
                </div>
                <p className="auth-observation" role="status">
                  {attempt.state === "verifying"
                    ? "微软已响应，正在核对 Xbox 与 Minecraft 资格和 Java 档案…"
                    : "完成网页授权后，这里会自动更新；无需反复点击。"}
                </p>
              </>
            )}
          </section>
        ) : profileChoice ? (
          <section className="native-account-list-section">
            <h3>选择 LittleSkin 角色</h3>
            <p>选择要添加到启动器的游戏角色。</p>
            {profileChoice.profiles.map((profile) => (
              <button
                className="button"
                key={profile.id}
                disabled={busy !== ""}
                onClick={() => void selectLittleSkinProfile(profile.id)}
              >
                {profile.name}
              </button>
            ))}
          </section>
        ) : (
          <section className="native-account-list-section">
            <div className="section-heading">
              <div>
                <h3>
                  已保存的账号{" "}
                  <span className="subtle-count">{accounts.length}</span>
                </h3>
                <p>未选择微软账号时，继续使用每个实例原有的离线身份。</p>
              </div>
              <button
                className="icon-button"
                aria-label="刷新账号列表"
                disabled={refreshing}
                onClick={() =>
                  void refresh().catch((cause) =>
                    setError(getErrorMessage(cause)),
                  )
                }
              >
                <RefreshCw size={17} />
              </button>
            </div>
            {selectedAccountId && (
              <div className="device-verification-actions">
                <button
                  className="button"
                  disabled={busy !== ""}
                  onClick={async () => {
                    setBusy("offline");
                    setError("");
                    try {
                      await clearSelection();
                      notify("已恢复使用各实例原有的离线身份");
                    } catch (cause) {
                      setError(getErrorMessage(cause));
                    } finally {
                      setBusy("");
                    }
                  }}
                >
                  <UserRound size={16} /> 使用实例离线身份
                </button>
              </div>
            )}
            {loading || refreshing ? (
              <p role="status">正在读取本机账号…</p>
            ) : accounts.length === 0 ? (
              <div className="account-empty-state">
                <UserRound size={25} />
                <div>
                  <h3>当前使用实例离线身份</h3>
                  <p>添加微软账号不会改写实例保存的离线玩家名或 UUID。</p>
                </div>
              </div>
            ) : (
              <div className="native-account-list">
                {accounts.map((account) => {
                  const selected = account.account_id === selectedAccountId;
                  return (
                    <article
                      className={`native-account-row ${account.account_id.startsWith("littleskin-") ? "provider-littleskin" : "provider-microsoft"} ${selected ? "selected" : ""} ${account.needs_reauth ? "needs-reauth" : ""}`}
                      key={account.account_id}
                    >
                      <button
                        className="native-account-select"
                        disabled={
                          busy !== "" || selected || account.needs_reauth
                        }
                        onClick={() =>
                          void choose(account.account_id, account.player_name)
                        }
                      >
                        {account.account_id.startsWith("littleskin-") ? (
                          <UserRound size={21} />
                        ) : (
                          <ShieldCheck size={21} />
                        )}
                        <span>
                          <strong>{account.player_name}</strong>
                          <code>{account.player_uuid}</code>
                        </span>
                        {selected ? (
                          <span className="account-current">
                            <Check size={13} /> 当前身份
                          </span>
                        ) : (
                          <ChevronRight size={16} />
                        )}
                      </button>
                      {account.needs_reauth && (
                        <button
                          className="button account-reauth"
                          disabled={busy !== ""}
                          onClick={() => void startAuthorization()}
                        >
                          <KeyRound size={15} /> 重新授权
                        </button>
                      )}
                      <button
                        className="icon-button"
                        aria-label={`移除账号 ${account.player_name}`}
                        disabled={busy !== ""}
                        onClick={() => setRemoving(account.account_id)}
                      >
                        <Trash2 size={16} />
                      </button>
                      {removing === account.account_id && (
                        <div className="account-remove-confirm">
                          <p>
                            仅从本机移除，不撤销微软全局授权，也不终止已运行的游戏。
                          </p>
                          <div className="button-group">
                            <button
                              className="button"
                              onClick={() => setRemoving("")}
                            >
                              保留
                            </button>
                            <button
                              className="button danger-button"
                              disabled={busy !== ""}
                              onClick={async () => {
                                setBusy(`remove:${account.account_id}`);
                                setError("");
                                try {
                                  await removeAccount(account.account_id);
                                  setRemoving("");
                                  notify(`已从本机移除 ${account.player_name}`);
                                } catch (cause) {
                                  setError(getErrorMessage(cause));
                                } finally {
                                  setBusy("");
                                }
                              }}
                            >
                              确认移除
                            </button>
                          </div>
                        </div>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
            {littleSkinOpen && (
              <form
                className="form-stack"
                onSubmit={(event) => {
                  event.preventDefault();
                  void startLittleSkin();
                }}
              >
                <label className="field">
                  邮箱或角色名
                  <input
                    autoComplete="username"
                    value={username}
                    onChange={(event) => setUsername(event.target.value)}
                    required
                  />
                </label>
                <label className="field">
                  LittleSkin 密码
                  <input
                    type="password"
                    autoComplete="current-password"
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                    required
                  />
                </label>
                <button
                  className="button button-primary"
                  disabled={busy !== ""}
                >
                  {busy === "littleskin" ? "正在登录…" : "登录 LittleSkin"}
                </button>
              </form>
            )}
          </section>
        )}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          onClick={() => (attempt ? returnToAccounts() : closeDialog())}
        >
          <ArrowLeft size={15} /> {attempt ? "返回账号列表" : "关闭"}
        </button>
        {activeAttempt ? (
          <button
            className="button danger-button"
            disabled={busy !== ""}
            onClick={async () => {
              if (!attempt) return;
              setBusy("cancel");
              setError("");
              try {
                setAttempt(
                  await cancelActiveAuthAttempt(
                    nativeAccounts,
                    attempt,
                    observation.current,
                  ),
                );
              } catch (cause) {
                setError(getErrorMessage(cause));
              } finally {
                setBusy("");
              }
            }}
          >
            取消本次授权
          </button>
        ) : !attempt && !profileChoice ? (
          <>
            <button
              className="button"
              disabled={busy !== ""}
              onClick={() => {
                setLittleSkinOpen((open) => !open);
                  setPassword("");
                setError("");
              }}
            >
              {littleSkinOpen ? "取消 LittleSkin 登录" : "添加 LittleSkin 账号"}
            </button>
            {!littleSkinOpen && (
              <button
                className="button button-primary"
                disabled={busy !== ""}
                onClick={() => void startAuthorization()}
              >
                <Plus size={16} />{" "}
                {busy === "start" ? "正在获取设备码…" : "添加微软账号"}
              </button>
            )}
          </>
        ) : null}
      </footer>
    </Dialog>
  );
}
