import { useSyncExternalStore } from "react";
import type { DownloadStage } from "./downloadStages";
import type { ImportModpackResponse } from "./nativeInstancesGateway";
import { getErrorMessage } from "./gateway";

type PackImportUpdate =
  | { phase: "started"; transfer_id: string }
  | {
      phase: "files_planned";
      extract_overrides: boolean;
      files: number;
      components: number;
    }
  | {
      phase:
        | "resolving_source"
        | "reading_manifest"
        | "resolving_dependencies"
        | "extracting_overrides"
        | "extracting_components";
    }
  | { phase: "installing_resource" }
  | {
      phase: "downloading_archive";
      name: string;
      downloaded: number;
      total: number | null;
    }
  | {
      phase: "processing_files" | "downloading_components";
      completed: number;
      total: number;
    };

interface TransferProgress {
  message: string;
  completed?: number;
  total?: number;
  detail?: string;
  stages?: DownloadStage[];
  handoffInstanceId?: string;
}

export interface TransferActivity extends TransferProgress {
  id: number;
  title: string;
  state: "running" | "paused" | "cancelling" | "done" | "failed" | "cancelled";
  controlId?: string;
  kind?: "pack" | "resource";
}

function describe(
  update: Exclude<PackImportUpdate, { phase: "files_planned" | "started" }>,
): TransferProgress {
  switch (update.phase) {
    case "installing_resource":
      return { message: "安装文件并记录结果" };
    case "resolving_source":
      return { message: "获取整合包文件和来源信息" };
    case "reading_manifest":
      return { message: "读取清单，识别 Minecraft 和加载器版本" };
    case "resolving_dependencies":
      return { message: "获取整合包模组与依赖的下载信息" };
    case "downloading_archive":
      return {
        message: `正在下载 ${update.name}`,
        completed: update.downloaded,
        total: update.total ?? undefined,
        detail: `${(update.downloaded / 1024 ** 2).toFixed(1)} MiB${update.total ? ` / ${(update.total / 1024 ** 2).toFixed(1)} MiB` : ""}`,
      };
    case "extracting_overrides":
      return { message: "解压整合包内的模组、配置与资源" };
    case "extracting_components":
      return { message: "解压并合并整合包组件" };
    case "processing_files":
      return {
        message: "下载和校验整合包文件",
        completed: update.completed,
        total: update.total,
        detail: `${update.completed} / ${update.total} 个文件`,
      };
    case "downloading_components":
      return {
        message: "下载整合包组件压缩包",
        completed: update.completed,
        total: update.total,
        detail: `${update.completed} / ${update.total} 个组件`,
      };
  }
}

const listeners = new Set<() => void>();
const installListeners = new Set<(jobId: string) => void>();
export function publishInstallJob(jobId: string) {
  installListeners.forEach((listener) => listener(jobId));
}
export function subscribeInstallJob(listener: (jobId: string) => void) {
  installListeners.add(listener);
  return () => {
    installListeners.delete(listener);
  };
}
const transfers = new Map<number, TransferActivity>();
let snapshot: TransferActivity[] = [];
let nextTransferId = 0;
const pendingPacks = new Map<
  string,
  { id: number; title: string; stages: DownloadStage[] }
>();
let installedPack:
  | (NonNullable<ReturnType<typeof pendingPacks.get>> & { jobId: string })
  | undefined;

export function bindPackStages(instanceId: string, jobId: string) {
  const pack = pendingPacks.get(instanceId);
  pendingPacks.delete(instanceId);
  installedPack = pack && { ...pack, jobId };
  const state = pack && transfers.get(pack.id)?.state;
  if (state === "paused" || state === "cancelled") {
    void import("@tauri-apps/api/core")
      .then(({ invoke }) =>
        invoke("control_download", {
          id: jobId,
          action: state === "paused" ? "pause" : "cancel",
        }),
      )
      .catch((cause) => {
        window.dispatchEvent(
          new CustomEvent("native-download-error", {
            detail: getErrorMessage(cause),
          }),
        );
      });
  }
}

