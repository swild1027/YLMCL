import type { JobEventDto } from "./tauriGateway";

// Presentation-only text for one job-channel message. The backend owns the
// event vocabulary; this module only names the fields it already emits.
export function describeJobEvent(message: JobEventDto): string {
  switch (message.kind) {
    case "progress": {
      const event = message.event;
      if (event.event === "installer_step") return describeInstallerStep(event);
      return String(event.event ?? "progress");
    }
    case "progress_dropped":
      return `丢弃了 ${message.dropped} 条中间进度（有界采样）`;
    case "finished":
      switch (message.outcome.state) {
        case "succeeded":
          return "已提交（succeeded）";
        case "cancelled":
          return "已取消（cancelled）";
        case "failed":
          return `失败：${message.outcome.error.message}`;
      }
  }
}

function describeInstallerStep(event: Record<string, unknown>): string {
  const index = count(event.index);
  const total = count(event.total);
  const tool =
    typeof event.tool === "string" && event.tool.trim()
      ? event.tool
      : "安装器工具";
  const outputs = count(event.outputs);
  const ran = event.ran === true ? "已运行" : "已跳过（产物已有效）";
  const truncated = event.output_truncated === true ? " · 输出已截断" : "";
  const position = total > 0 ? `步骤 ${index}/${total}` : `步骤 ${index}`;
  const produced = outputs > 0 ? ` · 产物 ${outputs}` : "";
  return `${position} · ${tool} · ${ran}${produced}${truncated}`;
}

function count(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
    ? value
    : 0;
}
