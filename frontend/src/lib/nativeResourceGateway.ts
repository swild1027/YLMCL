import { rememberProjectArt } from "./projectArtwork";
import type {
  ResourceQuery,
  ResourceQueryResult,
  ResourceFilesResponse,
  ResourceFile,
  ResourceSource,
  PageRequest,
} from "./acquisition";
import { runDownload, startDownload, type DownloadInvokeArgs } from "./nativeTransferActivity";
export interface ResourceReceipt {
  receipt_id: string;
  project_icon_url?: string;
  instance_id: string;
  source_id: string;
  project_id: string;
  version_id: string;
  file_id: string;
  file_name: string;
  relative_path: string;
  sha1: string;
  size_bytes: number;
  game_version: string;
  loader?: string;
  enabled: boolean;
  dependencies?: ResourceFile["dependencies"];
  installed_unix_ms: number;
}
export interface InstalledResources {
  instance_id: string;
  receipts?: ResourceReceipt[];
}
export type ResourceTarget =
  | { kind: "mods" | "shader_packs" | "resource_packs"; instance_id: string }
  | { kind: "data_packs"; instance_id: string; world_id: string };
export interface ResourceInstallRequest {
  file_label?:{title:string;suffix:boolean};
  source?: ResourceSource;
  instance_id: string;
  project_id: string;
  game_version: string;
  loader?: string;
  file_id: string;
  expected_sha1?: string;
  target?: ResourceTarget;
}
export interface ResourceInstallResponse {
  instance_id: string;
  receipt: ResourceReceipt;
  reused: boolean;
  dependencies?: {
    project_id: string;
    kind: NonNullable<ResourceFile["dependencies"]>[number]["kind"];
    state: "installed" | "missing" | "incompatible";
  }[];
}
export interface OnlinePackRequest {
  source?: ResourceSource;
  project_id: string;
  file_id: string;
  name?: string;
  expected_sha1?: string;
  java?: string;
}
export type ResourceInvokeArgs =
  | DownloadInvokeArgs
  | { request: object }
  | { instanceId: string }
  | { key: string };
export function createResourceGateway(
  invoke: (command: string, args: ResourceInvokeArgs) => Promise<unknown>,
) {
  return {
    async configureCurseForge(key: string) {
      await invoke("configure_curseforge", { key });
    },
    async search(request: ResourceQuery): Promise<ResourceQueryResult> {
      const result = (await invoke("search_resources", {
        request,
      })) as ResourceQueryResult;
      if (result.category !== request.category || !Array.isArray(result.items))
        throw new Error("资源目录响应格式无效");
      rememberProjectArt(result.category, result.items);
      return result;
    },
    async files(request: {
      source?: ResourceSource;
      project_id: string;
      game_version: string;
      loader?: string;
      page?: PageRequest;
    }): Promise<ResourceFilesResponse> {
      const result = (await invoke("list_resource_files", {
        request,
      })) as ResourceFilesResponse;
      if (
        result.source_id !== (request.source ?? "modrinth-v2") ||
        result.project_id !== request.project_id ||
        result.game_version !== request.game_version ||
        result.loader !== request.loader ||
        !Array.isArray(result.files)
      )
        throw new Error("资源文件与当前筛选不匹配");
      return result;
    },
    async install(request: ResourceInstallRequest) {
      return runDownload<ResourceInstallResponse>({ kind: "resource", request }, invoke);
    },
    async installed(instanceId: string) {
      return (await invoke("list_installed_resources", {
        instanceId,
      })) as InstalledResources;
    },
    async worlds(instanceId: string) {
      return (await invoke("list_resource_worlds", { instanceId })) as string[];
    },
    async toggle(request: {
      instance_id: string;
      receipt_id: string;
      enabled: boolean;
    }) {
      return (await invoke("set_resource_enabled", {
        request,
      })) as ResourceReceipt;
    },
    async remove(request: { instance_id: string; receipt_id: string }) {
      return (await invoke("remove_resource_file", {
        request,
      })) as InstalledResources;
    },
    async pack(request: OnlinePackRequest, installerJava?: string) {
      return startDownload({
        kind: "online_pack", request: { pack: request, installer_java: installerJava || null },
      }, invoke);
    },
  };
}
export const nativeResourceGateway = createResourceGateway(async (command, args) => {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke(command, args);
});
