import { useEffect, useState } from "react";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  type VersionOverrides,
} from "../lib/nativeVersionsGateway";

const textFields = [
  ["window_title", "游戏窗口标题", false],
  ["custom_info", "自定义信息", false],
  ["java_path", "Java 路径", true],
  ["auto_join_server", "自动进入服务器", true],
  ["pre_launch_command", "启动前命令", true],
] as const;

const toggles = [
  ["isolation", "版本隔离覆盖", true],
  ["disable_mod_updates", "禁止更新 Mod", true],
  ["java_compat_warning", "Java 兼容提醒", false],
  ["pre_launch_file_check", "启动前文件复核", true],
] as const;

function VersionLoginPreference({
  value,
  onChange,
}: {
  value: VersionOverrides["login"];
  onChange: (value: VersionOverrides["login"]) => void;
}) {
  const accounts = useNativeAccounts();
  const online = typeof value === "object" ? value.online : undefined;
  const accountId = online?.account_id ?? "";
  const storedAccountMissing =
    accountId &&
    !accounts.accounts.some((account) => account.account_id === accountId);
  return (
    <fieldset className="version-setting-group">
      <legend>登录偏好</legend>
      <p>启动时优先使用此版本的登录偏好。跟随启动器时使用启动器的账号选择。</p>
      <label className="field">
        登录方式
        <select
          aria-label="版本登录方式"
          value={typeof value === "object" ? "online" : (value ?? "inherit")}
          onChange={(event) => {
            const mode = event.target.value;
            onChange(
              mode === "online"
                ? { online: {} }
                : mode === "offline"
                  ? "offline"
                  : undefined,
            );
          }}
        >
          <option value="inherit">跟随启动器</option>
          <option value="offline">离线</option>
          <option value="online">正版</option>
        </select>
      </label>
      {online && (
        <label className="field">
          正版账号
          <select
            aria-label="版本正版账号"
            value={accountId}
            disabled={accounts.loading || Boolean(accounts.error)}
            onChange={(event) =>
              onChange({
                online: { account_id: event.target.value || undefined },
              })
            }
          >
            <option value="">使用启动器当前账号</option>
            {storedAccountMissing && (
              <option value={accountId}>
                {accounts.loading ? "正在读取已保存账号…" : "已保存账号不可用"}
              </option>
            )}
            {accounts.accounts.map((account) => (
              <option key={account.account_id} value={account.account_id}>
                {account.player_name}
                {account.needs_reauth ? "（需重新授权）" : ""}
              </option>
            ))}
          </select>
        </label>
      )}
      {online && accounts.error && (
        <p className="inline-error" role="alert">
          {accounts.error}
        </p>
      )}
    </fieldset>
  );
}

