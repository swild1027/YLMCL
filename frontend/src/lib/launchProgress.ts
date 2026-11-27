import { create } from "zustand";
import type { LaunchStage } from "./nativeInstancesGateway";

interface LaunchProgress {
  stage: LaunchStage;
  since: number;
}

export const useLaunchProgress = create<Partial<Record<string, LaunchProgress>>>(() => ({}));

export function updateLaunchProgress(id: string, stage: LaunchStage) {
  useLaunchProgress.setState((state) => ({
    [id]: {
      stage,
      since: stage === "window_slow" ? state[id]?.since ?? Date.now() : Date.now(),
    },
  }));
}

export function clearLaunchProgress(id: string) {
  useLaunchProgress.setState((state) => {
    const remaining = { ...state };
    delete remaining[id];
    return remaining;
  }, true);
}

export function launchStagePending(stage: LaunchStage | undefined) {
  return stage !== undefined && stage !== "window_ready" &&
    stage !== "exited_before_window" && stage !== "window_detection_unavailable";
}
