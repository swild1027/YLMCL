// Consumer mirror of ylmcl-contract/src/tasks.rs. Rust owns lifecycle and stages.
import type { JobStatusSnapshot, CommandError } from "./tauriGateway";
import { getErrorMessage } from "./gateway";
export interface UrlDownloadRequest {
  url: string;
  directory: string;
  sha1?: string;
}
export interface UrlDownloadResult {
  path: string;
  bytes: number;
  sha1: string;
  verification: "local_fingerprint" | "provided_checksum" | "source_checksum";
}
export interface DownloadTaskSnapshot {
  task_id: string;
  execution_id: string;
  attempt: number;
  kind: string;
  title: string;
  instance_id: string | null;
  created_unix_ms: number;
  updated_unix_ms: number;
  state:
    | "running"
    | "paused"
    | "cancelling"
    | "succeeded"
    | "failed"
    | "cancelled"
    | "requires_resume";
  phase: string;
  stages: {
    id: string;
    state: "waiting" | "active" | "done" | "incomplete";
    completed: number | null;
    total: number | null;
    unit: "files" | "steps" | "bytes" | "components" | null;
  }[];
  execution: JobStatusSnapshot;
  network_bytes: number;
  verified_bytes: number | null;
  total_bytes: number | null;
  total_bytes_complete: boolean;
  can_pause: boolean;
  can_resume: boolean;
  can_cancel: boolean;
  can_retry: boolean;
  control_reason: string | null;
  error: CommandError | null;
  persistence_error: string | null;
  result: unknown | null;
  source_page?: string;
  previous_attempts: {
    execution_id: string;
    attempt: number;
    state: DownloadTaskSnapshot["state"];
    error: CommandError | null;
  }[];
  sources: {
    origin: string;
    request_limit: number;
    active_requests: number;
    queued_requests: number;
    network_bytes: number;
    retry_after_ms: number | null;
  }[];
}
export interface DownloadTaskList {
  tasks: DownloadTaskSnapshot[];
  issues: CommandError[];
}
export interface TaskObservation {
  tasks: DownloadTaskSnapshot[];
  error: string;
  loading: boolean;
}
/** One serial loop. Disposed observers cannot publish a late response. */
export function createTaskObserver(
  read: () => Promise<DownloadTaskList>,
  delay = 200,
) {
  let snapshot: TaskObservation = { tasks: [], error: "", loading: true };
  const listeners = new Set<() => void>();
  let generation = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  const publish = (next: TaskObservation) => {
    snapshot = next;
    listeners.forEach((listener) => listener());
  };
  const poll = async (epoch: number) => {
    try {
      const result = await read();
      if (!running || epoch !== generation) return;
      publish({
        tasks: result.tasks,
        error: [
          ...new Set(result.issues.map((issue) => getErrorMessage(issue))),
        ].join("\n"),
        loading: false,
      });
    } catch (cause) {
      if (!running || epoch !== generation) return;
      publish({
        tasks: snapshot.tasks,
        error: getErrorMessage(cause),
        loading: false,
      });
    }
    if (running && epoch === generation)
      timer = setTimeout(() => void poll(epoch), delay);
  };
  return {
    getSnapshot: () => snapshot,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    start() {
      if (running) return () => {};
      running = true;
      const epoch = ++generation;
      void poll(epoch);
      return () => {
        running = false;
        ++generation;
        clearTimeout(timer);
      };
    },
    refresh() {
      if (!running) return;
      clearTimeout(timer);
      void poll(++generation);
    },
  };
}
