import { invoke } from "@tauri-apps/api/core";
import {
  getWorkspace,
  parseWorkspace,
  type Workspace,
} from "./personalWorkspace";
import { biomeOptions, type LauncherAppearance } from "./launcherAppearance";
import {
  readLaunchWindowPreference,
  type LaunchWindowPreference,
} from "./launchWindowPreference";
import { mediaBlob } from "./mediaLibrary";
import type {
  LauncherSettings,
  IsolationPolicy,
} from "./nativeInstancesGateway";
import type { LaunchDefaults } from "./launchDefaults";

export type Portable = Pick<
  LaunchDefaults,
  "memory" | "window" | "window_title" | "gc"
> & { transfers: LauncherSettings; isolation: IsolationPolicy };
export type Backup = {
  format: "ylmcl-preferences/1";
  appearance: LauncherAppearance;
  windowPolicy: LaunchWindowPreference;
  workspace: Workspace;
  game: Portable;
};
export type Locations = {
  version: string;
  data: string;
  cache: string;
  instances: string;
  logs: string;
  target?: string;
  exists: boolean[];
};
export const paths = (check: string[] = []) =>
  invoke<Locations>("workspace_paths", { check });
export const portable = () => invoke<Portable>("portable_settings");
export const restore = (prefs: Portable, expected: Portable) =>
  invoke<void>("restore_portable_settings", { prefs, expected });
export async function exportPrefs(appearance: LauncherAppearance) {
  const w = getWorkspace();
  const backup: Backup = {
    format: "ylmcl-preferences/1",
    appearance,
    windowPolicy: readLaunchWindowPreference(),
    workspace: {
      ...w,
      homeMode: w.homeMode === "remote" ? "local" : w.homeMode,
      feed: "",
      homeUrl: "",
    },
    game: await portable(),
  };
  return invoke<boolean>("save_preferences_file", {
    contents: JSON.stringify(backup, null, 2),
  });
}
function parseAppearance(a: LauncherAppearance) {
  if (
    !a ||
    !["dark", "light", "system"].includes(a.theme) ||
    !biomeOptions.some(([v]) => v === a.biome) ||
    typeof a.reduceMotion !== "boolean"
  )
    throw Error("无效的外观偏好");
  return { theme: a.theme, biome: a.biome, reduceMotion: a.reduceMotion };
}
export async function previewPrefs(f: File) {
  if (f.size > 262144) throw Error("设置文件超过 256 KiB");
  const b = JSON.parse(await f.text()) as Backup;
  if (
    b?.format !== "ylmcl-preferences/1" ||
    !["close_when_ready", "keep_open", "minimize_when_ready"].includes(
      b.windowPolicy,
    )
  )
    throw Error("不是支持的 YLMCL 设置备份");
  if (!b.workspace || typeof b.workspace !== "object" || Array.isArray(b.workspace))
    throw Error("不是启动器偏好");
  // An older backup contains the whole workbench. Native backups project
  // only the fields their shell owns; omitted fields must not reset ours.
  const workspace = parseWorkspace({ ...getWorkspace(), ...b.workspace });
  workspace.feed = getWorkspace().feed;
  workspace.homeUrl = getWorkspace().homeUrl;
  if (workspace.homeMode === "remote") workspace.homeMode = "local";
  const appearance = parseAppearance(b.appearance);
  const current = await portable();
  const next = b.game;
  if (!next?.transfers?.download || !next.transfers.sources || !next.window)
    throw Error("备份缺少启动或下载参数");
  const notes: string[] = [];
  const keys = (["target_dir", "cache_dir"] as const).filter(
    (k) => next.transfers.download[k],
  );
  if (keys.length) {
    const x = await paths(keys.map((k) => next.transfers.download[k]!));
    keys.forEach((k, i) => {
      if (!x.exists[i]) {
        notes.push(
          "未找到 " +
            next.transfers.download[k] +
            "，保留本机" +
            (k === "target_dir" ? "安装" : "缓存") +
            "位置。",
        );
        next.transfers.download[k] = current.transfers.download[k];
      }
    });
  }
  const cap = await invoke<{ max_fixed_mb: number }>("host_memory_capacity");
  if (
    next.memory &&
    typeof next.memory === "object" &&
    next.memory.fixed.megabytes > cap.max_fixed_mb
  ) {
    notes.push("备份内存超过本机上限，沿用本机内存策略。");
    next.memory = current.memory;
  }
  const absent = await Promise.all(
    [...workspace.pictures, ...workspace.tracks].map(async (a) =>
      (await mediaBlob(a.id)) ? null : a.name,
    ),
  );
  if (absent.some(Boolean))
    notes.push(
      "本机未找到素材：" +
        absent.filter(Boolean).join("、") +
        "。首页暂用山谷，可重新选择素材。",
    );
  return {
    current,
    next,
    appearance,
    workspace,
    windowPolicy: b.windowPolicy,
    notes,
  };
}
