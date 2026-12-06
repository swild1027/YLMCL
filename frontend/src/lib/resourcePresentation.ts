import facts from "./catalogFacts.json";
const collator = new Intl.Collator("en", { numeric: true });
const count = new Intl.NumberFormat("zh-CN", {
  notation: "compact",
  maximumFractionDigits: 1,
});
const relative = new Intl.RelativeTimeFormat("zh-CN", { numeric: "auto" });

export const isReleaseGameVersion = (version: string) =>
  /^\d+(\.\d+)+$/.test(version);

export function gameVersions(versions: readonly string[] = []) {
  return [...new Set(versions)].sort(
    (a, b) =>
      Number(isReleaseGameVersion(b)) - Number(isReleaseGameVersion(a)) ||
      collator.compare(b, a),
  );
}

export const sourceLabel = (id: string) =>
  id === "modrinth-v2"
    ? "Modrinth"
    : id === "curseforge-v1"
      ? "CurseForge"
      : id;

export function downloadsLabel(downloads?: number) {
  return downloads === undefined ? "—" : count.format(downloads);
}

export function dateLabel(value?: string) {
  if (!value) return "—";
  const timestamp = new Date(value);
  const hours = Math.max(0, Math.floor((Date.now() - +timestamp) / 3_600_000));
  if (!Number.isFinite(hours)) return "—";
  if (hours === 0) return "刚刚";
  if (hours < 24) return relative.format(-hours, "hour");
  if (hours < 24 * 30) return relative.format(-Math.floor(hours / 24), "day");
  return timestamp.toLocaleDateString("zh-CN");
}

const loaderLabels: Record<string, string> = {
  fabric: "Fabric",
  forge: "Forge",
  neoforge: "NeoForge",
  quilt: "Quilt",
  liteloader: "LiteLoader",
  rift: "Rift",
  datapack: "数据包",
};
export const loaderLabel = (loader: string) => loaderLabels[loader] ?? loader;

const categoryLabels = new Map<string,string>(Object.entries(facts.categoryLabels));

export function projectTags(categories: readonly string[] = []) {
  return [...new Set(categories.flatMap((raw) => {
    const tag = raw.trim().toLowerCase();
    if (!tag) return [];
    const resolution = /^(?:x)?(\d+)x?$/.exec(tag);
    return [categoryLabels.get(tag) ?? (resolution ? resolution[1] + "x" : tag.replace(/[-_]+/g, " "))];
  }))];
}
