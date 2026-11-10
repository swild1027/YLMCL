import type {
  ResourceQuery,
  ResourceQueryResult,
  ResourceFilesResponse,
  ResourceFile,
  ResourceSource,
  PageRequest,
} from "./acquisition";
import type { DownloadTaskSnapshot } from "./nativeDownloadTasks";
import { invokePackImport, invokeTransfer } from "./nativeTransferActivity";
export interface ResourceReceipt {
  receipt_id: string;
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
export type ResourceInvokeArgs =
  | { request: object; installerJava?: string }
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
      return (await invoke("install_resource_file", {
        request,
      })) as ResourceInstallResponse;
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
    async pack(
      request: {
        source?: ResourceSource;
        project_id: string;
        file_id: string;
        name?: string;
        expected_sha1?: string;
        java?: string;
      },
      installerJava?: string,
    ) {
      return (await invoke("install_modpack", {
        request,
        installerJava,
      })) as DownloadTaskSnapshot;
    },
  };
}
export const nativeResourceGateway = createResourceGateway(
  async (command, args) => {
    if (command === "install_resource_file" && "request" in args) {
      return invokeTransfer(
        command,
        args,
        "资源安装",
        "获取文件和依赖的下载信息",
      );
    }
    if (command === "install_modpack" && "request" in args) {
      const title =
        "name" in args.request &&
        typeof args.request.name === "string" &&
        args.request.name
          ? args.request.name
          : "在线整合包";
      return invokePackImport(command, args, title, "正在准备整合包下载");
    }
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke(command, args);
  },
);
