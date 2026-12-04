const channels: Record<string, string> = {
  release: "正式版",
  snapshot: "测试版 · 快照",
  beta: "测试版 · Beta",
  alpha: "测试版 · Alpha",
  historical: "历史版本",
  old_beta: "历史测试版 · Beta",
  old_alpha: "历史预览版 · Alpha",
  special: "特殊版本",
};
export function releaseType(channel?: string) {
  return channels[channel ?? ""] ?? "发行类型未提供";
}
export function publishedDate(value?: string) {
  if (!value || !Number.isFinite(Date.parse(value))) return "发布时间未提供";
  return `发布于 ${new Date(value).toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  })}`;
}
export default function VersionFacts({
  published,
  channel,
}: {
  published?: string;
  channel?: string;
}) {
  return (
    <span className="version-facts">
      <span className="release-channel" data-channel={channel}>{releaseType(channel)}</span>
      <time dateTime={published || undefined}>{publishedDate(published)}</time>
    </span>
  );
}
