import { invoke } from "@tauri-apps/api/core";
import { getWorkspace, httpsAddress } from "./personalWorkspace";
export type NewsItem = {
  id: string;
  kind: string;
  title: string;
  detail: string;
};
export async function remoteJson(url: string): Promise<unknown> {
  return invoke("read_workspace_feed", { address: httpsAddress(url) });
}
function semver(s: string) {
  const m =
    /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(s);
  if (!m) throw Error("发行版本号不是有效的三段版本");
  return { core: m.slice(1, 4).map(Number), pre: m[4]?.split(".") ?? [] };
}
export function newer(candidate: string, current: string) {
  const a = semver(candidate),
    b = semver(current);
  for (let i = 0; i < 3; i++)
    if (a.core[i] !== b.core[i]) return a.core[i] > b.core[i];
  if (!a.pre.length || !b.pre.length) return !a.pre.length && !!b.pre.length;
  for (let i = 0; i < Math.max(a.pre.length, b.pre.length); i++) {
    const x = a.pre[i],
      y = b.pre[i];
    if (x === y) continue;
    if (x === undefined || y === undefined) return x !== undefined;
    const xn = /^\d+$/.test(x),
      yn = /^\d+$/.test(y);
    return xn && yn ? Number(x) > Number(y) : xn !== yn ? !xn : x > y;
  }
  return false;
}
async function latestGame(): Promise<NewsItem[]> {
  const result = await invoke<{
    versions: { id: string; kind: string; released: string }[];
  }>("list_versions");
  if (!Array.isArray(result.versions) || !result.versions.length)
    throw Error("游戏版本清单为空");
  const p = getWorkspace();
  const out: NewsItem[] = [];
  for (const [kind, enabled, label] of [
    ["release", p.releases, "Minecraft 正式版"],
    ["snapshot", p.snapshots, "Minecraft 快照"],
  ] as const) {
    if (!enabled) continue;
    const latest = result.versions
      .filter((v) => v.kind === kind)
      .sort((a, b) => Date.parse(b.released) - Date.parse(a.released))[0];
    if (latest)
      out.push({
        kind,
        id: latest.id,
        title: label + " · " + latest.id,
        detail: latest.released,
      });
  }
  return out;
}
async function edition(): Promise<NewsItem[]> {
  const p = getWorkspace();
  if (!p.feed) return [];
  const data = (await remoteJson(p.feed)) as {
    format?: string;
    version?: string;
    announcements?: {
      id: string;
      title: string;
      text: string;
      important?: boolean;
    }[];
  };
  if (data?.format !== "ylmcl-notices/1")
    throw Error("需要 ylmcl-notices/1 发行清单");
  const out: NewsItem[] = [];
  if (p.updates) {
    if (typeof data.version !== "string") throw Error("发行清单缺少版本");
    const { getVersion } = await import("@tauri-apps/api/app");
    const current = await getVersion();
    out.push({
      kind: "launcher",
      id: data.version,
      title: newer(data.version, current)
        ? "启动器有新版 · " + data.version
        : "订阅源未提供更新版本",
      detail: "本机 " + current + " · 订阅源 " + data.version,
    });
  }
  if (p.announcements !== "off") {
    if (!Array.isArray(data.announcements)) throw Error("公告列表格式不正确");
    for (const n of data.announcements.slice(0, 50)) {
      if (
        !n ||
        typeof n.id !== "string" ||
        typeof n.title !== "string" ||
        typeof n.text !== "string"
      )
        throw Error("公告格式不正确");
      if (p.announcements === "all" || n.important === true)
        out.push({
          kind: "notice",
          id: n.id,
          title: n.title.slice(0, 120),
          detail: n.text.slice(0, 1200),
        });
    }
  }
  return out;
}
export async function checkNotices(automatic: boolean) {
  const p = getWorkspace();
  const jobs: Promise<NewsItem[]>[] = [];
  if (p.releases || p.snapshots) jobs.push(latestGame());
  if (p.feed && (p.updates || p.announcements !== "off")) jobs.push(edition());
  const settled = await Promise.allSettled(jobs);
  const items = settled.flatMap((r) =>
      r.status === "fulfilled" ? r.value : [],
    ),
    errors = settled.flatMap((r) =>
      r.status === "rejected" ? [String(r.reason)] : [],
    );
  if (!automatic && !p.feed && (p.updates || p.announcements !== "off"))
    errors.push("未配置启动器发行通知源；未检查启动器更新或公告。");
  const current = getWorkspace();
  if (
    ["feed", "updates", "releases", "snapshots", "announcements"].some(
      (k) => p[k as keyof typeof p] !== current[k as keyof typeof p],
    )
  )
    return { items: [], errors: [], fresh: [] };
  let history: string[] = [];
  try {
    history = JSON.parse(localStorage.getItem("ylmcl:notice-seen") ?? "[]");
    if (!Array.isArray(history)) history = [];
  } catch {
    history = [];
  }
  const keys = items.map((n) =>
    JSON.stringify([
      n.kind,
      n.kind === "notice" || n.kind === "launcher" ? p.feed : "",
      n.id,
    ]),
  );
  const fresh = items.filter(
    (n, i) =>
      !history.includes(keys[i]) &&
      (!automatic || history.length > 0 || n.kind === "launcher") &&
      (n.kind !== "launcher" || n.title.startsWith("启动器有新版")),
  );
  if (keys.length)
    localStorage.setItem(
      "ylmcl:notice-seen",
      JSON.stringify([...new Set([...history, ...keys])].slice(-300)),
    );
  return { items, errors, fresh };
}
