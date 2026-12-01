import type { ResourceReceipt } from "./nativeResourceGateway";

export type ReceiptTarget = Pick<
  ResourceReceipt,
  "instance_id" | "receipt_id" | "relative_path" | "file_name"
>;

export function receiptFromResult(
  result: unknown,
  instanceId: string,
): ReceiptTarget | null {
  if (!result || typeof result !== "object" || !("receipt" in result))
    return null;
  const r = result.receipt;
  if (
    !r ||
    typeof r !== "object" ||
    !("instance_id" in r) ||
    r.instance_id !== instanceId ||
    !("receipt_id" in r) ||
    typeof r.receipt_id !== "string" ||
    !r.receipt_id ||
    !("file_name" in r) ||
    typeof r.file_name !== "string" ||
    !("relative_path" in r) ||
    typeof r.relative_path !== "string"
  )
    return null;
  return {
    instance_id: instanceId,
    receipt_id: r.receipt_id,
    file_name: r.file_name,
    relative_path: r.relative_path,
  };
}

export function resourceNextStep(path: string) {
  const parts = path.replaceAll("\\", "/").split("/");
  switch (parts.at(-2)?.toLowerCase()) {
    case "mods":
      return "文件已写入 Mod 目录，下次启动时由加载器读取。";
    case "shaderpacks":
      return "文件已写入光影目录，仍需在游戏的光影设置中选择。";
    case "resourcepacks":
      return "文件已写入材质包目录，仍需在游戏的资源包设置中启用。";
    case "datapacks":
      return (
        "文件已写入世界「" +
        (parts.at(-3) ?? "") +
        "」；请在该世界中确认数据包状态。"
      );
    default:
      return "文件已写入实例，可以对照安装记录核对位置。";
  }
}

export function diagnosticsHash(id: string, attempt?: string) {
  const params = new URLSearchParams({ instance: id });
  if (attempt) params.set("attempt", attempt);
  return "tools?" + params;
}

export type CommandScope = "global" | "instance";
export function failedCommandScope(message?: string): CommandScope | undefined {
  if (message?.startsWith("instance pre-launch: ")) return "instance";
  if (message?.startsWith("global pre-launch: ")) return "global";
}
