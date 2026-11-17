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
export interface DownloadTaskSummary {
  task_id: string;
  execution_id: string;
  kind: string;
  title: string;
  instance_id: string | null;
  created_unix_ms: number;
  state:
    | "running"
    | "paused"
    | "cancelling"
    | "succeeded"
    | "failed"
    | "cancelled"
    | "requires_resume";
  phase: string;
}

export interface DownloadTaskSnapshot extends DownloadTaskSummary {
  attempt: number;
  updated_unix_ms: number;
  stages: {
    id: string;
    state: "waiting" | "active" | "done" | "incomplete";
    completed: number | null;
    total: number | null;
    unit: "files" | "steps" | "bytes" | "components" | null;
  }[];
  execution: Pick<JobStatusSnapshot, "activity" | "progress" | "failed_files" | "failed_files_dropped" | "reason">;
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
    state: DownloadTaskSummary["state"];
    error: CommandError | null;
  }[];
}

export interface DownloadOriginActivity {
  origin: string;
  request_limit: number;
  active_requests: number;
  queued_requests: number;
  network_bytes: number;
  retry_after_ms: number | null;
}
export interface DownloadTaskList {
  tasks: DownloadTaskSnapshot[];
  issues: CommandError[];
}
export interface DownloadTaskPage {
  tasks: DownloadTaskSummary[];
  next_offset: number | null;
  issues: CommandError[];
}
export interface ActiveDownloads {
  tasks: DownloadTaskSummary[];
  latest_finished: DownloadTaskSummary | null;
  java_revision: number;
  revision: number;
}
export function isActiveTask(task: DownloadTaskSummary) {
  return task.state === "running" || task.state === "paused" || task.state === "cancelling";
}

type TaskRead<T> = Omit<Partial<ActiveDownloads>, "tasks"> & {
  tasks: T[];
  issues?: CommandError[];
};

export function createTaskObserver<T extends DownloadTaskSummary>(
  read: () => Promise<TaskRead<T>>,
  delay = 400,
) {
  let snapshot = {
    tasks: [] as T[],
    latest_finished: null as DownloadTaskSummary | null,
    java_revision: 0,
    revision: 0,
    error: "",
    loading: true,
  };
  const listeners = new Set<() => void>();
  let generation = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let inFlight = false;
  let pending = false;
  const publish = (next: typeof snapshot) => {
    snapshot = next;
    listeners.forEach((listener) => listener());
  };
  const refresh = () => {
    if (!running) return;
    clearTimeout(timer);
    if (inFlight) {
      pending = true;
      return;
    }
    void poll();
  };
  const poll = async () => {
    inFlight = true;
    pending = false;
    const epoch = generation;
    try {
      const result = await read();
      if (!running || epoch !== generation || pending) return;
      publish({
        tasks: result.tasks,
        latest_finished: result.latest_finished ?? null,
        java_revision: result.java_revision ?? 0,
        revision: result.revision ?? 0,
        error: [...new Set((result.issues ?? []).map((issue) => getErrorMessage(issue)))].join("\n"),
        loading: false,
      });
    } catch (cause) {
      if (running && epoch === generation && !pending)
        publish({ ...snapshot, error: getErrorMessage(cause), loading: false });
    } finally {
      inFlight = false;
      if (running && pending) refresh();
      else if (running && snapshot.tasks.some(isActiveTask))
        timer = setTimeout(refresh, delay);
    }
  };
  return {
    getSnapshot: () => snapshot,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    start() {
      if (running) return () => {};
      running = true;
      ++generation;
      refresh();
      return () => {
        running = false;
        pending = false;
        ++generation;
        clearTimeout(timer);
      };
    },
    refresh,
  };
}
