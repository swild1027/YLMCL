import { invoke } from "@tauri-apps/api/core";
import { startDownload } from "./nativeTransferActivity";

export function displayJavaPath(path: string) {
  if (path.startsWith("\\\\?\\UNC\\")) return "\\\\" + path.slice(8);
  return path.startsWith("\\\\?\\") ? path.slice(4) : path;
}
export interface JavaRuntime {
  path: string;
  source: string;
  version: string | null;
  major: number | null;
  architecture: string | null;
  vendor: string | null;
  early_access: boolean;
  available: boolean;
  diagnostic: string | null;
  managed_id: string | null;
}
export interface JavaRelease {
  id: string;
  major: number;
  version: string;
  image_type: "jre" | "jdk";
  architecture: string;
  os: string;
  release_channel: string;
  published_at: string | null;
  size: number;
  sha256: string;
  url: string;
}
interface Inventory {
  runtimes: JavaRuntime[];
  failures: number;
}

export interface InstanceJavaStatus {
  selection?: import("./nativeVersionsGateway").LaunchJava;
  policy_issue?: string;
  instance_id: string;
  recommended_major: number | null;
  compatible_majors: number[];
  configured_path: string | null;
  runtime: JavaRuntime | null;
}

export interface JavaDeletePreview {
  path: string;
  root: string;
  version: string | null;
  instances: string[];
}

let inventoryRead: Promise<Inventory> | undefined;

export const nativeJava = {
  list() {
    return (inventoryRead ??= invoke<Inventory>("list_java").finally(() => {
      inventoryRead = undefined;
    }));
  },
  scan: () => invoke<Inventory>("scan_java"),
  discover: () => invoke<Inventory>("discover_java"),
  add: (path: string) => invoke<Inventory>("add_java", { path }),
  openFolder: (path: string) => invoke<void>("open_java_folder", { path }),
  deletePreview: (path: string) =>
    invoke<JavaDeletePreview>("java_delete_preview", { path }),
  remove: (preview: JavaDeletePreview) =>
    invoke<Inventory>("delete_java", {
      path: preview.path,
      confirmedRoot: preview.root,
    }),
  instanceStatuses: (instanceId?: string) =>
    invoke<InstanceJavaStatus[]>("instance_java_statuses", { instanceId }),
  setForInstance: (instanceId: string, path: string | null) =>
    invoke<void>("set_instance_java", { instanceId, path }),
  catalog: (major: number, image_type: "jre" | "jdk", early_access: boolean) =>
    invoke<JavaRelease[]>("java_catalog", {
      request: { major, image_type, early_access },
    }),
  choose: () => invoke<string | null>("choose_java_executable"),
  install: (release: JavaRelease) => startDownload({ kind: "java", request: { release } }),
};
