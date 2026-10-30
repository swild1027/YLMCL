import type { LauncherGateway } from "./types";

// Wire shapes from ylmcl-contract/src/commands.rs; never instance view models.
export interface StartInstallRequest {
  version: string;
  game_dir: string;
  cache?: string;
  source_mode?: "auto" | "official" | "bmclapi";
  concurrency?: "auto" | "guarded" | { fixed: { level: number } };
}
export interface CommandError {
  code: string;
  message: string;
}
export interface JobStatusSnapshot {
  job_id: string;
  state: "running" | "committed" | "failed" | "cancelled";
  progress?: { completed: number; total?: number };
  error?: CommandError;
}
// This is a closed transport surface, not arbitrary command execution.
export interface DesktopTransport {
  listVersions(): Promise<{
    versions: { id: string; kind: string; released: string }[];
  }>;
  startInstall(request: StartInstallRequest): Promise<{ job_id: string }>;
  cancel(jobId: string): Promise<{ job_id: string; cancelled: boolean }>;
  status(jobId: string): Promise<JobStatusSnapshot>;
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
}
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
