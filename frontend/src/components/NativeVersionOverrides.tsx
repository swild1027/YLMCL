import { PolicyGroup } from "./PolicyGroup";
import "./instance-policies.css";
import { actionHint } from "../lib/actionHints";
import { launchHints } from "../lib/launchHints";
import { JavaPolicyField, WindowPolicyField } from "./LaunchPreferenceFields";
import {
  launchDefaults,
  describeMemory,
  describeJava,
  describeWindow,
  type LaunchDefaults,
} from "../lib/launchDefaults";
import Reveal from "./Reveal";
import FixedMemoryField, {
  memoryInRange,
  MemoryCapacityNote,
} from "./FixedMemoryField";
import type { MemoryCapacity } from "../lib/nativeVersionsGateway";
import { useEffect, useState } from "react";
import { ChevronDown, Cpu, MemoryStick, Monitor, Type } from "lucide-react";
import { useNativeAccounts } from "../lib/nativeAccountStore";
import { getErrorMessage } from "../lib/gateway";
import {
  nativeVersions,
  type VersionOverrides,
} from "../lib/nativeVersionsGateway";

type Edit = <K extends keyof VersionOverrides>(
  key: K,
  value: VersionOverrides[K],
) => void;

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
  const onlineAccounts = accounts.accounts.filter(a=>!a.account_id.startsWith("offline-"));
  const storedAccountMissing =
    accountId &&
    !onlineAccounts.some((account) => account.account_id === accountId);
  return (
    <>
      <label className="version-field">
        <span>登录方式</span>
        <select
          aria-label="版本登录方式"
          value={
            online ? "online" : value === "offline" ? "offline" : "inherit"
          }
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
          <option value="offline">离线登录</option>
          <option value="online">正版登录</option>
        </select>
      </label>
      {online && (
        <label className="version-field">
          <span>正版账号</span>
          <select
            aria-label="版本正版账号"
            value={accountId}
            disabled={accounts.loading || !!accounts.error}
            onChange={(event) =>
              onChange({
                online: { account_id: event.target.value || undefined },
              })
            }
          >
            <option value="">使用启动器当前账号</option>
            {storedAccountMissing && (
              <option value={accountId}>已保存账号不可用</option>
            )}
            {onlineAccounts.map((account) => (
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
    </>
  );
}

export default function NativeVersionOverrides({
  instanceId,
  gameVersion,
  instanceMemory,
  draft,
  edit,
  commandRepair,
  saveLabel,
  onSave,
  onGlobalSettings,
  overview,
  dirty,
  onDiscard,
  busy,
}: {
  instanceId: string;
  gameVersion?: string;
  instanceMemory?: number;
  draft: VersionOverrides;
  edit: Edit;
  commandRepair: boolean;
  saveLabel?: string;
  onSave: () => void;
  onGlobalSettings: () => void;
  overview: boolean;
  dirty: boolean;
  onDiscard: () => void;
  busy: boolean;
}) {
  const [defaults, setDefaults] = useState<LaunchDefaults>();
  const [defaultsError, setDefaultsError] = useState("");
  useEffect(() => {
    if (overview) return;
    let active = true;
    launchDefaults.read().then(
      (value) => {
        if (active) setDefaults(value);
      },
      (cause) => {
        if (active) setDefaultsError(getErrorMessage(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [overview]);
  const [memory, setMemory] = useState<
    MemoryCapacity & { allocated_mb: number }
  >();
  const [memoryRevision, retryMemory] = useState(0);
  const [memoryError, setMemoryError] = useState("");
  const previewMode =
    typeof draft.memory === "object"
      ? undefined
      : (draft.memory ?? "follow_global");
  useEffect(() => {
    if (overview) return;
    let active = true;
    void nativeVersions.memoryPreview(instanceId, previewMode).then(
      (value) => {
        if (active) {
          setMemory(value);
          setMemoryError("");
        }
      },
      (cause) => {
        if (active) {
          setMemory(undefined);
          setMemoryError(getErrorMessage(cause));
        }
      },
    );
    return () => {
      active = false;
    };
  }, [instanceId, overview, previewMode, memoryRevision]);

  const input = (
    key:
      | "window_title"
      | "custom_info"
      | "auto_join_server"
      | "pre_launch_command",
    label: string,
    placeholder: string,
    disabled = false,
  ) => (
    <label className="version-field">
      <span>{label}</span>
      <input
        value={draft[key] ?? ""}
        autoFocus={commandRepair && key === "pre_launch_command"}
        placeholder={placeholder}
        disabled={disabled}
        onChange={(event) => edit(key, event.target.value || undefined)}
      />
    </label>
  );
  const mode =
    typeof draft.memory === "object"
      ? "fixed"
      : (draft.memory ?? "follow_global");
  const fixed =
    typeof draft.memory === "object"
      ? draft.memory.fixed.megabytes
      : Math.min(
          instanceMemory ?? memory?.allocated_mb ?? 4096,
          memory?.max_fixed_mb ?? 4096,
        );
  const gigabytes = (value: number) =>
    (value / 1024).toLocaleString("zh-CN", { maximumFractionDigits: 1 }) +
    " GiB";
  const used = memory ? Math.max(0, memory.total_mb - memory.available_mb) : 0;
  const allocated = mode === "fixed" ? fixed : (memory?.allocated_mb ?? 0);
  const customInfoRemoved = /^(?:2[6-9]|[3-9]\d)\./.test(gameVersion ?? "");
  return (
    <form
      className="version-form"
      onInvalidCapture={(event) => {
        const section = (event.target as HTMLElement).closest("details");
        if (section) section.open = true;
      }}
      onSubmit={(event) => {
        event.preventDefault();
        if (overview || mode !== "fixed" || memoryInRange(fixed, memory))
          onSave();
      }}
    >
      {overview ? (
        <details className="instance-fold overview-caption">
          <summary>
            <Type size={16} />
            游戏内版本信息
          </summary>
          <fieldset className="version-panel version-fields" disabled={busy}>
            {input(
              "custom_info",
              "自定义信息",
              customInfoRemoved
                ? "Minecraft 26.1 起已移除此显示"
                : "使用游戏默认信息",
              customInfoRemoved,
            )}
            <p className="version-help">
              {customInfoRemoved
                ? "此版本的游戏客户端已移除自定义版本信息。"
                : "支持此选项的游戏版本会在主菜单左下角和 F3 调试信息中显示。"}
            </p>
            {!customInfoRemoved && (
              <button className="button" type="submit">
                保存启动选项
              </button>
            )}
          </fieldset>
        </details>
      ) : (
        <>
          <header className="instance-policy-summary">
            <div>
              <h2>这份游戏的启动配置</h2>
              <p>单独设置只影响当前实例，其他项目跟随启动器。</p>
            </div>
            <button
              type="button"
              className="text-button"
              onClick={onGlobalSettings}
            >
              查看全局默认值 →
            </button>
          </header>
          {defaultsError && (
            <p className="inline-error" role="alert">
              启动器默认值读取失败：{defaultsError}
            </p>
          )}
          <fieldset className="instance-policy-editors" disabled={busy}>
            <PolicyGroup
              title="游戏 Java"
              icon={Cpu}
              summary={
                draft.java && draft.java.kind !== "auto"
                  ? describeJava(draft.java)
                  : defaults
                    ? describeJava(defaults.java)
                    : "默认值未读取"
              }
              scope={
                draft.java && draft.java.kind !== "auto"
                  ? "仅此实例"
                  : "跟随启动器"
              }
            >
              <JavaPolicyField
                instance
                value={draft.java}
                onChange={(v) => edit("java", v)}
                inherited={defaults?.java}
              />
              {draft.java && draft.java.kind !== "auto" && (
                <button
                  type="button"
                  className="text-button policy-revert"
                  onClick={() => edit("java", undefined)}
                >
                  恢复跟随
                </button>
              )}
            </PolicyGroup>
            <PolicyGroup
              title="内存分配"
              icon={MemoryStick}
              open
              summary={
                mode === "follow_global" && !defaults
                  ? "默认值未读取"
                  : describeMemory(
                      mode === "follow_global"
                        ? defaults?.memory
                        : draft.memory,
                    )
              }
              scope={mode === "follow_global" ? "跟随启动器" : "仅此实例"}
            >
              <div
                className="version-memory-modes"
                role="radiogroup"
                aria-label="内存分配"
              >
                {(
                  [
                    ["follow_global", "跟随全局"],
                    ["auto", "自动配置"],
                    ["fixed", "自定义"],
                  ] as const
                ).map(([value, label]) => (
                  <div className="version-memory-choice" key={value}>
                    <label>
                      <input
                        type="radio"
                        name="version-memory-mode"
                        {...actionHint(launchHints[value])}
                        checked={mode === value}
                        disabled={value === "fixed" && !memory}
                        onChange={() =>
                          edit(
                            "memory",
                            value === "fixed"
                              ? { fixed: { megabytes: fixed } }
                              : value === "follow_global"
                                ? undefined
                                : value,
                          )
                        }
                      />{" "}
                      {label}
                    </label>
                  </div>
                ))}
              </div>
              <Reveal open={mode === "fixed"}>
                {memory && mode === "fixed" && (
                  <FixedMemoryField
                    label="自定义内存（MiB）"
                    value={fixed}
                    capacity={memory}
                    disabled={busy}
                    onChange={(megabytes) =>
                      edit("memory", { fixed: { megabytes } })
                    }
                  />
                )}
              </Reveal>
              {memory && !memoryError && (
                <div className="version-memory">
                  <MemoryCapacityNote capacity={memory} />
                  <div className="version-memory-track" aria-hidden="true">
                    <span
                      style={{
                        width:
                          Math.min(100, (used / memory.total_mb) * 100) + "%",
                      }}
                    />
                    <span
                      style={{
                        width:
                          (Math.max(
                            0,
                            Math.min(memory.available_mb, allocated),
                          ) /
                            memory.total_mb) *
                            100 +
                          "%",
                      }}
                    />
                  </div>
                  <div>
                    <span>
                      已使用 {gigabytes(used)} / {gigabytes(memory.total_mb)}
                    </span>
                    <span>游戏分配 {gigabytes(allocated)}</span>
                  </div>
                </div>
              )}
              {memoryError && (
                <p className="version-help">
                  暂时无法读取系统内存。
                  <button
                    type="button"
                    className="text-button"
                    onClick={() => retryMemory((v) => v + 1)}
                  >
                    重新读取
                  </button>
                </p>
              )}
              {mode !== "follow_global" && (
                <button
                  type="button"
                  className="text-button policy-revert"
                  onClick={() => edit("memory", undefined)}
                >
                  恢复跟随
                </button>
              )}
            </PolicyGroup>
            <PolicyGroup
              title="游戏窗口"
              icon={Monitor}
              summary={
                draft.window || defaults
                  ? describeWindow(draft.window ?? defaults?.window)
                  : "默认值未读取"
              }
              scope={draft.window ? "仅此实例" : "跟随启动器"}
            >
              <WindowPolicyField
                instance
                value={draft.window}
                onChange={(v) => edit("window", v)}
                inherited={defaults?.window}
              />
              {input(
                "window_title",
                "游戏窗口标题",
                defaults?.window_title
                  ? "跟随启动器 · " + defaults.window_title
                  : "使用游戏默认标题",
              )}
              {draft.window && (
                <button
                  type="button"
                  className="text-button policy-revert"
                  onClick={() => edit("window", undefined)}
                >
                  恢复跟随
                </button>
              )}
            </PolicyGroup>
          </fieldset>
          <fieldset className="version-panel version-fields" disabled={busy}>
            <h2>游戏目录</h2>
            <label className="version-field">
              <span>版本隔离</span>
              <select
                value={draft.isolation_policy ?? ""}
                {...actionHint(launchHints.isolation)}
                onChange={(event) =>
                  edit(
                    "isolation_policy",
                    (event.target.value ||
                      undefined) as VersionOverrides["isolation_policy"],
                  )
                }
              >
                <option value="">跟随默认设置</option>
                <option value="all">开启</option>
                <option value="off">关闭</option>
                <option value="mod_capable">安装加载器时开启</option>
                <option value="non_release">非正式版本开启</option>
                <option value="mod_capable_or_non_release">
                  安装加载器或非正式版本时开启
                </option>
              </select>
            </label>
          </fieldset>
          <fieldset className="version-panel version-fields" disabled={busy}>
            <h2>服务器</h2>
            <VersionLoginPreference
              value={draft.login}
              onChange={(login) => edit("login", login)}
            />
            {input(
              "auto_join_server",
              "自动进入服务器",
              "服务器地址，可带端口",
            )}
          </fieldset>
          <details
            className="version-panel version-advanced"
            open={commandRepair || undefined}
          >
            <summary>
              高级选项 <ChevronDown size={17} aria-hidden="true" />
            </summary>
            <fieldset className="version-fields" disabled={busy}>
              {(
                [
                  ["jvm_arguments", "Java 虚拟机参数"],
                  ["game_arguments", "游戏参数"],
                ] as const
              ).map(([key, label]) => (
                <label className="version-field" key={key}>
                  <span>{label}</span>
                  <textarea
                    rows={key === "jvm_arguments" ? 4 : 2}
                    value={draft[key]?.join("\n") ?? ""}
                    placeholder={
                      defaults?.[key]?.join("\n") ||
                      "每行一个参数；留空跟随启动器"
                    }
                    onChange={(event) => {
                      const values = event.target.value.split("\n");
                      edit(key, event.target.value ? values : undefined);
                    }}
                  />
                </label>
              ))}
              <label className="version-field">
                <span>内存管理</span>
                <select
                  value={draft.gc ?? "follow_global"}
                  {...actionHint(launchHints.gc)}
                  onChange={(event) =>
                    edit("gc", event.target.value as VersionOverrides["gc"])
                  }
                >
                  <option value="follow_global">跟随全局设置</option>
                  <option value="standard_g1">标准 G1GC</option>
                  <option value="unspecified">不指定（可自定义）</option>
                </select>
              </label>
              {input("pre_launch_command", "启动前执行命令", "留空时直接启动")}
              {draft.pre_launch_command && (
                <label className="version-check">
                  <input
                    type="checkbox"
                    checked={draft.pre_launch_wait !== false}
                    onChange={(e) =>
                      edit(
                        "pre_launch_wait",
                        e.target.checked ? undefined : false,
                      )
                    }
                  />{" "}
                  等待实例命令完成再启动游戏
                </label>
              )}
              {defaults?.pre_launch_command && (
                <p className="version-help">
                  先执行全局启动前命令，再执行本实例命令。
                </p>
              )}
              <label className="version-check">
                <input
                  type="checkbox"
                  checked={draft.disable_mod_updates === true}
                  onChange={(event) =>
                    edit(
                      "disable_mod_updates",
                      event.target.checked || undefined,
                    )
                  }
                />
                禁止更新 Mod
              </label>
              <label className="version-check">
                <input
                  type="checkbox"
                  checked={draft.pre_launch_file_check === false}
                  onChange={(event) =>
                    edit(
                      "pre_launch_file_check",
                      event.target.checked ? false : undefined,
                    )
                  }
                />
                跳过启动前文件复核
              </label>
            </fieldset>
          </details>
          <div className="version-form-footer" data-dirty={dirty}>
            {dirty && (
              <>
                <strong role="status">有未保存的更改</strong>
                <button
                  type="button"
                  className="text-button"
                  onClick={onDiscard}
                  disabled={busy}
                >
                  还原
                </button>
              </>
            )}
            <button className="button" type="button" onClick={onGlobalSettings}>
              全局设置
            </button>
            <button
              className="button button-primary"
              type="submit"
              disabled={
                busy ||
                !dirty ||
                (mode === "fixed" && !memoryInRange(fixed, memory))
              }
            >
              {busy ? "正在保存…" : (saveLabel ?? "保存设置")}
            </button>
          </div>
        </>
      )}
    </form>
  );
}
