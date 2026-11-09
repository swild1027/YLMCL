import { useSyncExternalStore } from "react";
import type { DownloadStage } from "./downloadStages";
import type { ImportModpackResponse } from "./nativeInstancesGateway";

type PackImportUpdate =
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
}

export interface TransferActivity extends TransferProgress {
  title: string;
}

function describe(
  update: Exclude<PackImportUpdate, { phase: "files_planned" }>,
): TransferProgress {
  switch (update.phase) {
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
const transfers = new Map<symbol, TransferActivity>();
const pendingPackStages = new Map<string, DownloadStage[]>();
let installedPack: { jobId: string; stages: DownloadStage[] } | undefined;

export function bindPackStages(instanceId: string, jobId: string) {
  const stages = pendingPackStages.get(instanceId);
  pendingPackStages.delete(instanceId);
  installedPack = stages && { jobId, stages };
}

export function packStagesForJob(jobId: string) {
  return installedPack?.jobId === jobId ? installedPack.stages : [];
}

function completeStage(stage: DownloadStage): DownloadStage {
  return { ...stage, state: "done", completed: stage.total ?? stage.completed };
}

function notify() {
  listeners.forEach((listener) => listener());
}

export async function trackTransfer<T>(
  title: string,
  message: string,
  work: (update: (progress: TransferProgress) => void) => Promise<T>,
): Promise<T> {
  const id = Symbol();
  transfers.set(id, { title, message });
  notify();
  try {
    return await work((progress) => {
      if (!transfers.has(id)) return;
      transfers.set(id, { title, ...progress });
      notify();
    });
  } finally {
    transfers.delete(id);
    notify();
  }
}

export function invokePackImport(
  command: "import_modpack" | "install_modpack",
  args: { request: object },
  title: string,
  initial: string,
): Promise<ImportModpackResponse> {
  return trackTransfer(title, initial, async (update) => {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    let stages: DownloadStage[] = [];
    const onProgress = new Channel<PackImportUpdate>((progress) => {
      const id = progress.phase;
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
    const result = await invoke<ImportModpackResponse>(command, {
      ...args,
      onProgress,
    });
    pendingPackStages.set(
      result.instance.id,
      stages.filter((stage) => stage.state !== "queued").map(completeStage),
    );
    return result;
  });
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
    () => transfers.values().next().value ?? null,
  );
}
