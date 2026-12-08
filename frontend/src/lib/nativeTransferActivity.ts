import { useStore } from "zustand";
import { getErrorMessage } from "./gateway";
import {
  createTaskObserver,
  type DownloadTaskSnapshot,
  type ActiveDownloads,
  type DownloadTaskObservation,
  type DownloadTaskPage,
  type DownloadOriginActivity,
  type UrlDownloadRequest,
} from "./nativeDownloadTasks";

import type { ImportModpackRequest } from "./nativeInstancesGateway";
import type { OnlinePackRequest, ResourceInstallRequest } from "./nativeResourceGateway";
import type { ModUpdateApplyRequest } from "./nativeLocalModsGateway";
import type { JavaRelease } from "./nativeJavaGateway";

const observer = createTaskObserver(async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<ActiveDownloads>("active_downloads");
});
export function startTaskObservation() {
  const stop = observer.start();
  let closed = false;
  let unlisten: (() => void) | undefined;
  void import("@tauri-apps/api/event")
    .then(({ listen }) => listen<number>("download-tasks-changed", () => observer.refresh()))
    .then((dispose) => {
      if (closed) dispose();
      else {
        unlisten = dispose;
        // Close the gap between first read and subscription.
        observer.refresh();
      }
    })
    .catch((cause) => console.warn("Download change subscription failed", cause));
  return () => {
    closed = true;
    unlisten?.();
    stop();
  };
}
export const refreshTaskObservation = () => observer.refresh();
export function useDownloadTaskObservation<T>(select: (state: DownloadTaskObservation) => T) {
  return useStore(observer, select);
}
export function useDownloadTaskQueue(visible: boolean) {
  return useStore(observer, state => visible ? state : observer.getInitialState());
}
export type TransferActivity = DownloadTaskSnapshot;
export async function controlTransfer(
  id: string,
  action: "pause" | "resume" | "cancel",
) {
  const { invoke } = await import("@tauri-apps/api/core");
  const accepted = await invoke<boolean>("control_download", { id, action });
  refreshTaskObservation();
  return accepted;
}
export async function retryTransfer(id: string) {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("retry_download", { id });
  refreshTaskObservation();
}
export async function dismissTransfer(id: string) {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("dismiss_download", { id });
  refreshTaskObservation();
}
export function backgroundDownload(work: () => Promise<unknown>) {
  void work().catch((cause) => {
    if ((cause as { code?: string })?.code !== "cancelled")
      window.dispatchEvent(
        new CustomEvent("native-download-error", {
          detail: getErrorMessage(cause),
        }),
      );
  });
}
export async function chooseDownloadDirectory() {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<string | null>("choose_download_directory");
}
export async function openDownloadSource(id: string) {
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("open_download_source", { id });
}
export type DownloadRecipe =
  | { kind: "url"; request: UrlDownloadRequest }
  | { kind: "java"; request: { release: JavaRelease } }
  | { kind: "resource"; request: ResourceInstallRequest }
  | { kind: "mod_update"; request: ModUpdateApplyRequest }
  | { kind: "import_pack"; request: { pack: ImportModpackRequest; installer_java: string | null } }
  | { kind: "online_pack"; request: { pack: OnlinePackRequest; installer_java: string | null } };

export type DownloadInvokeArgs = { recipe: DownloadRecipe } | { id: string };
type DownloadInvoke = (
  command: "start_download" | "wait_download",
  args: DownloadInvokeArgs,
) => Promise<unknown>;

const invokeNative: DownloadInvoke = async (command, args) => {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke(command, args);
};

export async function startDownload(recipe: DownloadRecipe, invoke = invokeNative) {
  const task = await invoke("start_download", { recipe }) as DownloadTaskSnapshot;
  refreshTaskObservation();
  return task;
}

export const startUrlDownload = (request: UrlDownloadRequest) =>
  startDownload({ kind: "url", request });

export async function runDownload<T>(recipe: DownloadRecipe, invoke = invokeNative): Promise<T> {
  const task = await startDownload(recipe, invoke);
  const result = await invoke("wait_download", { id: task.task_id }) as DownloadTaskSnapshot;
  refreshTaskObservation();
  if (result.state === "succeeded") return result.result as T;
  if (result.state === "cancelled")
    throw { code: "cancelled", message: "任务已取消。" };
  if (result.state === "requires_resume")
    throw { code: "cancelled", message: "任务已保存，可在下次打开后继续。" };
  throw result.error ?? new Error("下载任务未能完成。");
}

export async function readDownloadTask(id: string) {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<DownloadTaskSnapshot>("status_download", { id });
}

export async function readDownloadHistory(offset: number, limit: number) {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<DownloadTaskPage>("download_history", { offset, limit });
}

export async function readDownloadOrigins() {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<DownloadOriginActivity[]>("download_origin_activity");
}
