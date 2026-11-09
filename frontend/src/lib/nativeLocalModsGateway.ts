import { invoke } from "@tauri-apps/api/core";
import { invokeTransfer } from "./nativeTransferActivity";

export interface LocalModRow {
  row_id: string;
  file_name: string;
  relative_path: string;
  disk_path: string;
  enabled: boolean;
  size_bytes: number;
  sha1?: string;
  metadata: {
    name: string;
    version?: string;
    description?: string;
    icon_png_base64?: string;
    authors?: string[];
    mod_ids?: string[];
    contained_mods?: string[];
    source:
      | "fabric_mod_json"
      | "quilt_mod_json"
      | "mods_toml"
      | "mcmod_info"
      | "file_name";
  };
  managed: boolean;
  receipt_id?: string;
  source_id?: string;
  project_id?: string;
  version_id?: string;
  file_id?: string;
  issues?: { code: string; message: string }[];
}

export interface LocalModListing {
  instance_id: string;
  mods_dir: string;
  rows: LocalModRow[];
  issues?: { path: string; message: string }[];
}

export interface LocalModUpdate {
  row_id: string;
  source_id?: string;
  project_id?: string;
  current_file_id?: string;
  state:
    | "up_to_date"
    | "update_available"
    | "no_compatible_release"
    | "source_unknown"
    | "check_failed";
  candidate?: {
    version_id: string;
    file_id: string;
    version_number: string;
    file_name: string;
    downloads: number;
    checksum?: { algorithm: string; value: string };
  };
  message?: string;
}

export interface ModUpdateApplyRequest {
  instance_id: string;
  row_id: string;
  source_id: string;
  project_id: string;
  version_id: string;
  file_id: string;
  expected_sha1: string;
  file_name: string;
}

export interface ExportResult {
  instance_id: string;
  path: string;
  entries: number;
  bytes: number;
  skipped?: string[];
}

export const nativeLocalMods = {
  shared: (instanceId: string) =>
    invoke<boolean>("version_mods_shared", { instanceId }),
  reveal: (instanceId: string, rowId: string) =>
    invoke<void>("reveal_local_mod", { instanceId, rowId }),
  list: (instance_id: string) =>
    invoke<LocalModListing>("list_local_mods", { request: { instance_id } }),
  toggle: (instance_id: string, row_id: string, enabled: boolean) =>
    invoke<LocalModRow>("set_local_mod_enabled", {
      request: { instance_id, row_id, enabled },
    }),
  remove: (instance_id: string, row_id: string) =>
    invoke<{
      instance_id: string;
      row_id: string;
      relative_path: string;

      removed: boolean;
    }>("remove_local_mod", { request: { instance_id, row_id } }),
  install: (instance_id: string, path: string) =>
    invoke<LocalModRow>("install_local_mod", {
      request: { instance_id, path },
    }),
  updates: (instance_id: string) =>
    invoke<{
      instance_id: string;
      rows: LocalModUpdate[];
      unverified_rows: number;
    }>("check_local_mod_updates", { request: { instance_id } }),
  applyUpdate: (request: ModUpdateApplyRequest) =>
    invokeTransfer<{
      instance_id: string;
      row: LocalModRow;
      previous_sha1?: string;
      previous_file_id?: string;
    }>(
      "apply_local_mod_update",
      { request },
      "Mod 更新",
      "获取新版 Mod，下载并校验后替换原文件",
    ),
  chooseMod: () => invoke<string | null>("choose_local_mod"),
  chooseZip: () => invoke<string | null>("choose_version_zip"),
  exportZip: (instance_id: string, target_path: string) =>
    invoke<ExportResult>("export_version_zip", {
      request: { instance_id, target_path },
    }),
};
