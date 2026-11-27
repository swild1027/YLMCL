export type LaunchWindowPreference = "close_when_ready" | "keep_open";

const key = "ylmcl:launch-window";

export function readLaunchWindowPreference(): LaunchWindowPreference {
  try {
    if (localStorage.getItem(key) === "keep_open") return "keep_open";
  } catch {
    return "keep_open";
  }
  return "close_when_ready";
}

export function saveLaunchWindowPreference(value: LaunchWindowPreference) {
  localStorage.setItem(key, value);
}
