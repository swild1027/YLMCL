import { useCallback, useEffect, useState } from "react";
import { getErrorMessage } from "./gateway";
import { nativeInstanceStore } from "./nativeInstanceStore";
import { nativeTransport, type JobStatusSnapshot } from "./tauriGateway";

const phaseText: Record<string, string> = {
  preparing: "读取游戏版本与加载器清单",
  installing_loader: "准备加载器依赖并运行安装程序",
  recovering: "检查上次中断的安装",
  planning: "核对现有文件与安装清单",
  transaction_open: "准备安装目录",
  resolving_sidecars: "获取依赖文件的校验值",
  downloading: "下载和校验游戏文件",
  hydrating_assets: "整理游戏音效、语言与纹理资源",
  staging: "下载、校验并写入游戏文件",
  extracting_natives: "解压本机运行库",
  staging_marker: "生成版本与启动配置",
  committing: "提交安装并更新实例",
  succeeded: "正在确认安装结果",
  retrying: "重试未完成的文件",
  aborting: "正在清理未完成的安装",
  aborted: "正在确认取消结果",
  failed: "正在确认失败原因",
};

export function installPhase(snapshot: JobStatusSnapshot | null) {
  if (!snapshot) return "正在读取安装状态";
  if (snapshot.state === "committed") return "安装完成，可以启动";
  if (snapshot.state === "failed") return "安装失败";
  if (snapshot.state === "cancelled") return "安装已取消";
  return phaseText[snapshot.activity?.phase ?? ""] ?? "安装进行中";
}

export function formatTransferRate(bytesPerSecond: number) {
  if (bytesPerSecond >= 1024 ** 2)
    return `${(bytesPerSecond / 1024 ** 2).toFixed(1)} MiB/s`;
  if (bytesPerSecond >= 1024)
    return `${(bytesPerSecond / 1024).toFixed(1)} KiB/s`;
  return `${Math.round(bytesPerSecond)} B/s`;
}

export function useNativeInstallActivity(jobId: string) {
  const [reading, setReading] = useState<{
    jobId: string;
    snapshot: JobStatusSnapshot | null;
    speed: number | null;
    error: string;
  }>({ jobId: "", snapshot: null, speed: null, error: "" });
  const [refreshKey, setRefreshKey] = useState(0);
  const refresh = useCallback(() => setRefreshKey((key) => key + 1), []);
  useEffect(() => {
    if (!jobId) return;
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    let previous: { at: number; bytes: number } | undefined;
    let speed: number | null = null;
    const read = async () => {
      try {
        const snapshot = await nativeTransport.status(jobId);
        if (closed) return;
        const bytes = snapshot.activity?.network_bytes;
        const at = performance.now();
        if (bytes !== undefined && (!previous || at - previous.at >= 900)) {
          if (previous) {
            speed = Math.max(
              0,
              ((bytes - previous.bytes) * 1000) / (at - previous.at),
            );
          }
          previous = { at, bytes };
        }
        setReading({
          jobId,
          snapshot,
          speed: snapshot.state === "running" ? speed : null,
          error: "",
        });
        if (snapshot.state === "running") timer = setTimeout(read, 350);
        if (snapshot.state === "committed")
          void nativeInstanceStore.refresh().catch(() => {});
      } catch (error) {
        if (closed) return;
        setReading((current) => ({
          jobId,
          snapshot: current.jobId === jobId ? current.snapshot : null,
          speed: null,
          error: getErrorMessage(error),
        }));
      }
    };
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, [jobId, refreshKey]);
  return reading.jobId === jobId
    ? { ...reading, refresh }
    : { jobId, snapshot: null, speed: null, error: "", refresh };
}
