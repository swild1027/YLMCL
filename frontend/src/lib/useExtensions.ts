import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

export function useExtensions(native: boolean) {
  const [installedExtensions, setInstalledExtensions] = useState<string[]>([]);
  const [ready, setReady] = useState(!native);
  const [busy, setBusy] = useState<"pick" | "load" | "remove" | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const operation = useRef(false);

  useEffect(() => {
    if (!native) return;
    let cancelled = false;
    void invoke<{ installed: boolean }>("suite_info")
      .then(({ installed }) => {
        if (!cancelled)
          setInstalledExtensions(installed ? ["server-suite"] : []);
      })
      .catch((reason) => {
        if (!cancelled) setError(String(reason));
      })
      .finally(() => {
        if (!cancelled) setReady(true);
      });
    return () => {
      cancelled = true;
    };
  }, [native]);

  async function install() {
    if (!native || !ready || operation.current) return false;
    operation.current = true;
    setError("");
    setNotice("");
    setBusy("pick");
    try {
      const path = await invoke<string | null>("suite_pick", {
        kind: "package",
      });
      if (!path) return false;
      setBusy("load");
      // Start verification immediately and keep the loading state legible.
      const [result] = await Promise.allSettled([
        invoke("suite_install_local", { path }),
        new Promise<void>((resolve) => setTimeout(resolve, 1200)),
      ]);
      if (result.status === "rejected") throw result.reason;
      setInstalledExtensions(["server-suite"]);
      return true;
    } catch (reason) {
      setError(String(reason));
      return false;
    } finally {
      operation.current = false;
      setBusy(null);
    }
  }

  async function deactivate() {
    if (!native || !ready || operation.current) return false;
    operation.current = true;
    setError("");
    setNotice("");
    setBusy("remove");
    try {
      await invoke("suite_deactivate");
      setInstalledExtensions([]);
      setNotice("套件已停用。服务器、世界与备份保留。");
      return true;
    } catch (reason) {
      setError(String(reason));
      return false;
    } finally {
      operation.current = false;
      setBusy(null);
    }
  }

  return { installedExtensions, ready, busy, error, notice, install, deactivate };
}
