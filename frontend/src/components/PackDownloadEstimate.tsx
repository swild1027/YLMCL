import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getErrorMessage } from "../lib/gateway";

type Cost = {
  installed_bytes: number;
  cache_bytes: number;
  estimated_donor_bytes: number;
  estimated_network_bytes: number;
  unknown_sizes: number;
  unresolved: string[];
};
const size = (bytes: number) =>
  bytes < 1024
    ? bytes + " B"
    : bytes < 1048576
      ? (bytes / 1024).toLocaleString("zh-CN", { maximumFractionDigits: 1 }) +
        " KiB"
      : (bytes / 1048576).toLocaleString("zh-CN", {
          maximumFractionDigits: 1,
        }) + " MiB";

export default function PackDownloadEstimate({ archive }: { archive: string }) {
  const [cost, setCost] = useState<Cost>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function estimate() {
    setBusy(true);
    setError("");
    try {
      const reply = await invoke<{ kind: string; value: Cost }>("player_tool", {
        request: { op: "pack_cost", archive },
      });
      if (reply.kind !== "cost") throw new Error("无法估算此整合包。");
      setCost(reply.value);
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="pack-network-estimate">
      {cost ? (
        <>
          <strong>已知内容预计下载 {size(cost.estimated_network_bytes)}</strong>
          <p>
            本机已有 {size(cost.installed_bytes + cost.cache_bytes)} ·
            预计可借用 {size(cost.estimated_donor_bytes)}
          </p>
          <small>
            仅计算包内成员，不含游戏本体、Java 和加载器。
            {cost.unknown_sizes || cost.unresolved.length
              ? "还有未确定的项目，总量可能更大。"
              : ""}
          </small>
        </>
      ) : (
        <button
          type="button"
          className="text-button"
          disabled={busy}
          onClick={() => void estimate()}
        >
          {busy
            ? "正在核对已知文件…"
            : error
              ? "重新估算包内下载量"
              : "估算包内下载量"}
        </button>
      )}
      {error && <p role="status">{error}</p>}
    </div>
  );
}