export function packForJob(jobId: string) {
  return installedPack?.jobId === jobId ? installedPack : undefined;
}

export function finishBoundPack(jobId: string) {
  const pack = packForJob(jobId);
  if (pack && transfers.delete(pack.id)) notify();
}

export function closePackHandoff(
  instanceId: string | undefined,
  cause?: unknown,
) {
  if (!instanceId) return;
  const pack = pendingPacks.get(instanceId);
  if (pack) {
    pendingPacks.delete(instanceId);
    if (cause)
      patch(pack.id, {
        state:
          (cause as { code?: string }).code === "cancelled"
            ? "cancelled"
            : "failed",
        message: getErrorMessage(cause),
        handoffInstanceId: undefined,
      });
    else if (transfers.delete(pack.id)) notify();
  }
}

function completeStage(stage: DownloadStage): DownloadStage {
  return { ...stage, state: "done", completed: stage.total ?? stage.completed };
}

function notify() {
  snapshot = [...transfers.values()];
  listeners.forEach((listener) => listener());
}

export async function trackTransfer<T>(
  title: string,
  message: string,
  work: (
    update: (progress: TransferProgress) => void,
    id: number,
  ) => Promise<T>,
): Promise<T> {
  const id = ++nextTransferId;
  transfers.set(id, { id, title, message, state: "running" });
  notify();
  try {
    const result = await work((progress) => {
      const current = transfers.get(id);
      if (!current || current.handoffInstanceId) return;
      transfers.set(id, { ...current, ...progress });
      notify();
    }, id);
    const current = transfers.get(id);
    if (current && !current.handoffInstanceId) {
      transfers.set(id, {
        ...current,
        state: "done",
        message: "安装完成",
        stages: current.stages?.map(completeStage),
      });
      notify();
    }
    return result;
  } catch (cause) {
    const current = transfers.get(id);
    if (current) {
      const cancelled =
        typeof cause === "object" &&
        cause !== null &&
        "code" in cause &&
        cause.code === "cancelled";
      transfers.set(id, {
        ...current,
        state: cancelled ? "cancelled" : "failed",
        message: cancelled ? "已取消" : getErrorMessage(cause),
        stages: current.stages?.map((stage) =>
          stage.state === "done" ? stage : { ...stage, state: "incomplete" },
        ),
      });
      notify();
    }
    throw cause;
  }
}

function patch(id: number, fields: Partial<TransferActivity>) {
  const current = transfers.get(id);
  if (current) {
    transfers.set(id, { ...current, ...fields });
    notify();
  }
}

export async function controlTransfer(
  id: number,
  action: "pause" | "resume" | "cancel",
) {
  const current = transfers.get(id);
  if (!current?.controlId) return false;
  if (current.handoffInstanceId) {
    patch(id, {
      state:
        action === "pause"
          ? "paused"
          : action === "cancel"
            ? "cancelled"
            : "running",
    });
    return true;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  const accepted = await invoke<boolean>("control_download", {
    id: current.controlId,
    action,
  });
  const latest = transfers.get(id);
  if (
    accepted &&
    latest &&
    ["running", "paused", "cancelling"].includes(latest.state)
  )
    patch(id, {
      state:
        action === "pause"
          ? "paused"
          : action === "cancel"
            ? "cancelling"
            : "running",
    });
  return accepted;
}

export function dismissTransfer(id: number) {
  if (transfers.delete(id)) notify();
}

/** Start work without tying its lifetime or outcome to an open dialog. */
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
    window.dispatchEvent(
      new CustomEvent("native-download-error", {
        detail: getErrorMessage(cause),
      }),
    );
  });
}

