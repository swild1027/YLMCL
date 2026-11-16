// ARCH-BOUNDARY(wire mirror): Rust serde in ylmcl-contract is authoritative.
// Invoke envelope uses camelCase; nested DTOs use snake_case. Unknown enum/type
// changes require coordinated versioning, not a local UI fallback or guessed state.
import type { LauncherGateway } from "./types";

// Wire shapes from ylmcl-contract/src/commands.rs; never instance view models.
export interface StartInstallRequest {
  version: string;
  game_dir: string;
  cache?: string;
  instance_id?: string;
  source_mode?: "auto" | "official" | "bmclapi";
  concurrency?: "auto" | "guarded" | { fixed: { level: number } };
}
export interface CommandError {
  code: string;
  message: string;
}
/** Wire shape of the CLI --json event objects; one vocabulary for both transports. */
export type InstallEventJson = Record<string, unknown>;
export type JobOutcomeDto =
  | { state: "succeeded"; outcome: Record<string, unknown> }
  | { state: "cancelled" }
  | { state: "failed"; error: CommandError };
/** One message on the job channel (contract JobEventDto, since 20). */
export type JobEventDto =
  | { kind: "progress"; job_id: string; event: InstallEventJson }
  | { kind: "progress_dropped"; job_id: string; dropped: number }
  | {
      kind: "finished";
      job_id: string;
      outcome: JobOutcomeDto;
    };
export interface JobStatusSnapshot {
  job_id: string;
  state: "running" | "committed" | "failed" | "cancelled";
  activity?: {
    paused: boolean;
    can_pause: boolean;
    title: string;
    phase: string;
    reached_phases: string[];
    loader_progress: { completed: number; total?: number } | null;
    file_groups: {
      role: string;
      total: number;
      completed: number;
      in_progress: number;
    }[];
    files_in_progress: number;
    current_files: { name: string; role: string }[];
    network_bytes: number;
  };
  progress?: { completed: number; total?: number };
  error?: CommandError;
  outcome?: JobOutcomeDto;
  failed_files?: { path: string; message: string }[];
  failed_files_dropped?: number;
  reason?: string;
}
// This is a closed transport surface, not arbitrary command execution.
export interface DesktopTransport {
  listVersions(): Promise<{
    versions: { id: string; kind: string; released: string }[];
  }>;
  startInstall(request: StartInstallRequest): Promise<{ job_id: string }>;
  cancel(jobId: string): Promise<{ job_id: string; cancelled: boolean }>;
  status(jobId: string): Promise<JobStatusSnapshot>;
  /** Optional so an older shell still satisfies the transport; native mode has it. */
  subscribeJob?(
    jobId: string,
    onEvent: (event: JobEventDto) => void,
    signal?: AbortSignal,
  ): Promise<void>;
}
export class TauriGateway implements DesktopTransport {
  constructor(private transport: DesktopTransport) {}
  listVersions() {
    return this.transport.listVersions();
  }
  startInstall(request: StartInstallRequest) {
    return this.transport.startInstall(request);
  }
  cancel(jobId: string) {
    return this.transport.cancel(jobId);
  }
  status(jobId: string) {
    return this.transport.status(jobId);
  }
  subscribeJob(
    jobId: string,
    onEvent: (event: JobEventDto) => void,
    signal?: AbortSignal,
  ) {
    if (!this.transport.subscribeJob) {
      return Promise.reject(
        new Error("此传输不支持任务事件流；请改用 status 轮询。"),
      );
    }
    return this.transport.subscribeJob(jobId, onEvent, signal);
  }
}
let subscriptionSequence = Date.now();
export const nativeTransport: DesktopTransport = {
  async listVersions() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("list_versions");
  },
  async startInstall(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("start_install", { request });
  },
  async cancel(jobId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("cancel", { jobId });
  },
  async status(jobId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("status", { jobId });
  },
  async subscribeJob(jobId, onEvent, signal) {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    if (signal?.aborted) return;
    const channel = new Channel<JobEventDto>();
    const subscriptionId = ++subscriptionSequence;
    channel.onmessage = (event) => {
      if (!signal?.aborted) onEvent(event);
    };
    const dispose = () => {
      void invoke("unsubscribe_job", { subscriptionId }).catch(() => {});
    };
    signal?.addEventListener("abort", dispose, { once: true });
    // Resolves after the backend delivers the terminal message (or the page
    // stops listening); never falls back to polling or demo data.
    try {
      await invoke("subscribe_job", {
        jobId,
        subscriptionId,
        onEvent: channel,
      });
    } finally {
      signal?.removeEventListener("abort", dispose);
      channel.onmessage = () => {};
    }
  },
};

/** Existing pages need instance/settings/account services beyond the four-command DTO.
 * Until those exist, fail explicitly instead of filling native mode with demo state. */
export function createNativeLauncherGateway(): LauncherGateway {
  const unavailable = async (): Promise<never> => {
    throw new Error(
      "真实模式尚未连接应用服务；此能力不可用。可显式选择 preview 模式查看演示。",
    );
  };
  return {
    mode: "native",
    listInstances: unavailable,
    createInstance: unavailable,
    updateInstance: unavailable,
    deleteInstance: unavailable,
    listTasks: unavailable,
    pauseTask: unavailable,
    resumeTask: unavailable,
    cancelTask: unavailable,
    listResources: unavailable,
    getSettings: unavailable,
    saveSettings: unavailable,
    getAccount: unavailable,
    listAccounts: unavailable,
    saveAccount: unavailable,
    updateAccountSkin: unavailable,
    removeAccount: unavailable,
    launchInstance: unavailable,
    installResource: unavailable,
    runOperation: unavailable,
  };
}
