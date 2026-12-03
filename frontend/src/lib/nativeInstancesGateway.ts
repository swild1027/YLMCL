// ARCH-BOUNDARY(instance wire): Consumer mirror only; identity, paths and installation
// truth come from AppService. Keep fields in sync with contract, never localStorage.
// Exact consumer shapes of ylmcl-contract/src/instances.rs (engineering round 21; wire protocol v1).
import type { DownloadTaskSnapshot } from "./nativeDownloadTasks";
import { refreshTaskObservation, startDownload } from "./nativeTransferActivity";
/** The five wire policies; names are part of the contract. */
export type IsolationPolicy =
  "off" | "mod_capable" | "non_release" | "mod_capable_or_non_release" | "all";
export interface InstanceSource {
  kind: "official" | "local" | "third_party";
  id: string;
  adapter?: string;
  note?: string;
}
export interface InstanceComponent {
  id: string;
  version: string;
  source?: string;
}
export interface CreateInstanceRequest {
  name: string;
  version: string;
  source?: InstanceSource;
  java?: string;
  player_name?: string;
  memory_mb?: number;
  /** Exact extra components, e.g. `fabric` at 0.20.1. The base game is version. */
  components?: InstanceComponent[];
}
export interface InstanceSummary {
  play_note?: string;
  schema_version: number;
  id: string;
  name: string;
  game_dir: string;
  source: InstanceSource;
  components: InstanceComponent[];
  java?: { path: string; major?: number };
  identity: { name: string; uuid: string };
  memory_mb?: number;
  /** Explicit policy; omitted means the instance inherits the launcher default. */
  isolation_policy?: IsolationPolicy;
  /** Decision recorded by the last install; omitted means not decided yet. */
  effective_isolation?: boolean;
  install_revision: number;
  installed: boolean;
  selected: boolean;
  created_unix_ms: number;
  updated_unix_ms: number;
}
/** Declares or clears the one loader component; it does not claim an install. */
export interface SetInstanceLoaderRequest {
  instance_id: string;
  /** `null` or omitted clears the loader and returns the instance to vanilla. */
  loader?: InstanceComponent | null;
}
export interface ImportModpackRequest {
  keep_repair_materials?: boolean;
  update_from?: { instance_id: string; previous_source: string; candidate_sha1: string; merge_token?: string | null };
  path: string;
  name?: string;
  java?: string;
}
export interface ImportModpackResponse {
  instance: InstanceSummary;
  managed_files: number;
  overrides: number;
  loader?: InstanceComponent;
}
export interface InstallOptions {
  /** Explicit Java for the external installer; never derived from the game. */
  installer_java?: string;
  /** Trusted SHA-1 used only when the host cannot serve its sidecar. */
  installer_sha1?: string;
}
export interface ListInstancesResponse {
  instances: InstanceSummary[];
  issues?: { path: string; message: string }[];
  selected_instance_id?: string;
}
/** Exact M5 wire values; defaults are supplied by the Rust service. */
export type SourcePreference =
  "official_first" | "mirror_first" | "official_only";
export type ConcurrencyLimit =
  "auto" | "guarded" | { fixed: { level: number } };
export type SpeedLimit =
  "unlimited" | { bytes_per_second: { bytes_per_second: number } };
export interface LauncherSettings {
  sources: {
    file_downloads: SourcePreference;
    version_list: SourcePreference;
  };
  download: {
    concurrency: ConcurrencyLimit;
    speed_limit: SpeedLimit;
    target_dir?: string;
    cache_dir?: string;
  };
}
export interface SetLauncherSettingsRequest {
  settings: LauncherSettings;
}
/** The durable launcher-level state; selection never rewrites instance documents. */
export interface LauncherStateDto {
  selected_instance_id?: string;
  isolation_policy: IsolationPolicy;
  settings: LauncherSettings;
}
/** `policy: null` or omitted returns the instance to the launcher default. */
export interface SetInstanceIsolationRequest {
  instance_id: string;
  policy?: IsolationPolicy | null;
}
/** Changes the launcher default; existing instances are not migrated. */
export interface SetLauncherIsolationRequest {
  policy: IsolationPolicy;
}
export interface SessionReport {
  session_id: string;
  instance_id?: string;
  pid: number;
  owner_pid: number;
  state: "started" | "exited" | "terminated" | "lost";
  started_unix_ms: number;
  ended_unix_ms?: number;
  exit_code?: number;
  reason?: string;
  process_alive?: boolean;
  log_path: string;
  owned_by_this_process: boolean;
}
export interface LaunchReport {
  version: string;
  game_dir: string;
  java: string;
  java_major: number;
  java_source: string;
  main_class: string;
  classpath_entries: number;
  pid: number;
  state: "process_started" | "exited";
  exit_code?: number;
  timed_out: boolean;
  elapsed_ms: number;
  candidates: { path: string; source: string; major?: number; note: string }[];
  session_id?: string;
  instance_id?: string;
  log_path?: string;
}
export type LaunchStage =
  | "checking_identity" | "resolving_version" | "selecting_java"
  | "downloading_java" | "preparing_files" | "running_pre_launch_command"
  | "starting_process" | "waiting_for_window" | "window_slow" | "window_ready"
  | "exited_before_window" | "window_detection_unavailable";

