import { convertFileSrc, invoke } from "@tauri-apps/api/core";

// Consumer shapes from ylmcl-contract/src/versions.rs.
export type VersionCategory = "mod_capable" | "vanilla" | "broken";
export type VersionCoverSource = (
  | { kind: "broken" | "loader_default" | "vanilla" }
  | { kind: "player_image" | "custom_image"; image_path: string }
) & { platform?: { source: string; project_id: string } };

export interface LocalVersionEntry {
  version_id: string;
  instance_id?: string;
  display_name: string;
  description?: string;
  favorite?: boolean;
  version_dir: string;
  cover: VersionCoverSource;
  minecraft_version?: string;
  version_type?: string;
  loader?: string;
  loader_version?: string;
  category: VersionCategory;
  json_valid: boolean;
  client_jar_present: boolean;
  supported: boolean;
  issues?: { code: string; message: string }[];
}

export interface VersionPoolSnapshot {
  pool: {
    pool_id: string;
    kind: "managed" | "discovered";
    root: string;
    name: string;
    version_count: number;
    last_scan_unix_ms?: number;
  };
  versions: LocalVersionEntry[];
}

interface PoolIssue {
  path: string;
  message: string;
}

export interface VersionScanStatus {
  scan_id: string;
  state: "scanning" | "completed" | "cancelled" | "failed";
  scope: "known_roots" | "fixed_volumes";
  started_unix_ms: number;
  finished_unix_ms?: number;
  current?: string;
  directories_visited: number;
  pools: VersionPoolSnapshot[];
  candidates?: string[];
  issues?: PoolIssue[];
  error?: string;
}

export interface VersionPoolList {
  pools: VersionPoolSnapshot[];
  excluded_roots?: string[];
  issues?: PoolIssue[];
  active_scan?: VersionScanStatus;
}

export type VersionLogin =
  "inherit" | "offline" | { online: { account_id?: string } };

export type LaunchJava = { kind: "auto" | "game_default" | "bundled" } | { kind: "path"; path: string } | { kind: "range"; min: number; max: number };
export type GameWindow = { mode: "default" | "fullscreen" | "maximized" | "launcher_size" } | { mode: "sized"; width: number; height: number };
export interface MemoryCapacity {
  total_mb: number;
  available_mb: number;
  max_fixed_mb: number;
}

export interface VersionOverrides {
  play_note?: string;
  login?: VersionLogin;
  display_name?: string;
  description?: string;
  favorite?: boolean;
  category?: Exclude<VersionCategory, "broken">;
  isolation_policy?: import("./nativeInstancesGateway").IsolationPolicy;
  window_title?: string;
  custom_info?: string;
  java?: LaunchJava;
  window?: GameWindow;
  pre_launch_wait?: boolean;
  memory?: "follow_global" | "auto" | { fixed: { megabytes: number } };
  gc?: "follow_global" | "standard_g1" | "unspecified";
  jvm_arguments?: string[];
  game_arguments?: string[];
  pre_launch_command?: string;
  disable_mod_updates?: boolean;
  java_compat_warning?: boolean;
  pre_launch_file_check?: boolean;
  auto_join_server?: string;
}

export interface LocalVersionDeletePreview {
  instance_id: string;
  version_id: string;
  game_root: string;
  version_dir: string;

  version_dir_exists: boolean;
  managed?: boolean;
}

interface VersionSettingsResponse {
  instance_id: string;
  settings: VersionOverrides;
  updated_unix_ms: number;
}

export const nativeVersions = {
  cover: (instanceId: string) =>
    invoke<VersionCoverSource>("get_version_cover", { instanceId }),
  chooseCover: () => invoke<string | null>("choose_version_cover"),
  setCover: (instanceId: string, path: string | null) =>
    invoke<void>("set_version_cover", { instanceId, path }),
  hostMemory: () => invoke<MemoryCapacity>("host_memory_capacity"),
  memoryPreview: (instanceId: string, memory?: VersionOverrides["memory"]) =>
    invoke<MemoryCapacity & { allocated_mb: number }>(
      "version_memory_preview",
      { instanceId, memory: memory ?? null },
    ),
  bootstrap: () =>
    invoke<{ should_auto_scan: boolean; active_scan?: VersionScanStatus }>(
      "version_scan_bootstrap",
    ),
  list: () => invoke<VersionPoolList>("list_version_pools"),
  start: (includeFixedVolumes: boolean) =>
    invoke<{ scan_id: string; reused: boolean }>("start_version_scan", {
      request: { include_fixed_volumes: includeFixedVolumes },
    }),
  status: (scanId: string) =>
    invoke<VersionScanStatus>("version_scan_status", { scanId }),
  cancel: (scanId: string) =>
    invoke<{ scan_id: string; cancelled: boolean }>("cancel_version_scan", {
      request: { scan_id: scanId },
    }),
  deletePreview: (instance_id: string) =>
    invoke<LocalVersionDeletePreview>("local_version_delete_preview", {
      request: { instance_id },
    }),
  deleteVersion: (instance_id: string, confirmed_path: string) =>
    invoke<{ instance_id: string; deleted_path: string }>(
      "delete_local_version",
      { request: { instance_id, confirmed_path } },
    ),
  openDirectory: (
    instanceId: string,
    directory: "version" | "saves" | "mods",
  ) => invoke<void>("open_version_directory", { instanceId, directory }),
  coverUrl(instanceId: string, imagePath: string, revision?: number) {
    const url = new URL(convertFileSrc(instanceId, "versioncover"));
    url.searchParams.set("path", imagePath);
    if (revision !== undefined) url.searchParams.set("revision", String(revision));
    return url.href;
  },
  chooseLaunchScript: () =>
    invoke<string | null>("choose_version_launch_script"),
  exportLaunchScript: (instance_id: string, target_path: string) =>
    invoke<{ target_path: string }>("export_version_launch_script", {
      request: { instance_id, target_path },
    }),
  chooseModpack: () => invoke<string | null>("choose_local_modpack"),
  chooseJava: () => invoke<string | null>("choose_java_executable"),
  chooseRoot: () => invoke<string | null>("choose_version_root"),
  add: (path: string) =>
    invoke<VersionPoolSnapshot>("add_version_root", { request: { path } }),
  setDiscoveryExclusions: (roots: string[]) =>
    invoke<void>("set_version_discovery_exclusions", { roots }),
  getSettings: (instanceId: string) =>
    invoke<VersionSettingsResponse>("get_version_settings", {
      request: { instance_id: instanceId },
    }),
  setSettings: (instanceId: string, settings: VersionOverrides) =>
    invoke<VersionSettingsResponse>("set_version_settings", {
      request: { instance_id: instanceId, settings },
    }),
};

let startupScan: Promise<string | undefined> | undefined;

export function startNativeVersionDiscovery() {
  startupScan ??= nativeVersions.bootstrap().then(async (result) => {
    if (result.active_scan?.state === "scanning")
      return result.active_scan.scan_id;
    if (result.should_auto_scan)
      return (await nativeVersions.start(false)).scan_id;
  });
  return startupScan;
}
