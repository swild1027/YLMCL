import { useEffect, useState } from "react";
import { getErrorMessage } from "./gateway";
import {
  nativeVersions,
  startNativeVersionDiscovery,
  type VersionScanStatus,
} from "./nativeVersionsGateway";

export function useNativeVersionScan(
  onSettled: () => void,
  notify: (message: string) => void,
) {
  const [scanId, setScanId] = useState("");
  const [status, setStatus] = useState<VersionScanStatus>();
  const [error, setError] = useState("");
  const [cancelling, setCancelling] = useState(false);

  useEffect(() => {
    let active = true;
    void startNativeVersionDiscovery().then(
      (id) => {
        if (active && id) setScanId((current) => current || id);
      },
      (cause) => {
        if (!active) return;
        setError(getErrorMessage(cause));
        notify("首次扫描未能启动，可在游戏实例中手动重试。");
      },
    );
    return () => {
      active = false;
    };
  }, [notify]);

  useEffect(() => {
    if (!scanId) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;

    async function poll() {
      try {
        const result = await nativeVersions.status(scanId);
        if (!active) return;
        setStatus(result);
        if (result.state === "scanning") {
          timer = setTimeout(poll, 750);
          return;
        }
        onSettled();
      } catch (cause) {
        if (!active) return;
        setError(getErrorMessage(cause));
      }
      setScanId("");
      setCancelling(false);
    }

    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [onSettled, scanId]);

  async function start(includeFixedVolumes: boolean) {
    const result = await nativeVersions.start(includeFixedVolumes);
    setError("");
    setStatus(undefined);
    setScanId(result.scan_id);
  }

  async function cancel() {
    setCancelling(true);
    try {
      await nativeVersions.cancel(scanId);
    } catch (cause) {
      setCancelling(false);
      throw cause;
    }
  }

  return { status, error, running: Boolean(scanId), cancelling, start, cancel };
}

export type NativeVersionScan = ReturnType<typeof useNativeVersionScan>;
