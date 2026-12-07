import type { SessionReport } from "./nativeInstancesGateway";

export function processStatus(session: Pick<SessionReport, "state" | "process_alive">) {
  if (session.state === "exited" || session.state === "terminated" || session.process_alive === false)
    return "ended";
  return session.process_alive === true ? "running" : "unknown";
}

export function sessionActivity(sessions: SessionReport[]) {
  let unknown = false;
  for (const session of sessions) {
    const status = processStatus(session);
    if (status === "running") return "running";
    unknown ||= status === "unknown";
  }
  return unknown ? "unknown" : "ended";
}
