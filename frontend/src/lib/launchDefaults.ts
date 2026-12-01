import { invoke } from "@tauri-apps/api/core";
import type {
  GameWindow,
  LaunchJava,
  VersionOverrides,
} from "./nativeVersionsGateway";

export type LaunchDefaults = Pick<
  VersionOverrides,
  | "memory"
  | "gc"
  | "window_title"
  | "game_arguments"
  | "jvm_arguments"
  | "pre_launch_command"
  | "pre_launch_wait"
> & {
  java: LaunchJava;
  window: GameWindow;
};

export const launchDefaults = {
  read: () => invoke<LaunchDefaults>("get_launch_defaults"),
  save: (defaults: LaunchDefaults, expected: LaunchDefaults) =>
    invoke<void>("save_launch_defaults", { defaults, expected }),
};

export function describeWindow(value?: GameWindow) {
  switch (value?.mode) {
    case "sized":
      return value.width + " × " + value.height;
    case "launcher_size":
      return "跟随启动器尺寸";
    case "fullscreen":
      return "全屏";
    case "maximized":
      return "最大化";
    default:
      return "默认窗口";
  }
}
export function describeJava(value?: LaunchJava) {
  switch (value?.kind) {
    case "path":
      return value.path;
    case "range":
      return "Java " + value.min + "–" + value.max;
    case "bundled":
      return "版本文件夹里的 Java";
    default:
      return "自动匹配";
  }
}
export function describeMemory(value: VersionOverrides["memory"]) {
  if (value === "auto") return "按机器和 Mod 数量";
  const mb = typeof value === "object" && value ? value.fixed.megabytes : 4096;
  return mb % 1024 === 0 ? mb / 1024 + " GiB" : mb + " MiB";
}
