import { useEffect, useRef, useState } from "react";
import { nativeInstanceStore } from "./nativeInstanceStore";
import { getErrorMessage } from "./gateway";

export function droppedModpack(paths: string[]): string {
  if (paths.length !== 1) throw new Error("一次只能拖入一个整合包文件。");
  const path = paths[0].trim();
  if (!/^(?:[A-Za-z]:[\\/]|\\\\)/.test(path))
    throw new Error("请拖入本地文件，不能使用链接或相对路径。");
  if (!/\.(?:mrpack|zip)$/i.test(path))
    throw new Error(
      "请选择本地 .mrpack 或 .zip 整合包文件，不能使用链接或其他文件。",
    );
  return path;
}

export function useNativeModpackDrop(
  enabled: boolean,
  onStart: () => void,
  onJob: (id: string) => void,
  notify: (message: string) => void,
) {
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const running = useRef(false);
  const currentStart = useRef(onStart);
  const currentJob = useRef(onJob);
  const currentNotify = useRef(notify);
  currentJob.current = onJob;
  currentStart.current = onStart;
  currentNotify.current = notify;
  useEffect(() => {
    if (!enabled || !("__TAURI_INTERNALS__" in window)) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const preventNavigation = (event: DragEvent) => event.preventDefault();
    window.addEventListener("dragover", preventNavigation);
    window.addEventListener("drop", preventNavigation);
    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          if (disposed) return;
          if (event.payload.type === "enter") setDragging(true);
          if (event.payload.type === "leave") setDragging(false);
          if (event.payload.type !== "drop") return;
          setDragging(false);
          const paths = event.payload.paths;
          if (running.current) {
            currentNotify.current("已有整合包正在导入，请等当前导入请求完成。");
            return;
          }
          running.current = true;
          setBusy(true);
          void (async () => {
            try {
              const path = droppedModpack(paths);
              currentStart.current();
              const result = await nativeInstanceStore.importAndInstall(path);
              currentNotify.current(
                `已导入 ${result.imported.instance.name}，正在进入安装任务。`,
              );
              currentJob.current(result.jobId);
            } catch (cause) {
              currentNotify.current(
                `整合包未能进入安装：${getErrorMessage(cause)}`,
              );
            } finally {
              if (!disposed) setBusy(false);
              running.current = false;
            }
          })();
        }),
      )
      .then((cleanup) => {
        if (disposed) cleanup();
        else unlisten = cleanup;
      })
      .catch((cause) => {
        if (!disposed)
          currentNotify.current(`原生拖放未能启用：${getErrorMessage(cause)}`);
      });
    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("dragover", preventNavigation);
      window.removeEventListener("drop", preventNavigation);
    };
  }, [enabled]);
  return { dragging, busy };
}
