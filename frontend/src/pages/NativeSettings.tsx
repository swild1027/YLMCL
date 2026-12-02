import { actionHint } from "../lib/actionHints";
import { launchHints } from "../lib/launchHints";
import GameDefaultsPage from "../components/GameDefaultsPage";
import Personalization from "../components/Personalization";
import {paths,type Locations} from "../lib/preferenceTransfer";
import {LibraryPreferences,Maintenance} from "../components/WorkbenchMaintenance";
import AppearanceSettings from "../components/AppearanceSettings";
import NumericSlider from "../components/NumericSlider";
import PathField from "../components/PathField";
import Reveal from "../components/Reveal";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import type { LauncherAppearance } from "../lib/launcherAppearance";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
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
import { readLaunchWindowPreference, saveLaunchWindowPreference, type LaunchWindowPreference } from "../lib/launchWindowPreference";
import "./native-product.css";

const sections = [
  ["appearance", "外观"],
  ["defaults", "游戏默认值"],
  ["launch", "启动器窗口"],
  ["isolation", "游戏隔离"],
  ["download", "下载"],
  ["sources", "资源来源"],
  ["maintenance","通知与维护"],
] as const;

export default function NativeSettings({
  appearance,
  onAppearanceChange,
  onRepairReturn,
  section,
}: {
  appearance: LauncherAppearance;
  onAppearanceChange: (appearance: LauncherAppearance) => void;
  onRepairReturn?:()=>void;
  section: string;
}) {
  const current = sections.find(([id]) => id === section)?.[0] ?? "appearance";
  const [transferRevision,refreshTransfer]=useState(0);
  const parent = current==="isolation"?"defaults":current==="sources"?"download":current;
  const container = useRef<HTMLElement>(null);
  const [defaultsVisited, setDefaultsVisited] = useState(current === "defaults");
  const [downloadVisited, setDownloadVisited] = useState(current === "download");
  const store = useNativeInstances();
  const [editedPolicy, setEditedPolicy] = useState<IsolationPolicy | null>(
    null,
  );
  const policy = editedPolicy ?? store.launcherPolicy;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const dirty = editedPolicy !== null && editedPolicy !== store.launcherPolicy;
  useLayoutEffect(() => {
    container.current?.closest(".main-content")?.scrollTo(0, 0);
  }, [current]);
  useEffect(() => {
    if (current === "defaults") setDefaultsVisited(true);
    if (current === "download") setDownloadVisited(true);
  }, [current]);
  return (
    <section className="native-settings" aria-label="启动器设置" ref={container}>
      <header className="native-page-heading">
        <div>
          {onRepairReturn && <button className="text-button" onClick={onRepairReturn}>返回这次诊断</button>}
          <h1>设置</h1>
        </div>
      </header>
      <nav className="settings-section-nav" aria-label="设置分组">
        {sections.filter(([id])=>id!=="sources"&&id!=="isolation").map(([id, label]) => (
          <a key={id}
            href={id === "appearance" ? "#settings" : `#settings?section=${id}`}
            aria-current={id === parent ? "page" : undefined}>
            {label}
            {id === "defaults" && dirty && <span className="status-dot" title="修改未保存" />}
          </a>
        ))}
      </nav>
      {(parent==="defaults"||parent==="download") && <nav className="bench-subnav" aria-label="当前设置栏目">
        {(parent==="defaults" ? [["defaults","运行条件"],["isolation","游戏隔离"]] : [["download","下载偏好"],["sources","社区与凭据"]]).map(([key,label])=><a key={key} aria-current={current===key?"page":undefined} href={"#settings?section="+key}>{label}</a>)}
      </nav>}
      <div hidden={current !== "appearance"}>
        {current==="appearance" && <Personalization/>}
        <AppearanceSettings appearance={appearance} onChange={onAppearanceChange} />
      </div>
      {(defaultsVisited || current === "defaults") && <div hidden={current !== "defaults"}><GameDefaultsPage key={transferRevision} onRepairReturn={onRepairReturn} /></div>}
      {current === "launch" && <LaunchWindowSettings />}
      <form
        className="native-settings-section"
        hidden={current !== "isolation"}
        onSubmit={(event) => {
          event.preventDefault();
          if (busy || !dirty || store.launcherError) return;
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
              {...actionHint(launchHints.isolation)}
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
            disabled={!dirty || busy || Boolean(store.launcherError)}
          >
            {busy ? "正在保存…" : "保存默认策略"}
          </button>
          {store.launcherError && (
            <div className="inline-error" role="alert">
              <p>{store.launcherError}</p>
              <button className="button" type="button" onClick={() => void store.refresh().catch(() => {})}>
                重新读取
              </button>
            </div>
          )}
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {notice && !dirty && (
            <p className="inline-success" role="status">
              {notice}
            </p>
          )}
        </div>
      </form>
      {(downloadVisited || current === "download") && (
        <div hidden={current !== "download"}><DownloadSettings key={transferRevision} /></div>
      )}
      <div hidden={current !== "sources"}>{current==="sources" && <LibraryPreferences/>}<CurseForgeSettings /></div>
      {current==="maintenance" && <Maintenance appearance={appearance} onAppearance={onAppearanceChange} onRestored={()=>{refreshTransfer(v=>v+1);setEditedPolicy(null);void store.refresh().catch(()=>{})}}/>}
    </section>
  );
}

function LaunchWindowSettings() {
  const [value, setValue] = useState(readLaunchWindowPreference);
  const [error, setError] = useState("");
  return (
    <section className="native-settings-section">
      <div>
        <h2>游戏窗口出现后</h2>
        <p>启动期间会保留启动器和启动进度。此选项从下次启动游戏生效。</p>
      </div>
      <div className="form-stack">
        <label className="field">
          启动器窗口
          <select value={value} onChange={(event) => {
            const choice = event.target.value as LaunchWindowPreference;
            try {
              saveLaunchWindowPreference(choice);
              setValue(choice);
              setError("");
            } catch {
              setError("无法保存启动器窗口设置，请重试。");
            }
          }}>
            <option value="close_when_ready">关闭启动器窗口，游戏退出后恢复</option>
            <option value="minimize_when_ready">最小化到任务栏，游戏退出后恢复</option>
            <option value="keep_open">保留启动器窗口</option>
          </select>
        </label>
        {error && <p className="inline-error" role="alert">{error}</p>}
      </div>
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
  const [locations,setLocations]=useState<Locations>();
  useEffect(()=>{let live=true;void paths().then(p=>{if(live)setLocations(p)},()=>{});return()=>{live=false}},[]);
  const [settings, setSettings] = useState<LauncherSettings | null>(null);
  const [saved, setSaved] = useState<LauncherSettings | null>(null);
  const [concurrency, setConcurrency] = useState("8");
  const [speed, setSpeed] = useState("10485760");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  function apply(value: LauncherSettings) {
    setSettings(value);
    setSaved(value);
    setNotice("");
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
  const fixed = settings && typeof settings.download.concurrency === "object";
  const limited = settings && typeof settings.download.speed_limit === "object";
  const dirty = saved && settings && (
    JSON.stringify(saved) !== JSON.stringify(settings) ||
    (fixed && typeof saved.download.concurrency === "object" &&
      String(saved.download.concurrency.fixed.level) !== concurrency) ||
    (limited && typeof saved.download.speed_limit === "object" &&
      String(saved.download.speed_limit.bytes_per_second.bytes_per_second) !== speed)
  );

  function save() {
    if (!settings || saving || !dirty) return;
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
        setNotice("下载设置已保存。");
      })
      .catch((cause) => setError(getErrorMessage(cause)))
      .finally(() => setSaving(false));
  }

  return (
    <form
      className="native-settings-section download-pref-page"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <div>
        <h2>游戏下载</h2>
        <p>
          并发和限速即时应用于共享下载预算。新的任务使用更新后的来源和目录。
        </p>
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
            <fieldset className="download-pref-fields"><legend>下载来源</legend>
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
                  {...actionHint(key === "version_list"
                    ? "决定从哪里读取可安装的游戏版本列表，不改变游戏文件的下载来源。"
                    : "决定安装时从哪里取文件。列表能打开、文件却很慢时，看这一项。")}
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
            </fieldset><fieldset className="download-pref-fields"><legend>带宽与并发</legend>
            <label className="field">
              下载并发
              <select
                aria-label="下载并发"
                {...actionHint("决定同时发起多少个下载请求，不是限速。守护更保守，自动会尝试更高并发；固定则由你指定，并非越高越快。")}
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
                {...actionHint("给下载速度设上限。边下整合包边联机时，可以给游戏和语音留些带宽。")}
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
            </fieldset><fieldset className="download-pref-fields"><legend>文件位置</legend>
            {(["target_dir", "cache_dir"] as const).map((key) => (
              <PathField
                key={key}
                label={
                  key === "target_dir" ? "独立安装目标目录" : "安装任务缓存目录"
                }
                hint={key==="target_dir" ? "只影响未指定目录的新安装；现有实例不会移动。" : "更改后新任务使用这个位置，正在运行的任务保留原位置。"}
                placeholder={key==="cache_dir" && locations ? locations.cache : "由安装目标决定"}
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
            </fieldset>
            <div className="button-group settings-save-row">
              <button className="button button-primary" disabled={saving || !dirty}>
                {saving ? "正在保存…" : "保存偏好"}
              </button>
              {dirty && saved && (
                <button className="button" type="button" disabled={saving} onClick={() => {
                  setError("");
                  apply(saved);
                }}>
                  恢复已保存设置
                </button>
              )}
            </div>
          </>
        )}
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {notice && !dirty && (
          <p className="inline-success" role="status">
            {notice}
          </p>
        )}
      </div>
    </form>
  );
}
