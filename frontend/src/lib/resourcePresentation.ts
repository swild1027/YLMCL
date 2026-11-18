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

const categoryLabels = new Map(Object.entries({
  adventure: "冒险",
  combat: "战斗",
  decoration: "装饰",
  decorative: "装饰",
  economy: "经济",
  equipment: "装备",
  food: "食物",
  "game-mechanics": "游戏机制",
  library: "支持库",
  "api-and-library": "支持库",
  "library-api": "支持库",
  "map-information": "地图信息",
  "mc-miscellaneous": "杂项",
  "mc-food": "食物",
  "server-utility": "服务端工具",
  cosmetic: "外观",
  magic: "魔法",
  management: "管理",
  minigame: "小游戏",
  mobs: "生物",
  optimization: "性能优化",
  performance: "性能优化",
  social: "社交",
  storage: "存储",
  technology: "科技",
  "world-gen": "世界生成",
  worldgen: "世界生成",
  utility: "实用",
  "utility-qol": "实用",
  transportation: "交通",
  multiplayer: "多人",
  lightweight: "轻量",
  hardcore: "硬核",
  "hardcore-questing": "硬核",
  quests: "任务",
  exploration: "探索",
  "small-light": "轻量",
  "large-sized": "大型",
  "ftb-official-pack": "FTB 官方",
  "vanilla-like": "原版风",
  "vanilla-plus": "原版增强",
  "vanilla-enhancing": "原版增强",
  realistic: "写实风",
  simplistic: "简洁风",
  themed: "主题",
  tweaks: "微调",
  cursed: "恶搞",
  models: "含模型",
  animated: "动态效果",
  animation: "动态效果",
  fonts: "字体",
  gui: "界面",
  locale: "语言",
  language: "语言",
  modded: "模组兼容",
  "mod-support": "模组兼容",
  entities: "实体",
  blocks: "方块",
  items: "物品",
  audio: "音效",
  atmosphere: "氛围",
  fantasy: "奇幻",
  cartoon: "卡通",
  shadows: "阴影",
  reflections: "反射",
  bloom: "泛光",
  pathtracing: "路径追踪",
}));

export function projectTags(categories: readonly string[] = []) {
  return [...new Set(categories.flatMap((raw) => {
    const tag = raw.trim().toLowerCase();
    if (!tag) return [];
    const resolution = /^(?:x)?(\d+)x?$/.exec(tag);
    return [categoryLabels.get(tag) ?? (resolution ? resolution[1] + "x" : tag.replace(/[-_]+/g, " "))];
  }))];
}
