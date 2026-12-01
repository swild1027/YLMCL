export type LaunchWindowPreference = "close_when_ready" | "minimize_when_ready" | "keep_open";

const key = "ylmcl:launch-window";

export function readLaunchWindowPreference(): LaunchWindowPreference {
  try {
    const stored = localStorage.getItem(key);
    if (stored === "keep_open" || stored === "minimize_when_ready") return stored;
  } catch {
    return "keep_open";
  }
  return "close_when_ready";
}

export function saveLaunchWindowPreference(value: LaunchWindowPreference) {
  localStorage.setItem(key, value);
}

export function launchWindowOptions() {
  const policy = readLaunchWindowPreference();
  return {
    closeAfterWindow: policy === "close_when_ready",
    ...(policy === "minimize_when_ready" ? { minimizeAfterWindow: true } : {}),
  };
}
