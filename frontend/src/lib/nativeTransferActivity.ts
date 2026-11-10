import { useSyncExternalStore } from "react";
import { getErrorMessage } from "./gateway";
import {
  createTaskObserver,
  type DownloadTaskSnapshot,
  type DownloadTaskList,
  type UrlDownloadRequest,
} from "./nativeDownloadTasks";

const observer = createTaskObserver(async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  const result = await invoke<DownloadTaskList>("list_downloads");
  return result;
});
export const startTaskObservation = () => observer.start();
export const refreshTaskObservation = () => observer.refresh();
export function useDownloadTaskObservation() {
  return useSyncExternalStore(observer.subscribe, observer.getSnapshot);
}
export function useNativeTransfers() {
  return useDownloadTaskObservation().tasks;
}
export function useNativeTransferActivity() {
  return (
    useNativeTransfers().find((task) =>
      ["running", "paused", "cancelling"].includes(task.state),
    ) ?? null
  );
}
export type TransferActivity = DownloadTaskSnapshot;
const installListeners = new Set<(jobId: string) => void>();
export function publishInstallJob(jobId: string) {
  refreshTaskObservation();
  installListeners.forEach((listener) => listener(jobId));
}
export function subscribeInstallJob(listener: (jobId: string) => void) {
  installListeners.add(listener);
  return () => {
    installListeners.delete(listener);
  };
}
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
export function announceDownload() {
  const source = document.activeElement?.getBoundingClientRect();
  window.dispatchEvent(
    new CustomEvent("native-download-start", {
      detail: source
        ? { x: source.x + source.width / 2, y: source.y + source.height / 2 }
        : undefined,
    }),
  );
}
export function backgroundDownload(work: () => Promise<unknown>) {
  announceDownload();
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
async function submitRecipe(kind: string, request: object) {
  const { invoke } = await import("@tauri-apps/api/core");
  const task = await invoke<DownloadTaskSnapshot>("start_download", {
    recipe: { kind, request },
  });
  refreshTaskObservation();
  return task;
}
export const startUrlDownload = (request: UrlDownloadRequest) =>
  submitRecipe("url", request);

async function startTransferTask(
  command: string,
  args: { request: object; installerJava?: string },
  _title: string,
  _initial: string,
): Promise<DownloadTaskSnapshot> {
  const kinds: Record<string, string> = {
    import_modpack: "import_pack",
    install_modpack: "online_pack",
    install_resource_file: "resource",
    apply_local_mod_update: "mod_update",
  };
  const kind = kinds[command];
  if (!kind) throw new Error("不支持的下载任务。");
  const request =
    kind === "import_pack" || kind === "online_pack"
      ? { pack: args.request, installer_java: args.installerJava || null }
      : args.request;
  return submitRecipe(kind, request);
}
export async function invokeTransfer<T>(
  command: string,
  args: { request: object; installerJava?: string },
  title: string,
  initial: string,
): Promise<T> {
  const task = await startTransferTask(command, args, title, initial);
  const { invoke } = await import("@tauri-apps/api/core");
  const result = await invoke<DownloadTaskSnapshot>("wait_download", {
    id: task.task_id,
  });
  refreshTaskObservation();
  if (result.state === "succeeded") return result.result as T;
  if (result.state === "cancelled")
    throw { code: "cancelled", message: "任务已取消。" };
  if (result.state === "requires_resume")
    throw { code: "cancelled", message: "任务已保存，可在下次打开后继续。" };
  throw result.error ?? new Error("下载任务未能完成。");
}
export function invokePackImport(
  command: "import_modpack" | "install_modpack",
  args: { request: object; installerJava?: string },
  title: string,
  initial: string,
) {
  return startTransferTask(command, args, title, initial);
}
