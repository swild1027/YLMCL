import type { ResourceSource } from "./acquisition";

export type CatalogSource = "all" | ResourceSource;

export function catalogLanes(source: CatalogSource): ResourceSource[] {
  return source === "all" ? ["modrinth-v2", "curseforge-v1"] : [source];
}

export const downloadCategories = [
  ["game", "游戏"],
  ["mod", "模组"],
  ["modpack", "整合包"],
  ["shader", "光影包"],
  ["resourcepack", "材质包"],
  ["datapack", "数据包"],
  ["tasks", "任务"],
] as const;
export type DownloadCategory = (typeof downloadCategories)[number][0];
export function parseDownloadHash(hash: string): {
  category: DownloadCategory;
  instance: string;
  task?: string;
} {
  const [path, query = ""] = hash.replace(/^#/, "").split("?", 2);
  const params = new URLSearchParams(query);
  const requested = params.get("category");
  const category = downloadCategories.some(([id]) => id === requested)
    ? (requested as DownloadCategory)
    : path === "downloads"
      ? "tasks"
      : path === "resources"
        ? "mod"
        : "game";
  const task = category === "tasks" ? params.get("task") : null;
  return { category, instance: params.get("instance") ?? "", ...(task ? { task } : {}) };
}

export function downloadTaskHash(task: string) {
  const params = new URLSearchParams({ category: "tasks" });
  if (task) params.set("task", task);
  return "download?" + params.toString();
}
export function downloadHash(
  category: DownloadCategory,
  instance = "",
): string {
  const params = new URLSearchParams({ category });
  if (instance) params.set("instance", instance);
  return "download?" + params.toString();
}
