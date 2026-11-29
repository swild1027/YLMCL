import { useEffect, useRef, useState } from "react";
import { getErrorMessage } from "./gateway";

export function droppedModpack(paths: string[]): string {
  if (paths.length !== 1) throw new Error("一次只能拖入一个整合包文件。");
  const path = paths[0].trim();
  if (!/^(?:[A-Za-z]:[\\/]|\\\\)/.test(path))
    throw new Error("请拖入本地文件，不能使用链接或相对路径。");
  if (!/\.(?:mrpack|zip|json)$/i.test(path))
    throw new Error("请选择本地 .mrpack、.zip 整合包或 .json 分发清单。");
  return path;
}

export function useNativeModpackDrop(
  enabled: boolean,
  onDrop: (path: string) => void,
  notify: (message: string) => void,
) {
  const [dragging, setDragging] = useState(false);
  const currentDrop = useRef(onDrop);
  const currentNotify = useRef(notify);
  currentDrop.current = onDrop;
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
          try {
            currentDrop.current(droppedModpack(event.payload.paths));
          } catch (cause) {
            currentNotify.current(getErrorMessage(cause));
          }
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
  return { dragging };
}
