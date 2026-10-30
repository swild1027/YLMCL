import { useState } from "react";
import {
  ArrowDownToLine,
  Check,
  Coffee,
  FolderSearch,
  HardDrive,
  RefreshCw,
} from "lucide-react";
import { getErrorMessage } from "../lib/gateway";
import { gateway } from "../lib/runtimeGateway";
import { useLauncher } from "../lib/store";
import "./tools.css";

interface RuntimeInfo {
  id: string;
  name: string;
  version: string;
  path: string;
  major: number;
}
const majors = [8, 16, 17, 21, 25] as const;
const uses: Record<number, string> = {
  8: "经典版本与旧整合包",
  16: "Minecraft 1.17",
  17: "Minecraft 1.18–1.20.4",
  21: "Minecraft 1.20.5+",
  25: "新版本与现代整合包",
};

const demoRuntimes: RuntimeInfo[] = [
  {
    id: "demo-java-21",
    name: "Temurin 21 · 示例",
    version: "21.0.8",
    major: 21,
    path: "<workspace>-demo\\runtimes\\java-21\\bin\\java.exe",
  },
  {
    id: "demo-java-17",
    name: "Temurin 17 · 示例",
    version: "17.0.16",
    major: 17,
    path: "<workspace>-demo\\runtimes\\java-17\\bin\\java.exe",
  },
  {
    id: "demo-java-8",
    name: "Java 8 · 示例",
    version: "1.8.0_462",
    major: 8,
    path: "<workspace>-demo\\runtimes\\java-8\\bin\\java.exe",
  },
];

