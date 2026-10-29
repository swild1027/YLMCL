import { useEffect, useState } from "react";
import {
  Check,
  CircleAlert,
  Cpu,
  Download,
  FolderPlus,
  Info,
  Monitor,
  Moon,
  RotateCcw,
  ScanLine,
  Sun,
  X,
} from "lucide-react";
import { DEFAULT_SETTINGS, getErrorMessage } from "../lib/gateway";
import { useLauncher } from "../lib/store";
import type { Settings as LauncherSettings } from "../lib/types";
import "./secondary.css";

const tabs = [
  ["general", "基础设置", Monitor],
  ["game", "游戏设置", Cpu],
  ["downloads", "下载设置", Download],
  ["about", "关于", Info],
] as const;
type SettingsTab = (typeof tabs)[number][0];
const biomes = [
  { id: "forest", name: "森林", description: "树影之间，安静出发" },
  { id: "cherry", name: "樱花", description: "把春日留在每次启动" },
  { id: "desert", name: "沙丘", description: "暖沙与落日，一路向远方" },
  { id: "snow", name: "雪原", description: "清冷天光，纯粹而轻盈" },
  { id: "nether", name: "下界", description: "熔岩微光，冒险正当时" },
  { id: "end", name: "末地", description: "穿过紫色静谧，抵达未知" },
] as const;