export interface LaunchAttempt {
  observations?: { stage: LaunchStage; at_unix_ms: number }[];
  environment?: Record<string,string>;
  id: string;
  instance_id: string;
  started_unix_ms: number;
  finished: boolean;
  player_name?: string;
  java_task_id: string | null;
  session_id: string | null;
  error: { code: string; message: string } | null;
  memory_only?: boolean;
}

interface LaunchDisplayOptions {
  attemptId?: string;
  resumeMissingJava?: boolean;
  closeAfterWindow: boolean;
  minimizeAfterWindow?: boolean;
  onProgress: (stage: LaunchStage) => void;
}
export interface InstancesGateway {
  update(request: {
    instance_id: string;
    player_name: string;
  }): Promise<InstanceSummary>;
  launch(
    instanceId: string,
    accountId?: string,
    java?: { downloadJava: true } | { forceJava: string },
    display?: LaunchDisplayOptions,
  ): Promise<LaunchReport>;
  sessions(instanceId: string): Promise<{
    sessions: SessionReport[];
    issues?: { path: string; message: string }[];
  }>;
  attempts(instanceId: string): Promise<LaunchAttempt[]>;
  log(instanceId: string, sessionId?: string): Promise<string>;
  list(): Promise<ListInstancesResponse>;
  create(request: CreateInstanceRequest): Promise<InstanceSummary>;
  rename(request: {
    instance_id: string;
    name: string;
  }): Promise<InstanceSummary>;
  select(request: { instance_id: string }): Promise<LauncherStateDto>;
  setInstanceIsolation(
    request: SetInstanceIsolationRequest,
  ): Promise<InstanceSummary>;
  setLauncherIsolationPolicy(
    request: SetLauncherIsolationRequest,
  ): Promise<LauncherStateDto>;
  launcherState(): Promise<LauncherStateDto>;
  setLauncherSettings(
    request: SetLauncherSettingsRequest,
  ): Promise<LauncherStateDto>;
  install(
    instanceId: string,
    options?: InstallOptions,
  ): Promise<{ job_id: string }>;
  setLoader(request: SetInstanceLoaderRequest): Promise<InstanceSummary>;
  importModpack(request: ImportModpackRequest): Promise<DownloadTaskSnapshot>;
}

/** Closed command surface; no arbitrary command or frontend persistence API. */
export const nativeInstances: InstancesGateway = {
  async update(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("update_instance_config", { request });
  },
  async launch(instanceId, accountId, java, display) {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    return invoke("launch_instance", {
      instanceId,
      ...(accountId === undefined ? {} : { accountId }),
      ...java,
      ...(display ? {
        attemptId: display.attemptId,
        ...(display.resumeMissingJava ? { resumeMissingJava: true } : {}),
        closeAfterWindow: display.closeAfterWindow,
        ...(display.minimizeAfterWindow ? { minimizeAfterWindow: true } : {}),
        onProgress: new Channel(display.onProgress),
      } : {}),
    });
  },
  async sessions(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("list_instance_sessions", { instanceId });
  },
  async attempts(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("launch_attempts", { instanceId });
  },
  async log(instanceId, sessionId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("instance_log_tail", { instanceId, sessionId });
  },
  async list() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("list_instances");
  },
  async create(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("create_instance", { request });
  },
  async rename(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("rename_instance", { request });
  },
  async select(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("select_instance", { request });
  },
  async setInstanceIsolation(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("set_instance_isolation", { request });
  },
  async setLauncherIsolationPolicy(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("set_launcher_isolation_policy", { request });
  },
  async launcherState() {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("launcher_state");
  },
  async setLauncherSettings(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("set_launcher_settings", { request });
  },
  async install(instanceId, options) {
    const { invoke } = await import("@tauri-apps/api/core");
    const result = await invoke<{ job_id: string }>("start_instance_install", {
      instanceId,
      installerJava: options?.installer_java || null,
      installerSha1: options?.installer_sha1 || null,
    });
    refreshTaskObservation();
    return result;
  },
  async setLoader(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("set_instance_loader", { request });
  },
  async importModpack(request) {
    return startDownload({ kind: "import_pack", request: { pack: request, installer_java: null } });
  },
};
