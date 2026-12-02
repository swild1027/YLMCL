import type { GameWindow, LaunchJava } from "../lib/nativeVersionsGateway";
import { actionHint } from "../lib/actionHints";
import { nativeVersions } from "../lib/nativeVersionsGateway";
import { describeJava, describeWindow } from "../lib/launchDefaults";
import JavaPathField from "./JavaPathField";
import "./launch-preferences.css";

export function JavaPolicyField({
  value,
  onChange,
  instance,
  inherited,
}: {
  value?: LaunchJava;
  onChange: (value?: LaunchJava) => void;
  instance?: boolean;
  inherited?: LaunchJava;
}) {
  const kind = value?.kind ?? "auto";
  return (
    <div className="launch-field-stack">
      <label className="launch-control">
        <span>Java 选择方式</span>
        <select
          value={kind}
          {...actionHint(instance
            ? "想沿用以后改动的默认设置，选「跟随启动器」。只有这个整合包需要另一套 Java 时，再为它单独指定。"
            : "通常让启动器按 Minecraft 的版本来选。整合包明确要求某个 Java 版本或路径时，再手动指定。")}
          onChange={(event) => {
            const mode = event.target.value;
            if (mode === "range") onChange({ kind: "range", min: 17, max: 21 });
            else if (mode === "path") onChange({ kind: "path", path: "" });
            else if (mode === "bundled" || mode === "game_default")
              onChange({ kind: mode });
            else onChange(undefined);
          }}
        >
          <option value="auto">
            {instance
              ? "跟随启动器" +
                (inherited ? " · " + describeJava(inherited) : "")
              : "按游戏要求自动匹配"}
          </option>
          {instance && <option value="game_default">仅此实例自动匹配</option>}
          <option value="range">限定 Java 主版本范围</option>
          {instance && <option value="bundled">使用版本文件夹里的 Java</option>}
          <option value="path">使用指定的可执行文件</option>
        </select>
      </label>
      {value?.kind === "range" && (
        <div className="launch-number-pair">
          <label>
            最低主版本
            <input
              type="number"
              min={1}
              max={255}
              required
              value={value.min || ""}
              onChange={(e) =>
                onChange({ ...value, min: Number(e.target.value) })
              }
            />
          </label>
          <label>
            最高主版本
            <input
              type="number"
              min={value.min || 1}
              max={255}
              required
              value={value.max || ""}
              onChange={(e) =>
                onChange({ ...value, max: Number(e.target.value) })
              }
            />
          </label>
          <small>只选择同时满足游戏要求和此范围的 Java。</small>
        </div>
      )}
      {kind === "bundled" && (
        <p className="launch-help">
          从此版本文件夹的 runtime/bin 读取 Java；找不到时不换用系统 Java。
        </p>
      )}
      {value?.kind === "path" && (
        <JavaPathField
          label="游戏 Java"
          required
          value={value.path}
          choose={nativeVersions.chooseJava}
          onChange={(path) =>
            onChange(path ? { kind: "path", path } : undefined)
          }
        />
      )}
    </div>
  );
}

export function WindowPolicyField({
  value,
  onChange,
  instance,
  inherited,
}: {
  value?: GameWindow;
  onChange: (v?: GameWindow) => void;
  instance?: boolean;
  inherited?: GameWindow;
}) {
  return (
    <div className="launch-field-stack">
      <label className="launch-control">
        <span>游戏窗口模式</span>
        <select
          value={value?.mode ?? (instance ? "inherit" : "default")}
          onChange={(e) => {
            const mode = e.target.value;
            if (mode === "sized") onChange({ mode, width: 1280, height: 720 });
            else if (
              mode === "default" ||
              mode === "launcher_size" ||
              mode === "fullscreen" ||
              mode === "maximized"
            )
              onChange({ mode });
            else onChange(undefined);
          }}
        >
          {instance && (
            <option value="inherit">
              跟随启动器{inherited && " · " + describeWindow(inherited)}
            </option>
          )}
          <option value="default">默认窗口</option>
          <option value="launcher_size">跟随启动器当前尺寸</option>
          <option value="sized">指定宽度和高度</option>
          <option value="fullscreen">全屏</option>
          <option value="maximized">最大化（Windows）</option>
        </select>
      </label>
      {value?.mode === "launcher_size" && (
        <small className="launch-help">
          采用启动时桌面窗口的实际像素尺寸；没有桌面窗口时使用游戏默认尺寸。
        </small>
      )}
      {value?.mode === "sized" && (
        <div className="launch-number-pair">
          {(["width", "height"] as const).map((key) => (
            <label key={key}>
              {key === "width" ? "宽度（像素）" : "高度（像素）"}
              <input
                type="number"
                min={key === "width" ? 320 : 240}
                max={16384}
                value={value[key] || ""}
                required
                onChange={(e) =>
                  onChange({ ...value, [key]: Number(e.target.value) })
                }
              />
            </label>
          ))}
        </div>
      )}
    </div>
  );
}
