import AppearanceSettings from "../components/AppearanceSettings";
import NumericSlider from "../components/NumericSlider";
import PathField from "../components/PathField";
import Reveal from "../components/Reveal";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import type { LauncherAppearance } from "../lib/launcherAppearance";
import { useEffect, useState } from "react";
import { useNativeInstances } from "../lib/nativeInstanceStore";
import {
  describeIsolationPolicy,
  ISOLATION_POLICIES,
} from "../lib/instanceDisplay";
import {
  nativeInstances,
  type IsolationPolicy,
  type LauncherSettings,
  type SourcePreference,
} from "../lib/nativeInstancesGateway";
import { getErrorMessage } from "../lib/gateway";
import { nativeResourceGateway } from "../lib/nativeResourceGateway";
import "./native-product.css";

export default function NativeSettings({
  appearance,
  onAppearanceChange,
}: {
  appearance: LauncherAppearance;
  onAppearanceChange: (appearance: LauncherAppearance) => void;
}) {
  const store = useNativeInstances();
  const [editedPolicy, setEditedPolicy] = useState<IsolationPolicy | null>(
    null,
  );
  const policy = editedPolicy ?? store.launcherPolicy;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  return (
    <section className="native-settings" aria-label="启动器设置">
      <header className="native-page-heading">
        <div>
          <h1>设置</h1>
          <p>调整启动器外观、游戏下载和默认实例行为。</p>
        </div>
      </header>
      <AppearanceSettings
        appearance={appearance}
        onChange={onAppearanceChange}
      />
      <form
        className="native-settings-section"
        onSubmit={(event) => {
          event.preventDefault();
          setBusy(true);
          setError("");
          setNotice("");
          void store
            .setLauncherIsolation(policy)
            .then(() => {
              setEditedPolicy(null);
              setNotice("默认隔离策略已保存。");
            })
            .catch((cause) => setError(getErrorMessage(cause)))
            .finally(() => setBusy(false));
        }}
      >
        <div>
          <h2>默认版本隔离</h2>
          <p>为未单独设置的实例选择默认的目录布局。</p>
        </div>
        <div className="form-stack">
          <label className="field">
            默认策略
            <select
              disabled={busy || Boolean(store.launcherError)}
              value={policy}
              onChange={(event) =>
                setEditedPolicy(event.target.value as IsolationPolicy)
              }
            >
              {ISOLATION_POLICIES.map((value) => (
                <option key={value} value={value}>
                  {describeIsolationPolicy(value)}
                </option>
              ))}
            </select>
          </label>
          <button
            className="button button-primary native-save"
            disabled={busy || Boolean(store.launcherError)}
          >
            保存默认策略
          </button>
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p className="inline-success" role="status">
              {notice}
            </p>
          )}
        </div>
      </form>
      <DownloadSettings />
      <CurseForgeSettings />
    </section>
  );
}

function CurseForgeSettings() {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  return (
    <form
      className="native-settings-section"
      onSubmit={(event) => {
        event.preventDefault();
        const form = event.currentTarget;
        const key = String(new FormData(form).get("key") ?? "").trim();
        if (saving || !key) return;
        setSaving(true);
        setError("");
        setSaved(false);
        void nativeResourceGateway
          .configureCurseForge(key)
          .then(() => {
            form.reset();
            setSaved(true);
          })
          .catch((cause) => setError(getErrorMessage(cause)))
          .finally(() => setSaving(false));
      }}
    >
      <div>
        <h2>CurseForge</h2>
        <p>密钥验证后加密保存在当前 Windows 用户下。在下载中心切换资源来源。</p>
      </div>
      <div className="form-stack">
        <label className="field">
          CurseForge API Key
          <input
            name="key"
            type="password"
            autoComplete="off"
            required
            disabled={saving}
          />
        </label>
        <button className="button button-primary native-save" disabled={saving}>
          {saving ? "正在验证…" : "验证并保存"}
        </button>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {saved && (
          <p className="inline-success" role="status">
            密钥已保存。现在可以在下载中心使用 CurseForge。
          </p>
        )}
      </div>
    </form>
  );
}

const SOURCE_OPTIONS: { value: SourcePreference; label: string }[] = [
  { value: "official_first", label: "官方优先" },
  { value: "mirror_first", label: "镜像优先" },
  { value: "official_only", label: "仅官方" },
];

