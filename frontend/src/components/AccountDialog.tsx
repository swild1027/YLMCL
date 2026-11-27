import Reveal from "./Reveal";
import { useState } from "react";
import {
  Check,
  ChevronRight,
  Copy,
  Plus,
  Shield,
  Trash2,
  UserRound,
  Shirt,
} from "lucide-react";
import Dialog from "./Dialog";
import { useLauncher } from "../lib/store";
import { getErrorMessage } from "../lib/gateway";
import type { Account } from "../lib/types";
import SkinAvatar from "./SkinAvatar";
import SkinChangePanel from "./SkinChangePanel";
import "./skin-preview.css";

const profileKey = (account: Account) =>
  JSON.stringify([account.type, account.name, account.serverUrl ?? ""]);
const typeLabel = (account: Account) =>
  account.type === "offline"
    ? "离线玩家"
    : account.type === "microsoft"
      ? "微软正版 · 演示"
      : "LittleSkin · 演示";

export default function AccountDialog({
  onClose,
  notify,
}: {
  onClose: () => void;
  notify: (message: string) => void;
}) {
  const { account, accounts = [], saveAccount, removeAccount } = useLauncher("account", "accounts", "saveAccount", "removeAccount");
  const [adding, setAdding] = useState(false);
  const [type, setType] = useState<Account["type"]>("offline");
  const [name, setName] = useState("");
  const [server, setServer] = useState("https://littleskin.cn");
  const [authorized, setAuthorized] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [removing, setRemoving] = useState("");
  const [skinFor, setSkinFor] = useState("");
  async function select(profile: Account) {
    setBusy(true);
    setError("");
    try {
      await saveAccount(profile);
      notify("已切换演示玩家 " + profile.name);
      onClose();
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Dialog title="玩家与账号" onClose={onClose}>
      <div className="dialog-body">
        <p className="preview-hint">
          本地演示账号 · 不请求认证服务，不收集密码或令牌。
        </p>
        {!adding ? (
          <>
            <div className="section-heading">
              <div>
                <h3>
                  我的玩家{" "}
                  <span className="subtle-count">{accounts.length}</span>
                </h3>
                <p>选择玩家，准备下一次冒险。</p>
              </div>
              <button
                className="button"
                disabled={busy}
                onClick={() => {
                  setAdding(true);
                  setError("");
                  setMessage("");
                }}
              >
                <Plus size={15} />
                添加账号
              </button>
            </div>
            <div className="saved-accounts">
              {accounts.map((profile) => {
                const key = profileKey(profile);
                const active = key === profileKey(account);
                return (
                  <div
                    className={
                      "saved-account " + (active ? "current-account" : "")
                    }
                    key={key}
                  >
                    <button
                      className="saved-account-select"
                      disabled={busy || active}
                      onClick={() => void select(profile)}
                    >
                      <SkinAvatar account={profile} />
                      <span className="account-profile-copy">
                        <strong>{profile.name}</strong>
                        <small>{typeLabel(profile)}</small>
                        {profile.serverUrl && (
                          <small className="account-server">
                            {profile.serverUrl}
                          </small>
                        )}
                      </span>
                      {active ? (
                        <span className="account-current">
                          <Check size={12} />
                          当前使用
                        </span>
                      ) : (
                        <ChevronRight size={15} />
                      )}
                    </button>
                    <button
                      className="icon-button"
                      aria-label={"更换 " + profile.name + " 的皮肤"}
                      aria-expanded={skinFor === key}
                      onClick={() => setSkinFor(skinFor === key ? "" : key)}
                    >
                      <Shirt size={16} />
                    </button>
                    {removing === key ? (
                      <div className="account-remove-confirm">
                        <span>移除本地演示资料？</span>
                        <button
                          className="text-button"
                          disabled={busy}
                          onClick={() => setRemoving("")}
                        >
                          保留
                        </button>
                        <button
                          className="text-button danger-button"
                          disabled={busy}
                          onClick={async () => {
                            setBusy(true);
                            setError("");
                            try {
                              await removeAccount(profile);
                              setRemoving("");
                              setMessage("演示账号已移除。");
                            } catch (cause) {
                              setError(getErrorMessage(cause));
                            } finally {
                              setBusy(false);
                            }
                          }}
                        >
                          确认移除
                        </button>
                      </div>
                    ) : (
                      <button
                        className="icon-button"
                        disabled={busy || accounts.length <= 1}
                        title={
                          accounts.length <= 1
                            ? "至少保留一个玩家"
                            : "移除演示账号"
                        }
                        aria-label={"移除账号 " + profile.name}
                        onClick={() => setRemoving(key)}
                      >
                        <Trash2 size={15} />
                      </button>
                    )}
                    <Reveal
                      open={skinFor === key}
                      className="account-skin-reveal"
                    >
                      <div className="account-skin-panel">
                        <SkinChangePanel account={profile} />
                      </div>
                    </Reveal>
                  </div>
                );
              })}
            </div>
            <p className="account-manager-help">
              头像与人物使用相同皮肤。在线账号的真实授权、续期与皮肤同步在后续接入。
            </p>
          </>
        ) : (
          <>
            <div className="account-types">
              {[
                ["offline", "离线玩家"],
                ["microsoft", "微软正版"],
                ["littleskin", "LittleSkin"],
              ].map(([key, label]) => (
                <button
                  key={key}
                  className={type === key ? "selected" : ""}
                  aria-pressed={type === key}
                  onClick={() => {
                    setType(key as Account["type"]);
                    setAuthorized(false);
                    setError("");
                  }}
                >
                  {key === "offline" ? (
                    <UserRound size={18} />
                  ) : (
                    <Shield size={18} />
                  )}
                  {label}
                </button>
              ))}
            </div>
            <div className="form-stack">
              {type === "littleskin" && (
                <label className="field">
                  皮肤站地址
                  <input
                    type="url"
                    value={server}
                    onChange={(e) => setServer(e.target.value)}
                  />
                  <small>使用 HTTPS 地址；演示不会发送请求。</small>
                </label>
              )}
              <label className="field">
                玩家名称
                <input
                  autoFocus
                  value={name}
                  maxLength={type === "offline" ? 16 : 48}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="你的游戏名称"
                />
                <small>
                  {type === "offline"
                    ? "使用 3–16 位英文字母、数字或下划线。"
                    : "演示用显示名称，真实信息将来自认证结果。"}
                </small>
              </label>
              {type !== "offline" && (
                <div className="device-preview">
                  <strong>设备授权流程预览</strong>
                  <p>这个演示验证码不会发送到微软或皮肤站。</p>
                  <div className="device-code">
                    <code>YLMCL-DEMO</code>
                    <button
                      className="icon-button"
                      aria-label="复制演示验证码"
                      onClick={async () => {
                        try {
                          await navigator.clipboard.writeText("YLMCL-DEMO");
                          setMessage("演示验证码已复制。");
                        } catch {
                          setError("无法访问剪贴板，请手动复制演示验证码。");
                        }
                      }}
                    >
                      <Copy size={16} />
                    </button>
                  </div>
                  <button
                    className="button"
                    onClick={() => setAuthorized(true)}
                  >
                    {authorized ? (
                      <>
                        <Check size={15} />
                        模拟授权已完成
                      </>
                    ) : (
                      "模拟完成授权"
                    )}
                  </button>
                </div>
              )}
            </div>
          </>
        )}
        {message && (
          <p className="inline-success" role="status">
            {message}
          </p>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <footer className="dialog-footer">
        <button
          className="button"
          onClick={
            adding
              ? () => {
                  setAdding(false);
                  setError("");
                  setMessage("");
                }
              : onClose
          }
        >
          {adding ? "返回账号列表" : "关闭"}
        </button>
        {adding && (
          <button
            className="button button-primary"
            disabled={
              busy || !name.trim() || (type !== "offline" && !authorized)
            }
            onClick={() =>
              void select({
                name,
                type,
                ...(type === "littleskin" ? { serverUrl: server } : {}),
              })
            }
          >
            {busy ? "保存中…" : "添加并使用"}
          </button>
        )}
      </footer>
    </Dialog>
  );
}