export default function Settings({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const { settings, saveSettings, mode } = useLauncher();
  const [tab, setTab] = useState<SettingsTab>("general");
  const [draft, setDraft] = useState<LauncherSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [apiKeyFeedback, setApiKeyFeedback] = useState("");
  const [additionalDirectories, setAdditionalDirectories] = useState<string[]>(
    [],
  );
  const [directoryInput, setDirectoryInput] = useState("");
  const [directoryError, setDirectoryError] = useState("");
  const [scannedDirectories, setScannedDirectories] = useState<string[]>([]);
  const advanced = {
    autoMemory: false,
    jvmArguments: "",
    downloadLimitMbps: 0,
    proxyUrl: "",
    ...draft.advanced,
  };
  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);
  useEffect(() => {
    setDraft(settings);
  }, [settings]);
  function patch<K extends keyof LauncherSettings>(
    key: K,
    value: LauncherSettings[K],
  ) {
    setDraft((current) => ({ ...current, [key]: value }));
    setError("");
  }
  function patchAdvanced<K extends keyof typeof advanced>(
    key: K,
    value: (typeof advanced)[K],
  ) {
    patch("advanced", { ...advanced, [key]: value });
  }
  function addDirectory() {
    const path = directoryInput.trim();
    const normalize = (value: string) =>
      value.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
    if (!path) {
      setDirectoryError("请填写附加游戏目录。");
      return;
    }
    if (additionalDirectories.length >= 8) {
      setDirectoryError("本页最多添加 8 个附加目录。");
      return;
    }
    if (
      normalize(path) === normalize(draft.gameDirectory) ||
      additionalDirectories.some(
        (value) => normalize(value) === normalize(path),
      )
    ) {
      setDirectoryError("这个目录已经在列表中。");
      return;
    }
    setAdditionalDirectories((current) => [...current, path]);
    setDirectoryInput("");
    setDirectoryError("");
    notify("已添加到本页示例目录");
  }
  function scanDirectory(path: string) {
    setScannedDirectories((current) =>
      current.includes(path) ? current : [...current, path],
    );
    notify("模拟扫描完成，未访问磁盘或导入实际实例");
  }

  async function save() {
    if (!draft.gameDirectory.trim()) {
      setError("请填写游戏数据目录。");
      setTab("game");
      return;
    }
    if (advanced.proxyUrl.trim()) {
      try {
        const proxy = new URL(advanced.proxyUrl);
        if (
          !["http:", "https:", "socks5:"].includes(proxy.protocol) ||
          proxy.username ||
          proxy.password
        )
          throw new Error();
      } catch {
        setError(
          "代理地址需以 http://、https:// 或 socks5:// 开头，请勿在地址中填写账号与密码。",
        );
        setTab("downloads");
        return;
      }
    }
    if (
      !Number.isFinite(advanced.downloadLimitMbps) ||
      advanced.downloadLimitMbps < 0 ||
      advanced.downloadLimitMbps > 10000
    ) {
      setError("下载限速需为 0–10000 MB/s。");
      setTab("downloads");
      return;
    }
    setSaving(true);
    setError("");
    try {
      await saveSettings(draft);
      notify("设置已保存");
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section
      className="secondary-page settings-page"
      aria-labelledby="settings-title"
    >
      <header className="page-header secondary-header">
        <div>
          <p className="eyebrow">按你的习惯</p>
          <h1 id="settings-title">启动器设置</h1>
          <p className="secondary-intro">让每一次启动，都恰到好处。</p>
        </div>
        <span className="secondary-counter">
          YLMCL <span className="version-number">0.1.0</span>
        </span>
      </header>
      <div className="settings-layout">
        <nav className="settings-nav" aria-label="设置分类">
          {tabs.map(([value, label, Icon]) => (
            <button
              key={value}
              aria-current={tab === value ? "page" : undefined}
              className={tab === value ? "active" : ""}
              onClick={() => setTab(value)}
            >
              <Icon size={16} aria-hidden="true" />
              {label}
              {dirty && value === tab && (
                <span className="unsaved-dot" aria-label="存在未保存的修改" />
              )}
            </button>
          ))}
        </nav>
        <div className="settings-content">
          {tab === "general" && (
            <div className="settings-group">
              <h2>外观与交互</h2>
              <p className="settings-group-description">
                安静的界面，熟悉的桌面体验。
              </p>
              <div className="setting-block">
                <h3 id="theme-label">显示模式</h3>
                <p>选择明暗外观，保存后生效。</p>
                <div
                  className="theme-options"
                  role="group"
                  aria-labelledby="theme-label"
                >
                  {(
                    [
                      ["dark", "深色", Moon],
                      ["light", "浅色", Sun],
                      ["system", "跟随系统", Monitor],
                    ] as const
                  ).map(([value, label, Icon]) => (
                    <button
                      type="button"
                      key={value}
                      className={`theme-option ${draft.theme === value ? "selected" : ""}`}
                      aria-pressed={draft.theme === value}
                      onClick={() => patch("theme", value)}
                    >
                      <span
                        className={`theme-preview preview-${value}`}
                        aria-hidden="true"
                      >
                        <i />
                        <i />
                        <i />
                      </span>
                      <span>
                        <Icon size={15} aria-hidden="true" />
                        {label}
                        {draft.theme === value && (
                          <Check size={14} aria-hidden="true" />
                        )}
                      </span>
                    </button>
                  ))}
                </div>
              </div>
              <div className="setting-block biome-setting">
                <h3 id="biome-theme-label">生物群系主题</h3>
                <p id="biome-theme-help">
                  让界面带上世界的颜色。选择后点击「保存设置」应用。
                </p>
                <div
                  className="biome-options"
                  role="group"
                  aria-labelledby="biome-theme-label"
                  aria-describedby="biome-theme-help"
                >
                  {biomes.map((biome) => {
                    const selected = (draft.biome ?? "forest") === biome.id;
                    return (
                      <button
                        type="button"
                        key={biome.id}
                        className={`biome-option ${selected ? "selected" : ""}`}
                        aria-pressed={selected}
                        onClick={() => patch("biome", biome.id)}
                      >
                        <span
                          className={`biome-theme-preview biome-preview-${biome.id}`}
                          aria-hidden="true"
                        >
                          <i className="biome-horizon" />
                          <i className="biome-ground" />
                          <i className="biome-landmark" />
                          <i className="biome-light" />
                        </span>
                        <span className="biome-option-caption">
                          <span className="biome-option-name">
                            {biome.name}
                            {selected && <Check size={14} aria-hidden="true" />}
                          </span>
                          <span className="biome-option-description">
                            {biome.description}
                          </span>
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
              <div className="setting-row">
                <div>
                  <label htmlFor="reduce-motion">减少动态效果</label>
                  <p>关闭非必要过渡，让交互更直接。</p>
                </div>
                <button
                  id="reduce-motion"
                  className={`setting-switch ${draft.reduceMotion ? "on" : ""}`}
                  role="switch"
                  aria-checked={draft.reduceMotion}
                  aria-label="减少动态效果"
                  onClick={() => patch("reduceMotion", !draft.reduceMotion)}
                >
                  <span />
                </button>
              </div>
              <div className="setting-row">
                <div>
                  <label htmlFor="close-behavior">关闭主窗口时</label>
                  <p>可从任务栏重新打开最小化的窗口。</p>
                </div>
                <select
                  id="close-behavior"
                  className="field setting-select"
                  value={draft.closeBehavior}
                  onChange={(event) =>
                    patch(
                      "closeBehavior",
                      event.target.value as LauncherSettings["closeBehavior"],
                    )
                  }
                >
                  <option value="minimize">最小化到任务栏</option>
                  <option value="exit">退出启动器</option>
                </select>
              </div>
            </div>
          )}

          {tab === "game" && (
            <div className="settings-group">
              <h2>游戏运行环境</h2>
              <p className="settings-group-description">
                以下是新建实例使用的默认值，已有实例可单独配置。
              </p>
              <div className="setting-row">
                <div>
                  <label htmlFor="auto-memory">自动分配内存</label>
                  <p>按游戏版本与系统可用内存选择合适的上限。</p>
                </div>
                <button
                  id="auto-memory"
                  className={`setting-switch ${advanced.autoMemory ? "on" : ""}`}
                  role="switch"
                  aria-checked={advanced.autoMemory}
                  aria-label="自动分配内存"
                  onClick={() =>
                    patchAdvanced("autoMemory", !advanced.autoMemory)
                  }
                >
                  <span />
                </button>
              </div>
              <div
                className={`setting-block memory-setting ${advanced.autoMemory ? "setting-disabled" : ""}`}
              >
                <div className="setting-block-heading">
                  <label htmlFor="memory-limit">最大内存</label>
                  <strong>
                    {advanced.autoMemory
                      ? "自动"
                      : (draft.memoryMb / 1024).toFixed(
                          draft.memoryMb % 1024 ? 2 : 0,
                        )}
                    {!advanced.autoMemory && <span> GB</span>}
                  </strong>
                </div>
                <p>为游戏预留足够内存，也为系统留一点余地。</p>
                <input
                  id="memory-limit"
                  type="range"
                  min={1024}
                  max={16384}
                  step={256}
                  value={draft.memoryMb}
                  disabled={advanced.autoMemory}
                  onChange={(event) =>
                    patch("memoryMb", Number(event.target.value))
                  }
                  aria-valuetext={`${draft.memoryMb} MB`}
                />
                <div className="range-labels">
                  <span>1 GB</span>
                  <span>16 GB</span>
                </div>
              </div>
              <div className="setting-block">
                <label htmlFor="java-path">Java 路径</label>
                <p id="java-help">
                  留空以自动检测。不同游戏版本可能需要不同的 Java。
                </p>
                <input
                  className="field path-input"
                  id="java-path"
                  aria-describedby="java-help"
                  placeholder="自动检测 Java"
                  value={draft.javaPath}
                  onChange={(event) => patch("javaPath", event.target.value)}
                  spellCheck={false}
                />
              </div>
              <div className="setting-block">
                <label htmlFor="jvm-arguments">JVM 参数</label>
                <p id="jvm-help">
                  额外的运行参数。留空使用默认值，内存参数由上方设置管理。
                </p>
                <textarea
                  className="field path-input arguments-input"
                  id="jvm-arguments"
                  aria-describedby="jvm-help"
                  placeholder="例如：-XX:+UseG1GC"
                  value={advanced.jvmArguments}
                  onChange={(event) =>
                    patchAdvanced("jvmArguments", event.target.value)
                  }
                  spellCheck={false}
                  rows={3}
                />
              </div>
              <div className="setting-block">
                <label htmlFor="game-directory">游戏数据目录</label>
                <p id="game-directory-help">
                  Rust 版使用独立数据目录，避免与其他版本混用。
                </p>
                <input
                  className="field path-input"
                  id="game-directory"
                  aria-describedby="game-directory-help"
                  value={draft.gameDirectory}
                  onChange={(event) =>
                    patch("gameDirectory", event.target.value)
                  }
                  spellCheck={false}
                />
              </div>
              <div className="setting-block additional-directory-setting">
                <div className="setting-block-heading">
                  <label htmlFor="additional-game-directory">
                    附加游戏目录
                  </label>
                  <span className="directory-count">
                    {additionalDirectories.length} / 8
                  </span>
                </div>
                <p id="additional-directory-help">
                  本页示例：可添加、移除与模拟扫描。不会访问磁盘，离开设置页后清除，不随设置保存。
                </p>
                <div className="additional-directory-input">
                  <input
                    className="field path-input"
                    id="additional-game-directory"
                    aria-describedby="additional-directory-help"
                    aria-invalid={!!directoryError}
                    maxLength={1024}
                    placeholder="例如：D:/Minecraft/games"
                    value={directoryInput}
                    onChange={(event) => {
                      setDirectoryInput(event.target.value);
                      setDirectoryError("");
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        addDirectory();
                      }
                    }}
                    spellCheck={false}
                  />
                  <button
                    type="button"
                    className="button"
                    disabled={
                      !directoryInput.trim() ||
                      additionalDirectories.length >= 8
                    }
                    onClick={addDirectory}
                  >
                    <FolderPlus size={15} aria-hidden="true" />
                    添加目录
                  </button>
                </div>
                {directoryError && (
                  <p className="inline-error" role="alert">
                    {directoryError}
                  </p>
                )}
                {additionalDirectories.length ? (
                  <ul
                    className="additional-directory-list"
                    aria-label="附加游戏目录"
                  >
                    {additionalDirectories.map((path) => (
                      <li key={path}>
                        <div>
                          <span className="directory-path" title={path}>
                            {path}
                          </span>
                          <span className="directory-status">
                            {scannedDirectories.includes(path)
                              ? "模拟扫描完成"
                              : "等待模拟扫描"}
                          </span>
                        </div>
                        <button
                          type="button"
                          className="button directory-scan"
                          onClick={() => scanDirectory(path)}
                          aria-label={`模拟扫描目录 ${path}`}
                        >
                          <ScanLine size={14} aria-hidden="true" />
                          模拟扫描
                        </button>
                        <button
                          type="button"
                          className="icon-button"
                          aria-label={`移除目录 ${path}`}
                          onClick={() => {
                            setAdditionalDirectories((current) =>
                              current.filter((value) => value !== path),
                            );
                            setScannedDirectories((current) =>
                              current.filter((value) => value !== path),
                            );
                            setDirectoryError("");
                          }}
                        >
                          <X size={15} aria-hidden="true" />
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <div className="additional-directory-empty">
                    还没有附加目录，可添加其他游戏文件夹来预览扫描流程。
                  </div>
                )}
              </div>
              {mode === "preview" && (
                <p className="settings-info">
                  <Info size={15} aria-hidden="true" />
                  运行参数只用于前端模拟，当前不修改本地游戏文件。
                </p>
              )}
            </div>
          )}

          {tab === "downloads" && (
            <div className="settings-group">
              <h2>下载与网络</h2>
              <p className="settings-group-description">
                可靠地把每一个文件，放在正确的位置。
              </p>
              <div className="setting-row">
                <div>
                  <label htmlFor="download-source">下载源</label>
                  <p>自动模式优先官方源，必要时使用镜像。</p>
                </div>
                <select
                  className="field setting-select"
                  id="download-source"
                  value={draft.downloadSource}
                  onChange={(event) =>
                    patch(
                      "downloadSource",
                      event.target.value as LauncherSettings["downloadSource"],
                    )
                  }
                >
                  <option value="auto">自动选择</option>
                  <option value="official">官方源</option>
                  <option value="bmclapi">BMCLAPI 镜像</option>
                </select>
              </div>
              <div className="setting-row">
                <div>
                  <label htmlFor="download-concurrency">并发策略</label>
                  <p>护栏模式从 128 起步，遇到异常自动降低并发。</p>
                </div>
                <select
                  className="field setting-select"
                  id="download-concurrency"
                  value={draft.concurrency}
                  onChange={(event) =>
                    patch(
                      "concurrency",
                      event.target.value as LauncherSettings["concurrency"],
                    )
                  }
                >
                  <option value="guarded">护栏模式 · 推荐</option>
                  <option value="64">固定 64</option>
                  <option value="128">固定 128</option>
                  <option value="auto">自适应 · 实验性</option>
                </select>
              </div>
              <div className="setting-row">
                <div>
                  <label htmlFor="download-limit">下载限速</label>
                  <p>单位 MB/s，设为 0 时不限速。</p>
                </div>
                <input
                  className="field setting-select numeric-input"
                  id="download-limit"
                  type="number"
                  min="0"
                  max="10000"
                  step="0.5"
                  value={advanced.downloadLimitMbps}
                  onChange={(event) =>
                    patchAdvanced(
                      "downloadLimitMbps",
                      Number(event.target.value),
                    )
                  }
                />
              </div>
              <div className="setting-block">
                <label htmlFor="proxy-url">网络代理</label>
                <p id="proxy-help">
                  留空表示直连。支持 HTTP、HTTPS 与 SOCKS5 代理。
                </p>
                <input
                  className="field path-input"
                  id="proxy-url"
                  aria-describedby="proxy-help"
                  placeholder="http://127.0.0.1:7890"
                  value={advanced.proxyUrl}
                  onChange={(event) =>
                    patchAdvanced("proxyUrl", event.target.value)
                  }
                  spellCheck={false}
                />
              </div>
              <div className="setting-block">
                <label htmlFor="curseforge-key">CurseForge API Key</label>
                <p id="cf-help">
                  仅在当前页面内存中保留，离开页面即清除，不随设置保存。
                </p>
                <div className="secret-input-row">
                  <input
                    className="field path-input"
                    id="curseforge-key"
                    type="password"
                    aria-describedby="cf-help"
                    autoComplete="off"
                    placeholder="输入 API Key"
                    value={apiKey}
                    onChange={(event) => {
                      setApiKey(event.target.value);
                      setApiKeyFeedback("");
                    }}
                  />
                  <button
                    className="button"
                    disabled={!apiKey.trim()}
                    onClick={() =>
                      setApiKeyFeedback(
                        apiKey.trim().length < 16
                          ? "示例校验：密钥长度不足，请检查输入。"
                          : "模拟校验完成。当前未向 CurseForge 发送请求。",
                      )
                    }
                  >
                    模拟校验
                  </button>
                  {apiKey && (
                    <button
                      className="button"
                      onClick={() => {
                        setApiKey("");
                        setApiKeyFeedback("密钥已从页面内存清除。");
                      }}
                    >
                      清除
                    </button>
                  )}
                </div>
                {apiKeyFeedback && (
                  <p className="api-key-feedback" role="status">
                    {apiKeyFeedback}
                  </p>
                )}
              </div>
              <div className="settings-download-note">
                <Check size={17} aria-hidden="true" />
                <div>
                  <strong>完整性校验始终开启</strong>
                  <p>下载内核校验文件后再写入，支持断点续传与失败重试。</p>
                </div>
              </div>
              {mode === "preview" && (
                <p className="settings-info">
                  <Info size={15} aria-hidden="true" />
                  下载偏好仅供前端模拟，当前不会应用到实际网络连接。
                </p>
              )}
            </div>
          )}

          {tab === "about" && (
            <div className="settings-group about-group">
              <h2>关于 YLMCL</h2>
              <p className="settings-group-description">
                从一个方块，走向无限可能。
              </p>
              <div className="about-product">
                <div className="about-mark" aria-hidden="true">
                  <i />
                  <i />
                  <i />
                </div>
                <div>
                  <h3>YLMCL</h3>
                  <p>Minecraft Launcher</p>
                </div>
              </div>
              <dl className="about-details">
                <div>
                  <dt>桌面前端版本</dt>
                  <dd>0.1.0</dd>
                </div>
                <div>
                  <dt>运行模式</dt>
                  <dd>{mode === "preview" ? "交互预览" : "本地服务"}</dd>
                </div>
                <div>
                  <dt>界面技术</dt>
                  <dd>Tauri · React · TypeScript</dd>
                </div>
                <div>
                  <dt>下载内核</dt>
                  <dd>Rust</dd>
                </div>
              </dl>
              <p className="about-description">
                为轻快、专注的游戏体验而构建。页面按需载入，长列表按可见区域渲染；没有持续运行的背景特效。
              </p>
              <p className="about-disclaimer">
                非 Minecraft 官方产品，未经 Mojang 或 Microsoft
                批准，亦不与其关联。
              </p>
            </div>
          )}

          {error && (
            <p className="inline-error" role="alert">
              <CircleAlert size={16} aria-hidden="true" />
              {error}
            </p>
          )}
          {tab !== "about" && (
            <footer className="settings-savebar">
              <button
                className="button settings-reset"
                disabled={saving}
                onClick={() => {
                  setDraft({ ...DEFAULT_SETTINGS });
                  setError("");
                  notify("已载入默认设置，保存后生效");
                }}
              >
                <RotateCcw size={14} aria-hidden="true" />
                恢复默认
              </button>
              <div>
                <span className="settings-save-state" aria-live="polite">
                  {dirty ? "有尚未保存的更改" : "所有设置已保存"}
                </span>
                {dirty && (
                  <button
                    className="button"
                    disabled={saving}
                    onClick={() => {
                      setDraft(settings);
                      setError("");
                    }}
                  >
                    撤销
                  </button>
                )}
                <button
                  className="button button-primary"
                  disabled={!dirty || saving}
                  onClick={() => void save()}
                >
                  {saving ? "正在保存…" : "保存设置"}
                </button>
              </div>
            </footer>
          )}
        </div>
      </div>
    </section>
  );
}
