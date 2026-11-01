// ARCH-BOUNDARY(instance wire): Consumer mirror only; identity, paths and installation
// truth come from AppService. Keep fields in sync with contract, never localStorage.
// Exact consumer shapes of ylmcl-contract/src/instances.rs (engineering round 21; wire protocol v1).
export interface InstanceSource {
  kind: "official" | "local" | "third_party";
  id: string;
  adapter?: string;
  note?: string;
}
export interface CreateInstanceRequest {
  name: string;
  version: string;
  source?: InstanceSource;
  java?: string;
  player_name?: string;
  memory_mb?: number;
}
export interface InstanceSummary {
  schema_version: number;
  id: string;
  name: string;
  game_dir: string;
  source: InstanceSource;
  components: { id: string; version: string; source?: string }[];
  java?: { path: string; major?: number };
  identity: { name: string; uuid: string };
  memory_mb?: number;
  install_revision: number;
  installed: boolean;
  selected: boolean;
  created_unix_ms: number;
  updated_unix_ms: number;
}
export interface ListInstancesResponse {
  instances: InstanceSummary[];
  issues?: { path: string; message: string }[];
  selected_instance_id?: string;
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
export interface InstancesGateway {
  update(request: {
    instance_id: string;
    java?: string;
    player_name: string;
    memory_mb: number;
  }): Promise<InstanceSummary>;
  launch(instanceId: string): Promise<LaunchReport>;
  sessions(instanceId: string): Promise<{
    sessions: SessionReport[];
    issues?: { path: string; message: string }[];
  }>;
  log(instanceId: string): Promise<string>;
  list(): Promise<ListInstancesResponse>;
  create(request: CreateInstanceRequest): Promise<InstanceSummary>;
  rename(request: {
    instance_id: string;
    name: string;
  }): Promise<InstanceSummary>;
  select(request: {
    instance_id: string;
  }): Promise<{ selected_instance_id?: string }>;
  install(instanceId: string): Promise<{ job_id: string }>;
}

/** Closed command surface; no arbitrary command or frontend persistence API. */
export const nativeInstances: InstancesGateway = {
  async update(request) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("update_instance_config", { request });
  },
  async launch(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("launch_instance", { instanceId });
  },
  async sessions(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("list_instance_sessions", { instanceId });
  },
  async log(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("instance_log_tail", { instanceId });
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
  async install(instanceId) {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("start_instance_install", { instanceId });
  },
};