function DownloadSettings() {
  const [settings, setSettings] = useState<LauncherSettings | null>(null);
  const [concurrency, setConcurrency] = useState("8");
  const [speed, setSpeed] = useState("10485760");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  function apply(value: LauncherSettings) {
    setSettings(value);
    setConcurrency(
      typeof value.download.concurrency === "object"
        ? String(value.download.concurrency.fixed.level)
        : "8",
    );
    setSpeed(
      typeof value.download.speed_limit === "object"
        ? String(value.download.speed_limit.bytes_per_second.bytes_per_second)
        : "10485760",
    );
  }
  function load(isCurrent = () => true) {
    setLoading(true);
    setError("");
    return nativeInstances
      .launcherState()
      .then((state) => {
        if (isCurrent()) apply(state.settings);
      })
      .catch((cause) => {
        if (isCurrent()) setError(getErrorMessage(cause));
      })
      .finally(() => {
        if (isCurrent()) setLoading(false);
      });
  }
  useEffect(() => {
    let current = true;
    void load(() => current);
    return () => {
      current = false;
    };
  }, []);

  function save() {
    if (!settings) return;
    const fixed = typeof settings.download.concurrency === "object";
    const limited = typeof settings.download.speed_limit === "object";
    const count = Number(concurrency);
    const rate = Number(speed);
    if (fixed && (!Number.isInteger(count) || count < 1 || count > 256)) {
      setError("固定并发必须为 1 到 256 的整数。");
      return;
    }
    if (limited && (!Number.isSafeInteger(rate) || rate < 1)) {
      setError("限速必须为大于 0 的安全整数（字节/秒）。");
      return;
    }
    const next: LauncherSettings = {
      ...settings,
      download: {
        ...settings.download,
        concurrency: fixed
          ? { fixed: { level: count } }
          : settings.download.concurrency,
        speed_limit: limited
          ? { bytes_per_second: { bytes_per_second: rate } }
          : "unlimited",
      },
    };
    setSaving(true);
    setError("");
    setNotice("");
    void nativeInstances
      .setLauncherSettings({ settings: next })
      .then((state) => {
        apply(state.settings);
        setNotice("设置已保存。新的下载任务会使用这些偏好。");
      })
      .catch((cause) => setError(getErrorMessage(cause)))
      .finally(() => setSaving(false));
  }

  return (
    <form
      className="native-settings-section"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <div>
        <h2>游戏下载</h2>
        <p>选择下载来源、速度和安装目录。更改会应用到之后的任务。</p>
      </div>
      <div className="form-stack">
        {loading && <p role="status">正在读取设置…</p>}
        {!loading && !settings && (
          <button type="button" className="button" onClick={() => void load()}>
            重新读取设置
          </button>
        )}
        {settings && (
          <>
            {(
              [
                ["file_downloads", "文件下载来源"],
                ["version_list", "版本列表来源"],
              ] as const
            ).map(([key, label]) => (
              <label className="field" key={key}>
                {label}
                <select
                  disabled={saving}
                  value={settings.sources[key]}
                  onChange={(event) =>
                    setSettings({
                      ...settings,
                      sources: {
                        ...settings.sources,
                        [key]: event.target.value as SourcePreference,
                      },
                    })
                  }
                >
                  {SOURCE_OPTIONS.map((item) => (
                    <option key={item.value} value={item.value}>
                      {item.label}
                    </option>
                  ))}
                </select>
              </label>
            ))}
            <label className="field">
              下载并发
              <select
                aria-label="下载并发"
                disabled={saving}
                value={
                  typeof settings.download.concurrency === "object"
                    ? "fixed"
                    : settings.download.concurrency
                }
                onChange={(event) =>
                  setSettings({
                    ...settings,
                    download: {
                      ...settings.download,
                      concurrency:
                        event.target.value === "fixed"
                          ? { fixed: { level: 8 } }
                          : (event.target.value as "auto" | "guarded"),
                    },
                  })
                }
              >
                <option value="guarded">守护</option>
                <option value="auto">自动</option>
                <option value="fixed">固定</option>
              </select>
            </label>
            <Reveal open={typeof settings.download.concurrency === "object"}>
              <div className="field">
                <span>固定并发数</span>
                <NumericSlider
                  label="固定并发数"
                  min={1}
                  max={256}
                  value={concurrency}
                  disabled={
                    saving || typeof settings.download.concurrency !== "object"
                  }
                  onChange={setConcurrency}
                />
              </div>
            </Reveal>
            <label className="field">
              任务总限速
              <select
                aria-label="任务总限速"
                disabled={saving}
                value={
                  typeof settings.download.speed_limit === "object"
                    ? "limited"
                    : "unlimited"
                }
                onChange={(event) =>
                  setSettings({
                    ...settings,
                    download: {
                      ...settings.download,
                      speed_limit:
                        event.target.value === "limited"
                          ? { bytes_per_second: { bytes_per_second: 10485760 } }
                          : "unlimited",
                    },
                  })
                }
              >
                <option value="unlimited">不限速</option>
                <option value="limited">设置限速</option>
              </select>
            </label>
            <Reveal open={typeof settings.download.speed_limit === "object"}>
              <div className="field">
                <span>任务总限速</span>
                <div className="download-speed-controls">
                  <select
                    aria-label="常用限速"
                    disabled={
                      saving ||
                      typeof settings.download.speed_limit !== "object"
                    }
                    value={
                      [1, 5, 10, 20, 50, 100].some(
                        (rate) => String(rate * 1048576) === speed,
                      )
                        ? speed
                        : ""
                    }
                    onChange={(event) => {
                      if (event.target.value) setSpeed(event.target.value);
                    }}
                  >
                    <option value="" disabled>
                      自定义
                    </option>
                    {[1, 5, 10, 20, 50, 100].map((rate) => (
                      <option key={rate} value={rate * 1048576}>
                        {rate} MiB/s
                      </option>
                    ))}
                  </select>
                  <input
                    aria-label="任务总字节/秒"
                    disabled={
                      saving ||
                      typeof settings.download.speed_limit !== "object"
                    }
                    type="number"
                    min={1}
                    required
                    value={speed}
                    onChange={(event) => setSpeed(event.target.value)}
                  />
                  <span>字节/秒</span>
                </div>
              </div>
            </Reveal>
            {(["target_dir", "cache_dir"] as const).map((key) => (
              <PathField
                key={key}
                label={
                  key === "target_dir" ? "独立安装目标目录" : "安装任务缓存目录"
                }
                placeholder="使用默认目录"
                disabled={saving}
                choose={nativeVersions.chooseRoot}
                value={settings.download[key] ?? ""}
                onChange={(path) => {
                  const download = { ...settings.download };
                  if (!path) delete download[key];
                  else download[key] = path;
                  setSettings({ ...settings, download });
                }}
              />
            ))}
            <details className="native-setting-disclosure">
              <summary>展示与辅助选项</summary>
              <div className="form-stack native-disclosure-body">
                <p>这里的偏好可保存，对应功能尚未启用。</p>
                <label className="field">
                  Mod 名称显示
                  <select
                    disabled={saving}
                    value={settings.display.mod_name_style}
                    onChange={(event) =>
                      setSettings({
                        ...settings,
                        display: {
                          ...settings.display,
                          mod_name_style: event.target
                            .value as LauncherSettings["display"]["mod_name_style"],
                        },
                      })
                    }
                  >
                    <option value="file_then_translated">文件名优先</option>
                    <option value="translated_then_file">译名优先</option>
                  </select>
                </label>
                <label>
                  <input
                    type="checkbox"
                    disabled={saving}
                    checked={settings.display.hide_quilt_mods}
                    onChange={(event) =>
                      setSettings({
                        ...settings,
                        display: {
                          ...settings.display,
                          hide_quilt_mods: event.target.checked,
                        },
                      })
                    }
                  />{" "}
                  隐藏 Quilt 展示
                </label>
                {(["release", "snapshot"] as const).map((key) => (
                  <label key={key}>
                    <input
                      type="checkbox"
                      disabled={saving}
                      checked={settings.auxiliary.game_update_prompts[key]}
                      onChange={(event) =>
                        setSettings({
                          ...settings,
                          auxiliary: {
                            ...settings.auxiliary,
                            game_update_prompts: {
                              ...settings.auxiliary.game_update_prompts,
                              [key]: event.target.checked,
                            },
                          },
                        })
                      }
                    />{" "}
                    提示游戏{key === "release" ? "正式版" : "测试版"}更新
                  </label>
                ))}
                <label>
                  <input
                    type="checkbox"
                    disabled={saving}
                    checked={settings.auxiliary.chinese_for_new_instances}
                    onChange={(event) =>
                      setSettings({
                        ...settings,
                        auxiliary: {
                          ...settings.auxiliary,
                          chinese_for_new_instances: event.target.checked,
                        },
                      })
                    }
                  />{" "}
                  新实例首次配置中文
                </label>
                <label className="field">
                  启动器更新提示
                  <select
                    disabled={saving}
                    value={settings.auxiliary.launcher_update}
                    onChange={(event) =>
                      setSettings({
                        ...settings,
                        auxiliary: {
                          ...settings.auxiliary,
                          launcher_update: event.target.value as
                            "off" | "notify",
                        },
                      })
                    }
                  >
                    <option value="off">关闭</option>
                    <option value="notify">提示</option>
                  </select>
                </label>
                <label className="field">
                  公告
                  <select
                    disabled={saving}
                    value={settings.auxiliary.announcements}
                    onChange={(event) =>
                      setSettings({
                        ...settings,
                        auxiliary: {
                          ...settings.auxiliary,
                          announcements: event.target.value as
                            "off" | "unread_only" | "all",
                        },
                      })
                    }
                  >
                    <option value="off">关闭</option>
                    <option value="unread_only">仅未读</option>
                    <option value="all">全部</option>
                  </select>
                </label>
              </div>
            </details>
            <button
              className="button button-primary native-save"
              disabled={saving}
            >
              {saving ? "正在保存…" : "保存偏好"}
            </button>
          </>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {notice && (
          <p className="inline-success" role="status">
            {notice}
          </p>
        )}
      </div>
    </form>
  );
}