export default function Runtime({
  notify,
}: {
  notify: (message: string) => void;
}) {
  const { settings, saveSettings, instances } = useLauncher();
  const [path, setPath] = useState(settings.javaPath);
  const [major, setMajor] = useState<number>(21);
  const [target, setTarget] = useState(instances[0]?.id ?? "");
  const [runtimes, setRuntimes] = useState<RuntimeInfo[]>([]);
  const [scanned, setScanned] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const targetInstance = instances.find((item) => item.id === target);

  async function perform(
    operation: string,
    input: Record<string, unknown> = {},
  ) {
    setBusy(operation);
    setError("");
    try {
      const result = await gateway.runOperation(operation, input);
      if (operation === "scan_java" || operation === "list_java") {
        setRuntimes(demoRuntimes);
        setScanned(true);
      } else if (operation === "add_java") {
        setRuntimes((previous) => [
          ...previous.filter((item) => item.path !== path.trim()),
          {
            id: `manual-${Date.now()}`,
            name: "手动添加 · 示例",
            version: "待真实检测",
            major,
            path: path.trim(),
          },
        ]);
        setScanned(true);
      } else if (operation === "install_java") {
        setRuntimes((previous) => [
          ...previous.filter((item) => item.id !== `demo-java-${major}`),
          {
            id: `demo-java-${major}`,
            name: `Java ${major} · 示例`,
            version: `${major} · 模拟安装`,
            major,
            path: `<workspace>-demo\\runtimes\\java-${major}\\bin\\java.exe`,
          },
        ]);
        setScanned(true);
      }
      notify(result.message);
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  async function savePath(value: string) {
    setBusy("save");
    setError("");
    try {
      await saveSettings({ ...settings, javaPath: value.trim() });
      setPath(value.trim());
      notify(
        value.trim()
          ? "已保存演示 Java 路径偏好，未检测本机文件。"
          : "已将演示设置改为自动匹配 Java。",
      );
    } catch (cause) {
      setError(getErrorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="runtime-page tools-page">
      <header className="page-header">
        <div>
          <p className="eyebrow">运行环境</p>
          <h1>Java 管理</h1>
          <p>为每个世界找到合适的运行环境。</p>
        </div>
        <button
          className="button"
          disabled={busy !== null}
          onClick={() => void perform("scan_java")}
        >
          <RefreshCw size={16} />
          {busy === "scan_java" ? "正在扫描…" : "扫描本机"}
        </button>
      </header>
      <div className="tools-notice">
        <Coffee size={17} />
        <span>演示环境 · 下列运行环境与路径为示例，扫描和安装仅模拟交互。</span>
      </div>
      {error && (
        <div className="tools-error" role="alert">
          <span>{error}</span>
          <button
            className="icon-button"
            aria-label="关闭错误提示"
            onClick={() => setError("")}
          >
            ×
          </button>
        </div>
      )}
      <div className="runtime-columns">
        <section
          className="tools-panel runtime-installed"
          aria-labelledby="installed-java-title"
        >
          <div className="tools-panel-heading">
            <h2 id="installed-java-title">运行环境</h2>
            <span>
              {scanned ? `${runtimes.length} 个示例运行环境` : "等待模拟扫描"}
            </span>
          </div>
          {runtimes.length ? (
            <div className="runtime-list">
              {runtimes.map((runtime) => (
                <div className="runtime-row" key={runtime.id}>
                  <Coffee size={20} />
                  <div>
                    <strong>{runtime.name}</strong>
                    <p>
                      Java {runtime.major} · {runtime.version}
                    </p>
                    <code title={runtime.path}>{runtime.path}</code>
                  </div>
                  <button
                    className="button"
                    disabled={busy !== null}
                    onClick={() => void savePath(runtime.path)}
                  >
                    {settings.javaPath === runtime.path ? (
                      <>
                        <Check size={15} />
                        已选择
                      </>
                    ) : (
                      "设为默认"
                    )}
                  </button>
                </div>
              ))}
            </div>
          ) : (
            <div className="tools-empty">
              <FolderSearch size={32} />
              <h3>预览运行环境管理</h3>
              <p>点击「扫描本机」体验模拟扫描，或手动添加示例路径。</p>
            </div>
          )}
          <div className="tools-field-group">
            <label htmlFor="runtime-path">手动指定路径</label>
            <input
              className="field"
              id="runtime-path"
              value={path}
              onChange={(event) => setPath(event.target.value)}
              placeholder="C:\Program Files\Java\bin\java.exe"
              spellCheck={false}
            />
            <p>留空使用自动匹配。此路径作为偏好保存，可在接入后检测。</p>
            <div className="tools-actions">
              <button
                className="button"
                disabled={busy !== null || !path.trim()}
                onClick={() => void perform("add_java", { path: path.trim() })}
              >
                检测路径
              </button>
              <button
                className="button"
                disabled={busy !== null}
                onClick={() => void savePath(path)}
              >
                保存路径
              </button>
              {settings.javaPath && (
                <button
                  className="button button-quiet"
                  disabled={busy !== null}
                  onClick={() => void savePath("")}
                >
                  自动匹配
                </button>
              )}
            </div>
          </div>
        </section>
        <aside
          className="tools-panel runtime-matching"
          aria-labelledby="java-matching-title"
        >
          <div className="tools-panel-heading">
            <h2 id="java-matching-title">按实例匹配</h2>
          </div>
          <div className="runtime-match-body">
            <HardDrive size={24} />
            <h3>让版本决定 Java</h3>
            <p>
              以游戏版本清单中的 Java 要求为准。实例的独立设置优先于全局偏好。
            </p>
            <label htmlFor="runtime-target">选择实例</label>
            <select
              className="field"
              id="runtime-target"
              value={target}
              onChange={(event) => setTarget(event.target.value)}
            >
              <option value="">选择实例</option>
              {instances.map((instance) => (
                <option key={instance.id} value={instance.id}>
                  {instance.name} · {instance.version}
                </option>
              ))}
            </select>
            {targetInstance && (
              <p className="runtime-match-meta">
                {targetInstance.version} · {targetInstance.loader}
                <br />
                {targetInstance.javaPath || "跟随全局 Java 设置"}
              </p>
            )}
            <button
              className="button"
              disabled={busy !== null || !target}
              onClick={() => void perform("list_java", { instanceId: target })}
            >
              查找兼容环境
            </button>
          </div>
        </aside>
      </div>
      <section className="tools-panel" aria-labelledby="java-install-title">
        <div className="tools-panel-heading">
          <div>
            <h2 id="java-install-title">安装运行环境</h2>
            <p>选择版本体验安装流程，演示不会下载文件。</p>
          </div>
        </div>
        <div
          className="java-version-options"
          role="radiogroup"
          aria-label="Java 主版本"
        >
          {majors.map((value) => (
            <label
              className={`java-version-option${major === value ? " selected" : ""}`}
              key={value}
            >
              <input
                type="radio"
                name="java-major"
                checked={major === value}
                onChange={() => setMajor(value)}
              />
              <strong>Java {value}</strong>
              <span>{uses[value]}</span>
            </label>
          ))}
        </div>
        <div className="tools-panel-footer">
          <span>仅模拟添加运行环境，不修改系统 Java。</span>
          <button
            className="button"
            disabled={busy !== null}
            onClick={() => void perform("install_java", { major })}
          >
            <ArrowDownToLine size={16} />
            {busy === "install_java" ? "正在模拟…" : `模拟安装 Java ${major}`}
          </button>
        </div>
      </section>
    </div>
  );
}
