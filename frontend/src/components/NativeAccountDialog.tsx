import {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Copy,
  ExternalLink,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import AccountFace from "./AccountFace";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  accountKindLabel,
  nativeAccountKind,
  nativeAccounts,
  type AccountSummary,
} from "../lib/nativeAccountsGateway";
import type { AuthAttemptSnapshot } from "../lib/nativeAccountsGateway";
import {
  cancelActiveAuthAttempt,
  isTerminalAuthState,
  observeAuthAttempt,
} from "../lib/authAttemptObserver";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import {
  createAuthStartController,
  type AuthVerificationHandoff,
} from "../lib/authStartController";
import { getErrorMessage } from "../lib/gateway";
import "./account-native.css";

export type AccountDialogHandle = { stopAuthHandoff: () => void };

export default function NativeAccountDialog({
  onClose,
  notify,
  ref,
}: {
  onClose: () => void;
  notify: (message: string) => void;
  ref?: Ref<AccountDialogHandle>;
}) {
  const {
    accounts,
    selectedAccountId,
    selectedAccount,
    loading,
    refreshing,
    error: storeError,
    refresh,
    selectAccount,
    clearSelection,
    createOffline,
    removeAccount,
  } = useNativeAccounts();
  const { selectedInstance } = useNativeInstances();
  const offlineName = selectedInstance?.identity.name ?? "Player";
  const [attempt, setAttempt] = useState<AuthAttemptSnapshot | null>(null);
  const [handoff, setHandoff] = useState<
    AuthVerificationHandoff | "pending" | null
  >(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [removing, setRemoving] = useState("");
  const [addLocal, setAddLocal] = useState(false);
  const [newName, setNewName] = useState("");
  const [littleSkinOpen, setLittleSkinOpen] = useState(false);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [profileChoice, setProfileChoice] = useState<{
    attempt_id: string;
    profiles: { id: string; name: string }[];
  } | null>(null);
  const loginForm = useRef<HTMLFormElement>(null);
  const startController = useRef<ReturnType<
    typeof createAuthStartController
  > | null>(null);
  const observation = useRef<AbortController | null>(null);
  if (!startController.current)
    startController.current = createAuthStartController(nativeAccounts);
  useImperativeHandle(
    ref,
    () => ({
      stopAuthHandoff: () => startController.current?.invalidate(),
    }),
    [],
  );
  useEffect(() => () => startController.current?.invalidate(), []);
  useEffect(() => {
    if (littleSkinOpen && !attempt && !profileChoice) {
      loginForm.current?.querySelector<HTMLInputElement>("input")?.focus();
    }
  }, [littleSkinOpen, attempt, profileChoice]);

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
        if (snapshot.state !== "waiting_for_user") {
          startController.current?.invalidate();
          setHandoff(null);
        }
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
    setHandoff(null);
    let started;
    try {
      started = await startController.current!.start();
    } catch (cause) {
      setError(getErrorMessage(cause));
      setBusy("");
      return;
    }
    if (!started) return;
    setAttempt(started.snapshot);
    setBusy("");
    if (started.snapshot.state !== "waiting_for_user") return;
    setHandoff("pending");
    const result = await started.prepareVerification();
    if (result) setHandoff(result);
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
      if (accountId) await selectAccount(accountId);
      else await clearSelection();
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
    setBusy((current) => (current === "start" ? "" : current));
    setAttempt(null);
    setHandoff(null);
    setProfileChoice(null);
    setPassword("");
    setError("");
    setNotice("");
  };
  const offlineAccounts = accounts.filter(
    (a) => nativeAccountKind(a.account_id) === "offline",
  );
  const onlineAccounts = accounts.filter(
    (a) => nativeAccountKind(a.account_id) !== "offline",
  );
  const controlsBusy = !!busy || refreshing || loading;
  const activeAttempt = attempt && !isTerminalAuthState(attempt.state);
  function savedRow(account: AccountSummary) {
    const selected = account.account_id === selectedAccountId;
    const offline = nativeAccountKind(account.account_id) === "offline";
    const littleSkin = account.account_id.startsWith("littleskin-");
    return (
      <article
        className={`native-account-row ${selected ? "selected" : ""}`}
        key={account.account_id}
      >
        <button
          className="native-account-select"
          aria-pressed={selected}
          disabled={busy !== "" || refreshing}
          onClick={() => {
            if (account.needs_reauth) {
              if (littleSkin) {
                setAddLocal(false);
                setUsername(account.player_name);
                setLittleSkinOpen(true);
              } else void startAuthorization();
            } else if (!selected)
              void choose(account.account_id, account.player_name);
          }}
        >
          <AccountFace
            name={account.player_name}
            accountId={account.account_id}
          />
          <span className="account-card-copy">
            <strong>{account.player_name}</strong>
            <small>
              {accountKindLabel(account.account_id)}
              {selected && " · 当前默认"}
              {account.needs_reauth ? " · 需重新登录" : ""}
            </small>
          </span>
          {selected && <Check className="account-current" size={16} />}
        </button>
        <button
          className="icon-button account-remove"
          title="移除账号"
          aria-label={`移除账号 ${account.player_name}`}
          disabled={controlsBusy}
          onClick={() => setRemoving(account.account_id)}
        >
          <Trash2 size={16} />
        </button>
        {removing === account.account_id && (
          <div className="account-remove-confirm">
            <p>
              从本机移除 {account.player_name}？
              {offline && " 不会删除皮肤或存档。"}
              {selected && " 移除后会改用实例身份。"}
            </p>
            <div className="button-group">
              <button className="button" onClick={() => setRemoving("")}>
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
  }
  return (
    <>
      <div className="native-account-layout">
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
          <section className="device-auth-workspace">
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
                  <p>
                    {attempt.error
                      ? getErrorMessage(attempt.error)
                      : "可以开始一次新的授权。"}
                  </p>
                </div>
                <button
                  className="button button-primary"
                  disabled={busy !== ""}
                  onClick={() => void startAuthorization()}
                >
                  <RefreshCw size={16} /> 重新授权
                </button>
              </div>
            ) : attempt.state === "verifying" ? (
              <div className="auth-result" role="status">
                <ShieldCheck size={28} aria-hidden="true" />
                <div>
                  <h3>已收到授权，正在确认账号</h3>
                  <p>
                    正在核对 Minecraft Java
                    版资格和游戏角色。留在这里等结果，不用再次输入设备码。
                  </p>
                </div>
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
                      disabled={handoff === "pending" || busy !== ""}
                      onClick={async () => {
                        setHandoff(null);
                        try {
                          await nativeAccounts.copyVerificationCode(
                            attempt.attempt_id,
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
                    disabled={busy !== "" || handoff === "pending"}
                    onClick={async () => {
                      setHandoff(null);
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
                    <ExternalLink size={16} aria-hidden="true" /> 打开微软授权页
                  </button>
                  <code>{attempt.verification_uri}</code>
                </div>
                <p
                  className="auth-observation"
                  role={
                    handoff &&
                    handoff !== "pending" &&
                    (!handoff.copied || !handoff.opened)
                      ? "alert"
                      : "status"
                  }
                >
                  {handoff === "pending"
                    ? "正在复制授权代码并打开默认浏览器…"
                    : handoff?.copied && handoff.opened
                      ? "授权代码已复制，已打开默认浏览器。请在微软网页上粘贴代码。"
                      : handoff?.copied
                        ? "授权代码已复制。未能自动打开浏览器，请点击「打开微软授权页」。"
                        : handoff?.opened
                          ? "已打开微软授权页，但未能自动复制。请点击复制按钮，或手动输入上方代码。"
                          : handoff
                            ? "未能自动复制代码或打开浏览器，请使用上面的复制和打开按钮。"
                            : "完成网页授权后，这里会自动更新。"}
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
            <div className="section-heading account-list-heading">
              <div>
                <h3>默认启动身份</h3>
                <p>实例单独设置了登录方式时，优先使用实例设置。</p>
              </div>
              <button
                className="icon-button"
                aria-label="刷新账号列表"
                disabled={controlsBusy}
                onClick={() =>
                  void refresh().catch((cause) =>
                    setError(getErrorMessage(cause)),
                  )
                }
              >
                <RefreshCw size={16} aria-hidden="true" />
              </button>
            </div>
            {loading || (refreshing && !accounts.length) ? (
              <p role="status">正在读取本机账号…</p>
            ) : storeError && !accounts.length ? (
              <p>账号列表暂不可用，可以用上面的刷新按钮重试。</p>
            ) : (
              <>
                <div className="account-default">
                  <div>
                    <strong>
                      {selectedAccount?.player_name ?? offlineName}
                    </strong>
                    <small>
                      {selectedAccount
                        ? accountKindLabel(selectedAccount.account_id)
                        : "跟随实例 · 不是已保存的账号"}
                    </small>
                  </div>
                  {selectedAccount && (
                    <button
                      className="button"
                      disabled={controlsBusy}
                      onClick={() => void choose("", offlineName)}
                    >
                      使用实例身份
                    </button>
                  )}
                </div>
                <section
                  className="account-family"
                  aria-labelledby="offline-account-heading"
                >
                  <div className="account-family-heading">
                    <h4 id="offline-account-heading">
                      离线账号 <small>{offlineAccounts.length}</small>
                    </h4>
                    <div className="account-family-actions">
                      <button
                        className="button"
                        disabled={controlsBusy || addLocal}
                        onClick={() => {
                          setAddLocal(true);
                          setLittleSkinOpen(false);
                          setPassword("");
                          setError("");
                        }}
                      >
                        <Plus size={15} aria-hidden="true" /> 添加离线账号
                      </button>
                    </div>
                  </div>
                  <div className="native-account-list">
                    {offlineAccounts.length ? (
                      offlineAccounts.map(savedRow)
                    ) : (
                      <p className="account-list-empty">
                        还没有保存的离线账号。添加后可按玩家名切换。
                      </p>
                    )}
                  </div>
                  {addLocal && (
                    <form
                      className="form-stack account-add-form"
                      onSubmit={(event) => {
                        event.preventDefault();
                        setBusy("add-offline");
                        setError("");
                        void createOffline(newName)
                          .then(() => {
                            setAddLocal(false);
                            setNewName("");
                            notify("已添加并选中新的离线账号");
                          })
                          .catch((cause) => setError(getErrorMessage(cause)))
                          .finally(() => setBusy(""));
                      }}
                    >
                      <label className="field">
                        离线玩家名
                        <input
                          autoFocus
                          value={newName}
                          minLength={3}
                          maxLength={16}
                          pattern="[A-Za-z0-9_]{3,16}"
                          required
                          placeholder="3–16 位英文字母、数字或下划线"
                          onChange={(event) => setNewName(event.target.value)}
                        />
                      </label>
                      <small>换名进入同一个世界，背包和进度可能不同。</small>
                      <div className="button-group">
                        <button
                          type="button"
                          className="button"
                          disabled={controlsBusy}
                          onClick={() => setAddLocal(false)}
                        >
                          取消
                        </button>
                        <button
                          type="submit"
                          className="button button-primary"
                          disabled={controlsBusy}
                        >
                          添加并设为默认
                        </button>
                      </div>
                    </form>
                  )}
                </section>
                <section
                  className="account-family"
                  aria-labelledby="online-account-heading"
                >
                  <div className="account-family-heading">
                    <h4 id="online-account-heading">
                      在线账号 <small>{onlineAccounts.length}</small>
                    </h4>
                    <div className="account-family-actions">
                      <button
                        className="button"
                        disabled={controlsBusy || littleSkinOpen}
                        onClick={() => {
                          setAddLocal(false);
                          setLittleSkinOpen(true);
                          setPassword("");
                          setError("");
                        }}
                      >
                        <Plus size={15} aria-hidden="true" /> 添加 LittleSkin
                        账号
                      </button>
                      <button
                        className="button"
                        disabled={controlsBusy}
                        onClick={() => {
                          setAddLocal(false);
                          setLittleSkinOpen(false);
                          setPassword("");
                          void startAuthorization();
                        }}
                      >
                        <Plus size={15} aria-hidden="true" />{" "}
                        {busy === "start" ? "正在获取设备码…" : "添加微软账号"}
                      </button>
                    </div>
                  </div>
                  <div className="native-account-list">
                    {onlineAccounts.length ? (
                      onlineAccounts.map(savedRow)
                    ) : (
                      <p className="account-list-empty">还没有在线账号。</p>
                    )}
                  </div>
                  {littleSkinOpen && (
                    <form
                      className="form-stack account-add-form"
                      ref={loginForm}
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
                      <div className="button-group">
                        <button
                          type="button"
                          className="button"
                          disabled={controlsBusy}
                          onClick={() => {
                            setLittleSkinOpen(false);
                            setPassword("");
                            setError("");
                          }}
                        >
                          取消
                        </button>
                        <button
                          type="submit"
                          className="button button-primary"
                          disabled={controlsBusy}
                        >
                          {busy === "littleskin"
                            ? "正在登录…"
                            : "登录 LittleSkin"}
                        </button>
                      </div>
                    </form>
                  )}
                </section>
              </>
            )}
          </section>
        )}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          onClick={() =>
            attempt || profileChoice ? returnToAccounts() : closeDialog()
          }
        >
          {attempt || profileChoice ? (
            <>
              <ArrowLeft size={15} aria-hidden="true" /> 返回账号列表
            </>
          ) : (
            "关闭"
          )}
        </button>
        {activeAttempt ? (
          <button
            className="button danger-button"
            disabled={busy !== ""}
            onClick={async () => {
              if (!attempt) return;
              startController.current?.invalidate();
              setHandoff(null);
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
        ) : null}
      </footer>
    </>
  );
}
