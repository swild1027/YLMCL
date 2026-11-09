import { useSyncExternalStore } from "react";

type PackImportUpdate =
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
}

export interface TransferActivity extends TransferProgress {
  title: string;
}

function describe(update: PackImportUpdate): TransferProgress {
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

export function invokePackImport<T>(
  command: "import_modpack" | "install_modpack",
  args: { request: object },
  title: string,
  initial: string,
): Promise<T> {
  return trackTransfer(title, initial, async (update) => {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    const onProgress = new Channel<PackImportUpdate>((progress) =>
      update(describe(progress)),
    );
    return invoke<T>(command, { ...args, onProgress });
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