export default function NativeVersionOverrides({
  instanceId,
  overview = false,
  onSavingChange,
}: {
  instanceId: string;
  overview?: boolean;
  onSavingChange: (saving: boolean) => void;
}) {
  const [draft, setDraft] = useState<VersionOverrides>();
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    void nativeVersions.getSettings(instanceId).then(
      (result) => {
        if (active) setDraft(result.settings);
      },
      (cause) => {
        if (active) setError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [instanceId]);

  function edit<K extends keyof VersionOverrides>(
    key: K,
    value: VersionOverrides[K],
  ) {
    setDraft((current) => ({ ...current, [key]: value }));
    setSaved(false);
  }

  if (!draft)
    return error ? (
      <p className="inline-error" role="alert">
        {error}
      </p>
    ) : (
      <p role="status">正在读取单版本覆盖…</p>
    );

  const memoryMode =
    typeof draft.memory === "object" ? "fixed" : (draft.memory ?? "");
  return (
    <form
      className="form-stack native-disclosure-body"
      onSubmit={(event) => {
        event.preventDefault();
        setBusy(true);
        onSavingChange(true);
        setSaved(false);
        setError("");
        void nativeVersions
          .setSettings(instanceId, draft)
          .then(
            (result) => {
              setDraft(result.settings);
              setSaved(true);
            },
            (cause) => setError(getErrorMessage(cause)),
          )
          .finally(() => {
            setBusy(false);
            onSavingChange(false);
          });
      }}
    >
      {overview ? (
        <fieldset className="version-setting-group" disabled={busy}>
          <legend>版本显示偏好</legend>
          <label className="field">
            自定义显示名称
            <input
              value={draft.display_name ?? ""}
              placeholder="留空使用原名称"
              onChange={(event) =>
                edit("display_name", event.target.value || undefined)
              }
            />
          </label>
          <label className="field">
            版本描述
            <textarea
              value={draft.description ?? ""}
              onChange={(event) =>
                edit("description", event.target.value || undefined)
              }
            />
          </label>
          <label>
            <input
              type="checkbox"
              checked={draft.favorite === true}
              onChange={(event) =>
                edit("favorite", event.target.checked || undefined)
              }
            />{" "}
            收藏此版本
          </label>
        </fieldset>
      ) : (
        <>
          <p>
            启动时会读取已保存的隔离、登录、Java、内存、垃圾回收、JVM
            与游戏参数、启动前命令及文件复核。自动进服取决于游戏版本。系统内存和实际分配暂不可显示。
          </p>
          <fieldset className="version-setting-group" disabled={busy}>
            <legend>启动和内存</legend>
            <VersionLoginPreference
              value={draft.login}
              onChange={(login) => edit("login", login)}
            />
            {textFields.map(([key, label, available]) => (
              <label key={key} className="field">
                {label}
                {!available && "（待接入）"}
                <input
                  disabled={!available}
                  aria-label={label}
                  value={draft[key] ?? ""}
                  placeholder="留空继承"
                  onChange={(event) =>
                    edit(key, event.target.value || undefined)
                  }
                />
              </label>
            ))}
            <label className="field">
              内存分配
              <select
                aria-label="内存分配"
                value={memoryMode}
                onChange={(event) => {
                  const mode = event.target.value;
                  edit(
                    "memory",
                    mode === "fixed"
                      ? { fixed: { megabytes: 0 } }
                      : mode === "auto" || mode === "follow_global"
                        ? mode
                        : undefined,
                  );
                }}
              >
                <option value="">继承</option>
                <option value="follow_global">跟随全局</option>
                <option value="auto">自动</option>
                <option value="fixed">自定义</option>
              </select>
            </label>
            {typeof draft.memory === "object" && (
              <label className="field">
                自定义内存（MiB）
                <input
                  type="number"
                  min={256}
                  required
                  value={draft.memory.fixed.megabytes || ""}
                  onChange={(event) =>
                    edit("memory", {
                      fixed: { megabytes: Number(event.target.value) },
                    })
                  }
                />
              </label>
            )}
            <label className="field">
              内存管理
              <select
                value={draft.gc ?? ""}
                onChange={(event) =>
                  edit(
                    "gc",
                    (event.target.value || undefined) as VersionOverrides["gc"],
                  )
                }
              >
                <option value="">继承</option>
                <option value="follow_global">跟随全局</option>
                <option value="standard_g1">标准 G1GC</option>
                <option value="unspecified">不指定</option>
              </select>
            </label>
            {toggles.map(([key, label, available]) => (
              <label key={key} className="field">
                {label}
                {!available && "（待接入）"}
                <select
                  disabled={!available}
                  value={draft[key] === undefined ? "" : String(draft[key])}
                  onChange={(event) =>
                    edit(
                      key,
                      event.target.value === ""
                        ? undefined
                        : event.target.value === "true",
                    )
                  }
                >
                  <option value="">继承</option>
                  <option value="true">开启</option>
                  <option value="false">关闭</option>
                </select>
              </label>
            ))}
            {(
              [
                ["jvm_arguments", "JVM 参数"],
                ["game_arguments", "游戏参数"],
              ] as const
            ).map(([key, label]) => (
              <label key={key} className="field">
                {label}
                <textarea
                  value={draft[key]?.join("\n") ?? ""}
                  placeholder="每行一个参数"
                  onChange={(event) =>
                    edit(
                      key,
                      event.target.value
                        ? event.target.value.split("\n")
                        : undefined,
                    )
                  }
                />
              </label>
            ))}
          </fieldset>
        </>
      )}
      <button className="button button-primary native-save" disabled={busy}>
        {overview ? "保存个性化" : "保存单版本覆盖"}
      </button>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      {saved && (
        <p className="inline-success" role="status">
          覆盖已保存。
        </p>
      )}
    </form>
  );
}
