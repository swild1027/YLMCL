import type { Settings } from "./types";

export const biomeOptions = [
  ["forest", "森林"],
  ["cherry", "樱花林"],
  ["desert", "沙漠"],
  ["snow", "雪原"],
  ["nether", "下界"],
  ["end", "末地"],
] as const;

export type LauncherAppearance = Required<
  Pick<Settings, "theme" | "biome" | "reduceMotion">
>;

const appearanceKey = "ylmcl:appearance";
const themes = ["dark", "light", "system"] as const;

export function readLauncherAppearance(): LauncherAppearance {
  let saved: Partial<LauncherAppearance> | null = null;
  try {
    saved = JSON.parse(localStorage.getItem(appearanceKey) ?? "null");
  } catch {
    // A WebView with unavailable storage uses the default appearance.
  }
  return {
    theme: themes.find((theme) => theme === saved?.theme) ?? "dark",
    biome:
      biomeOptions.find(([biome]) => biome === saved?.biome)?.[0] ?? "forest",
    reduceMotion: saved?.reduceMotion === true,
  };
}

export function saveLauncherAppearance(appearance: LauncherAppearance) {
  localStorage.setItem(appearanceKey, JSON.stringify(appearance));
}
