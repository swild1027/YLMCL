// Consumer mirror of ylmcl-contract/src/tasks.rs. Rust owns lifecycle and stages.
import type { JobStatusSnapshot, CommandError } from "./tauriGateway";
import { getErrorMessage } from "./gateway";
import { createStore } from "zustand/vanilla";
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

type TaskRead = Omit<Partial<ActiveDownloads>, "tasks"> & {
  tasks: DownloadTaskSummary[];
  issues?: CommandError[];
};

export interface DownloadTaskObservation extends ActiveDownloads {
  loading: boolean;
  error: string;
  /** Local invalidation for the instance list. Phase and title are display-only. */
  instanceRevision: number;
}

function sameInstanceChanges(previous: DownloadTaskSummary[], next: DownloadTaskSummary[]) {
  if (next === previous) return true;
  if (next.length !== previous.length) return false;
  // The backend normally supplies the same order. Avoid sorting or formatting
  // signatures on the hot path; match IDs only when positions actually change.
  let byId: Map<string, DownloadTaskSummary> | undefined;
  return next.every((task, index) => {
    let before: DownloadTaskSummary | undefined = previous[index];
    if (before.task_id !== task.task_id) {
      byId ??= new Map(previous.map(row => [row.task_id, row]));
      before = byId.get(task.task_id);
    }
    return before !== undefined && before.execution_id === task.execution_id &&
      before.instance_id === task.instance_id && before.state === task.state;
  });
}

function sameSummary(a: DownloadTaskSummary | null, b: DownloadTaskSummary | null) {
  return a === b || (a !== null && b !== null &&
    a.task_id === b.task_id && a.execution_id === b.execution_id &&
    a.state === b.state && a.phase === b.phase &&
    a.kind === b.kind && a.title === b.title &&
    a.instance_id === b.instance_id && a.created_unix_ms === b.created_unix_ms);
}

export function createTaskObserver(
  read: () => Promise<TaskRead>,
  delay = 400,
) {
  const store = createStore<DownloadTaskObservation>(() => ({
    tasks: [],
    latest_finished: null,
    java_revision: 0,
    revision: 0,
    instanceRevision: 0,
    error: "",
    loading: true,
  }));
  let generation = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let inFlight = false;
  let pending = false;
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
      const prev = store.getState();
      // Active jobs may change phase without changing the durable history revision.
      const tasks = result.tasks.length === prev.tasks.length &&
        result.tasks.every((row, i) => sameSummary(row, prev.tasks[i]))
        ? prev.tasks : result.tasks;
      const finished = result.latest_finished ?? null;
      const latest_finished = sameSummary(finished, prev.latest_finished) ? prev.latest_finished : finished;
      const java_revision = result.java_revision ?? 0;
      const revision = result.revision ?? 0;
      const error = [...new Set((result.issues ?? []).map(issue => getErrorMessage(issue)))].join("\n");
      if (prev.loading || tasks !== prev.tasks || latest_finished !== prev.latest_finished ||
          java_revision !== prev.java_revision || revision !== prev.revision || error !== prev.error) {
        const instanceChanged = latest_finished?.execution_id !== prev.latest_finished?.execution_id ||
          !sameInstanceChanges(prev.tasks, tasks);
        store.setState({
          tasks, latest_finished, java_revision, revision, error, loading: false,
          instanceRevision: prev.instanceRevision + Number(instanceChanged),
        });
      }
    } catch (cause) {
      if (running && epoch === generation && !pending) {
        const error = getErrorMessage(cause);
        const prev = store.getState();
        if (prev.loading || error !== prev.error) store.setState({ error, loading: false });
      }
    } finally {
      inFlight = false;
      if (running && pending) refresh();
      else if (running && store.getState().tasks.some(isActiveTask))
        timer = setTimeout(refresh, delay);
    }
  };
  return {
    getState: store.getState,
    getInitialState: store.getInitialState,
    subscribe: store.subscribe,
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
