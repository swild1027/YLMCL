import { create } from "zustand";
import type { LaunchStage } from "./nativeInstancesGateway";

interface LaunchProgress {
  attemptId: string;
  sessionId?: string;
  stage: LaunchStage;
  since: number;
}

export const useLaunchProgress = create<Partial<Record<string, LaunchProgress>>>(() => ({}));

export function beginLaunchProgress(id: string, attemptId: string) {
  useLaunchProgress.setState({ [id]: { attemptId, stage: "checking_identity", since: Date.now() } });
}

export function updateLaunchProgress(id: string, attemptId: string, stage?: LaunchStage, sessionId?: string) {
  useLaunchProgress.setState((state) => {
    const current = state[id];
    if (current?.attemptId !== attemptId) return state;
    return { [id]: { ...current, stage: stage ?? current.stage, sessionId: sessionId ?? current.sessionId,
      since: !stage || stage === "window_slow" || stage === current.stage ? current.since : Date.now() } };
  });
}

export function clearLaunchProgress(id: string, attemptId: string) {
  useLaunchProgress.setState((state) => {
    if (state[id]?.attemptId !== attemptId) return state;
    const remaining = { ...state };
    delete remaining[id];
    return remaining;
  }, true);
}

export function launchStagePending(stage: LaunchStage | undefined) {
  return stage !== undefined && stage !== "window_ready" &&
    stage !== "exited_before_window" && stage !== "window_detection_unavailable";
}
