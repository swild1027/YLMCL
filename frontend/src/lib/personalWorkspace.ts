import { useSyncExternalStore } from "react";
import type { CatalogSource } from "./downloadCenter";

export const BLUE_CAMP = "blue-camp";

export type Asset = { id: string; name: string };
export type Layout = {
  library: boolean;
  resources: boolean;
  order: "library" | "resources";
  note: string;
};
export type Workspace = {
  pictures: Asset[];
  picture: string;
  rotate: boolean;
  fit: "cover" | "contain";
  x: number;
  y: number;
  dim: number;
  blur: number;
  tracks: Asset[];
  volume: number;
  shuffle: boolean;
  autoplay: boolean;
  pauseInGame: boolean;
  title: string;
  titleAlign: "start" | "center";
  titleImage: string;
  hidden: string[];
  layout: Layout;
  homeMode: "preset" | "local" | "remote";
  homeUrl: string;
  catalog: CatalogSource;
  naming: "original" | "prefix" | "suffix";
  modTitle: "metadata" | "file";
  releases: boolean;
  snapshots: boolean;
  updates: boolean;
  announcements: "off" | "important" | "all";
  feed: string;
};
export const initialWorkspace: Workspace = {
  pictures: [],
  picture: "",
  rotate: false,
  fit: "cover",
  x: 50,
  y: 60,
  dim: 24,
  blur: 0,
  tracks: [],
  volume: 45,
  shuffle: false,
  autoplay: false,
  pauseInGame: true,
  title: "",
  titleAlign: "start",
  titleImage: "",
  hidden: [],
  layout: { library: true, resources: true, order: "library", note: "" },
  homeMode: "preset",
  homeUrl: "",
  catalog: "all",
  naming: "original",
  modTitle: "metadata",
  releases: false,
  snapshots: false,
  updates: false,
  announcements: "off",
  feed: "",
};
export const navigationChoices = [
  ["instances", "游戏实例"],
  ["download", "下载中心"],
  ["java", "Java 环境"],
  ["tools", "运行与诊断"],
  ["settings", "设置"],
] as const;
const key = "ylmcl:workbench:v2";
const isMap = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === "object" && !Array.isArray(v);
function text(v: unknown, max: number) {
  if (typeof v !== "string" || v.length > max) throw Error("文本超出格式限制");
  return v;
}
function number(v: unknown, lo: number, hi: number) {
  if (typeof v !== "number" || !Number.isFinite(v) || v < lo || v > hi)
    throw Error("数值超出范围");
  return v;
}
function bool(v: unknown) {
  if (typeof v !== "boolean") throw Error("无效的开关值");
  return v;
}
function one<T extends string>(v: unknown, values: readonly T[]): T {
  if (!values.includes(v as T)) throw Error("不支持的选项：" + String(v));
  return v as T;
}
export function httpsAddress(value: unknown) {
  const raw = text(value, 2048).trim();
  if (!raw) return "";
  const u = new URL(raw);
  if (u.protocol !== "https:" || u.username || u.password)
    throw Error("请输入不含账号密码的 HTTPS 地址");
  return u.href;
}
function assets(v: unknown): Asset[] {
  if (!Array.isArray(v) || v.length > 100) throw Error("素材数量超出范围");
  return v.map((a) => {
    if (!isMap(a) || !/^[-\w]{1,100}$/.test(text(a.id, 100)))
      throw Error("无效素材编号");
    return { id: text(a.id, 100), name: text(a.name, 255) };
  });
}
export function parseLayout(v: unknown): Layout {
  if (!isMap(v)) throw Error("无效的首页布局");
  return {
    library: bool(v.library),
    resources: bool(v.resources),
    order: one(v.order, ["library", "resources"]),
    note: text(v.note ?? "", 240),
  };
}
export function parseWorkspace(v: unknown): Workspace {
  if (!isMap(v)) throw Error("不是启动器偏好");
  const a = { ...initialWorkspace, ...v };
  if (!Array.isArray(a.hidden) || a.hidden.length > 5)
    throw Error("无效导航项");
  return {
    pictures: assets(a.pictures),
    picture: text(a.picture, 100),
    rotate: bool(a.rotate),
    fit: one(a.fit, ["cover", "contain"]),
    x: number(a.x, 0, 100),
    y: number(a.y, 0, 100),
    dim: number(a.dim, 0, 85),
    blur: number(a.blur, 0, 16),
    tracks: assets(a.tracks),
    volume: number(a.volume, 0, 100),
    shuffle: bool(a.shuffle),
    autoplay: bool(a.autoplay),
    pauseInGame: bool(a.pauseInGame),
    title: text(a.title, 48),
    titleAlign: one(a.titleAlign, ["start", "center"]),
    titleImage: text(a.titleImage, 100),
    hidden: a.hidden.map((x) =>
      one(
        x,
        navigationChoices.map(([id]) => id),
      ),
    ),
    layout: parseLayout(a.layout),
    homeMode: one(a.homeMode, ["preset", "local", "remote"]),
    homeUrl: httpsAddress(a.homeUrl),
    catalog: one(a.catalog, ["modrinth-v2", "curseforge-v1", "all"]),
    naming: one(a.naming, ["original", "prefix", "suffix"]),
    modTitle: one(a.modTitle, ["metadata", "file"]),
    releases: bool(a.releases),
    snapshots: bool(a.snapshots),
    updates: bool(a.updates),
    announcements: one(a.announcements, ["off", "important", "all"]),
    feed: httpsAddress(a.feed),
  };
}
let saved = initialWorkspace;
export function loadWorkspace() {
  try {
    const raw = localStorage.getItem(key);
    saved = raw ? parseWorkspace(JSON.parse(raw)) : initialWorkspace;
  } catch {
    saved = initialWorkspace;
  }
}
loadWorkspace();
const listeners = new Set<() => void>();
const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
};
export const getWorkspace = () => saved;
export function setWorkspace(patch: Partial<Workspace>) {
  const next = parseWorkspace({ ...saved, ...patch });
  localStorage.setItem(key, JSON.stringify(next));
  saved = next;
  listeners.forEach((fn) => fn());
}
export function useWorkspace() {
  return useSyncExternalStore(subscribe, getWorkspace);
}
if (typeof window !== "undefined")
  window.addEventListener("storage", (e) => {
    if (e.key === key) {
      loadWorkspace();
      listeners.forEach((fn) => fn());
    }
  });
export function layoutDocument(v: unknown) {
  if (!isMap(v) || v.format !== "ylmcl-home/1")
    throw Error("需要 ylmcl-home/1 布局文件");
  return parseLayout(v.layout);
}
