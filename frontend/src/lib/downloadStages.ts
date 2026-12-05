import type { DownloadTaskSnapshot, DownloadTaskSummary } from "./nativeDownloadTasks";

export interface DownloadStage {
  id: string;
  label: string;
  state: "done" | "active" | "paused" | "queued" | "incomplete";
  completed?: number;
  total?: number;
  unit?: "files" | "steps" | "bytes" | "components";
}

export const downloadFileRoles: Record<string, string> = {
  client: "游戏本体",
  library: "运行库",
  native: "本机运行库",
  asset_index: "资源索引",
  asset_object: "准备游戏资源（音效、语言与纹理）",
  asset_mapping: "整理本地资源路径",
  logging: "日志配置",
};

export function formatProgressPercent(completed: number, total: number) {
  const percent = Math.floor((completed / total) * 1000) / 10;
  return completed > 0 && percent === 0 ? "<0.1%" : `${percent}%`;
}

const stageLabels: Record<string, string> = {
  extracting_java: "解压并检查 Java 环境",
  waiting_for_install: "等待前一个游戏安装完成",
  preparing: "准备下载与安装",
  installing_loader: "安装 Forge / NeoForge 加载器",
  recovering: "检查上次中断的安装",
  planning: "核对现有文件与安装清单",
  transaction_open: "准备安装目录",
  resolving_sidecars: "获取依赖文件的校验值",
  downloading: "获取资源索引",
  hydrating_assets: "整理资源清单",
  staging: "正在准备游戏文件",
  extracting_natives: "解压本机运行库",
  staging_marker: "生成版本与启动配置",
  committing: "提交安装并更新实例",
  retrying: "重试未完成的文件",
  resolving_source: "获取文件和来源信息",
  reading_manifest: "读取整合包清单",
  resolving_dependencies: "解析整合包依赖",
  downloading_archive: "下载并校验压缩包或资源文件",
  extracting_overrides: "解压整合包内的文件",
  processing_files: "下载和校验整合包文件",
  downloading_components: "下载组件压缩包",
  extracting_components: "解压并合并组件",
  installing_resource: "安装文件并记录结果",
  succeeded: "确认安装结果",
  aborting: "清理未完成的安装",
  aborted: "确认取消结果",
  failed: "确认失败原因",
  prefetching: "预取已确定的游戏文件",
};
export function stageLabel(id: string) {
  return stageLabels[id] ?? downloadFileRoles[id] ?? id;
}
// Describe local work only; a network phase with no file count is not
// evidence that installation or verification has started.
export function localPhaseLabel(phase: string, kind: string): string {
  switch (phase) {
    case "staging": return "正在准备文件";
    case "committing": return kind === "url" ? "正在保存文件" : "正在提交安装";
    case "extracting_java": case "extracting_natives": case "extracting_components":
    case "extracting_overrides": return "正在解压";
    case "installing_loader": case "installing_resource": return "正在安装";
    case "staging_marker": return "正在保存配置";
    case "planning": case "reading_manifest": case "hydrating_assets": return "正在核对清单";
    case "processing_files": return "正在处理文件";
    default: return kind === "url" ? "等待校验与保存" : "等待文件就绪";
  }
}
function taskStageLabel(task: DownloadTaskSummary, id: string) {
  if (task.kind === "java") {
    if (id === "downloading") return "下载并校验 Java";
    if (id === "committing") return "保存 Java 环境";
  }
  if (task.kind === "url") {
    if (id === "preparing") return "准备下载";
    if (id === "downloading") return "获取文件";
    if (id === "committing") return "保存文件";
  }
  return stageLabel(id);
}
export function taskStages(task: DownloadTaskSnapshot): DownloadStage[] {
  return task.stages.map((stage) => ({
    id: stage.id,
    label: taskStageLabel(task, stage.id),
    state:
      stage.state === "waiting"
        ? "queued"
        : stage.state === "active" && task.state === "paused"
          ? "paused"
          : stage.state,
    completed: stage.completed ?? undefined,
    total: stage.total ?? undefined,
    unit: stage.unit ?? undefined,
  }));
}
export function taskPhase(task: DownloadTaskSummary & { can_retry?: boolean }): string {
  switch (task.state) {
    case "succeeded":
      return "已完成";
    case "failed":
      return "任务失败";
    case "cancelled":
      return "任务已取消";
    case "requires_resume":
      return task.kind === "url" && !task.can_retry
        ? "执行已中断，请重新提供地址"
        : "执行已中断，可继续未完成的内容";
    case "paused":
      return "已请求暂停 · 等待当前写入停止";
    case "cancelling":
      return "正在停止写入并清理";
    default:
      return taskStageLabel(task, task.phase);
  }
}

export function formatTransferSize(bytes: number) {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GiB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MiB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${Math.round(bytes)} B`;
}

export function formatTransferRate(bytesPerSecond: number) {
  return `${formatTransferSize(bytesPerSecond)}/s`;
}

/** Older task results have no tail sample. A prefetched file has no batch
 * pickup timestamp; missing data must not look like a zero-duration wait. */
export function downloadTailNotes(result: unknown): string[] {
  if (!result || typeof result !== "object" || !("tail_transfers" in result)
    || !Array.isArray(result.tail_transfers)) return [];
  const duration = (ms: unknown) => typeof ms === "number" && Number.isFinite(ms) && ms >= 0
    ? (ms < 1000 ? ms + " ms" : (ms / 1000).toFixed(1) + " s") : null;
  return result.tail_transfers.slice(0, 8).flatMap(row => {
    if (!row || typeof row.name !== "string") return [];
    const first = duration(row.first_byte_ms), body = duration(row.body_ms), publish = duration(row.publish_ms);
    if (!first || !body || !publish) return [];
    const picked = duration(row.picked_after_ms), wait = duration(row.before_request_ms);
    const setup = picked && wait ? "批次开始后 " + picked + " 选中，请求前 " + wait : "预取";
    return [row.name + (typeof row.host === "string" ? " · " + row.host : "") + "：" + setup
      + (row.switched_slow_tail === true ? "；曾因慢速换源" : "")
      + "；请求至首个数据块 " + first + "，首末数据块间隔 " + body + "，末块至校验发布 " + publish];
  });
}
