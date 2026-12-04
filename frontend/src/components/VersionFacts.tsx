const channels: Record<string, string> = {
  release: "正式版",
  snapshot: "测试版 · 快照",
  beta: "测试版 · Beta",
  alpha: "测试版 · Alpha",
  historical: "历史版本",
  special: "特殊版本",
};
export function releaseType(channel?: string) {
  return channels[channel ?? ""] ?? "发行类型未知";
}
export function publishedDate(value?: string) {
  if (!value || !Number.isFinite(Date.parse(value))) return "发布时间未知";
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
  omitMissing = false,
}: {
  published?: string;
  channel?: string;
  omitMissing?: boolean;
}) {
  const hasChannel = !omitMissing || !!channels[channel ?? ""];
  const hasDate = !omitMissing || !!published && Number.isFinite(Date.parse(published));
  if (!hasChannel && !hasDate) return null;
  return (
    <span className="version-facts">
      {hasChannel && <span className="release-channel" data-channel={channel}>
        {releaseType(channel)}
      </span>}
      {hasDate && <time dateTime={published || undefined}>{publishedDate(published)}</time>}
    </span>
  );
}