export function invokeTransfer<T>(
  command: string,
  args: { request: object },
  title: string,
  initial: string,
  pack = false,
): Promise<T> {
  return trackTransfer(title, initial, async (update, transferId) => {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    patch(transferId, { kind: pack ? "pack" : "resource" });
    let stages: DownloadStage[] = [];
    if (!pack) {
      stages = [
        { id: "prepare_resource", label: initial, state: "active" },
        {
          id: "downloading_archive",
          label: "下载并校验资源文件",
          state: "queued",
          unit: "bytes",
        },
        {
          id: "installing_resource",
          label: "安装文件并记录结果",
          state: "queued",
        },
      ];
      update({ message: initial, stages });
    }
    const onProgress = new Channel<PackImportUpdate>((progress) => {
      const id = progress.phase;
      if (progress.phase === "started") {
        patch(transferId, { controlId: progress.transfer_id });
        return;
      }
      if (!pack && progress.phase === "downloading_archive")
        patch(transferId, { title: progress.name });
      if (id === "files_planned") {
        stages = stages.map(completeStage);
        if (progress.extract_overrides) {
          stages.push({
            id: "extracting_overrides",
            label: "解压整合包内的文件",
            state: "queued",
          });
        }
        if (progress.files) {
          stages.push({
            id: "processing_files",
            label: "下载和校验整合包文件",
            state: "queued",
            completed: 0,
            total: progress.files,
            unit: "files",
          });
        }
        if (progress.components) {
          stages.push(
            {
              id: "downloading_components",
              label: "下载整合包组件压缩包",
              state: "queued",
              completed: 0,
              total: progress.components,
              unit: "components",
            },
            {
              id: "extracting_components",
              label: "解压并合并整合包组件",
              state: "queued",
            },
          );
        }
        update({ message: "正在准备整合包文件", stages });
        return;
      }
      const details = describe(progress);
      const unit =
        id === "downloading_archive"
          ? "bytes"
          : id === "downloading_components"
            ? "components"
            : "files";
      const active: DownloadStage = {
        id,
        label: details.message,
        state: "active",
        completed: details.completed,
        total: details.total,
        unit,
      };
      const known = stages.some((stage) => stage.id === id);
      stages = stages.map((stage) =>
        stage.id === id
          ? active
          : stage.state === "active"
            ? completeStage(stage)
            : stage,
      );
      if (!known) stages.push(active);
      update({ ...details, stages });
    });
    const result = await invoke<T>(command, {
      ...args,
      onProgress,
    });
    if (!pack) return result;
    const instanceId = (result as ImportModpackResponse).instance.id;
    const completed = stages
      .filter((stage) => stage.state !== "queued")
      .map(completeStage);
    pendingPacks.set(instanceId, { id: transferId, title, stages: completed });
    update({
      message: "正在准备游戏安装任务",
      stages: completed,
      handoffInstanceId: instanceId,
    });
    return result;
  });
}

export function invokePackImport(
  command: "import_modpack" | "install_modpack",
  args: { request: object },
  title: string,
  initial: string,
) {
  return invokeTransfer<ImportModpackResponse>(
    command,
    args,
    title,
    initial,
    true,
  );
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useNativeTransferActivity() {
  return useSyncExternalStore(
    subscribe,
    () =>
      snapshot.find(
        (item) =>
          item.state === "running" ||
          item.state === "paused" ||
          item.state === "cancelling",
      ) ?? null,
  );
}

export function useNativeTransfers() {
  return useSyncExternalStore(subscribe, () => snapshot);
}

export async function awaitPackContinuation(instanceId: string) {
  const pack = pendingPacks.get(instanceId);
  if (!pack) return;
  while (transfers.get(pack.id)?.state === "paused") {
    await new Promise<void>((resolve) => {
      const listener = () => {
        listeners.delete(listener);
        resolve();
      };
      listeners.add(listener);
    });
  }
  if (transfers.get(pack.id)?.state === "cancelled")
    throw {
      code: "cancelled",
      message: "已取消后续安装，已导入的实例保留在游戏实例中。",
    };
}
