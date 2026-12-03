import type { AcquisitionCategory, ResourceProject } from "./acquisition";

// This index is for presentation only. Its entries never identify an install,
// a compatible release, or an update source.
type Art = {
  id: string;
  source: string;
  pack: boolean;
  names: string[];
  versions: string[];
  url: string;
};
const storageKey = "ylmcl.catalog-art.v1";
const limit = 512;
const listeners = new Set<() => void>();
let loaded = false;
const byId = new Map<string, Art>();
const byName = new Map<string, Art[]>();
const normalize = (s: string) => s.trim().normalize("NFC").toLowerCase();
const key = (source: string, id: string) => JSON.stringify([source, id]);

export function projectIconUrl(value?: string): string | undefined {
  if (!value) return;
  try {
    const u = new URL(value);
    if (
      u.protocol === "https:" &&
      !u.username &&
      !u.password &&
      !u.port &&
      (u.hostname === "cdn.modrinth.com" ||
        u.hostname.endsWith(".forgecdn.net"))
    )
      return u.href;
  } catch {
    /* A missing picture does not invalidate a resource. */
  }
}
function indexNames() {
  byName.clear();
  for (const art of byId.values()) {
    if (!art.pack) continue;
    for (const name of art.names) {
      const list = byName.get(name);
      if (list) list.push(art);
      else byName.set(name, [art]);
    }
  }
}
function initialize() {
  if (loaded) return;
  loaded = true;
  try {
    const rows: unknown = JSON.parse(localStorage.getItem(storageKey) ?? "[]");
    if (!Array.isArray(rows)) return;
    for (const a of rows.slice(-limit)) {
      if (
        !a ||
        typeof a.id !== "string" ||
        typeof a.source !== "string" ||
        typeof a.url !== "string" ||
        (a.url && !projectIconUrl(a.url)) ||
        !Array.isArray(a.names) ||
        !Array.isArray(a.versions) ||
        !a.names.every((n: unknown) => typeof n === "string") ||
        !a.versions.every((v: unknown) => typeof v === "string")
      )
        continue;
      byId.set(key(a.source, a.id), a);
    }
    indexNames();
  } catch {
    /* Optional cache. */
  }
}
export function rememberProjectArt(
  category: AcquisitionCategory,
  items: ResourceProject[],
) {
  initialize();
  if (!items.length) return;
  let changed = false;
  for (const p of items) {
    if (!p.project_id || !p.source_id || !p.title) continue;
    const id = key(p.source_id, p.project_id);
    const pack = category === "modpack";
    const names = pack
      ? [
          ...new Set(
            [p.title, p.localized_title ?? ""].map(normalize).filter(Boolean),
          ),
        ]
      : [];
    const next = {
      id: p.project_id,
      source: p.source_id,
      pack,
      names,
      versions: pack ? (p.game_versions ?? []) : [],
      url: projectIconUrl(p.icon_url) ?? "",
    };
    const previous = byId.get(id);
    if (
      previous &&
      previous.url === next.url &&
      previous.pack === next.pack &&
      previous.names.length === names.length &&
      names.every((n, i) => previous.names[i] === n) &&
      previous.versions.length === next.versions.length &&
      next.versions.every((v, i) => previous.versions[i] === v)
    )
      continue;
    byId.delete(id);
    byId.set(id, next);
    changed = true;
  }
  if (!changed) return;
  while (byId.size > limit) byId.delete(byId.keys().next().value!);
  indexNames();
  try {
    localStorage.setItem(storageKey, JSON.stringify([...byId.values()]));
  } catch {
    /* Session cache still works. */
  }
  for (const notify of listeners) notify();
}
export function subscribeProjectArt(notify: () => void) {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}
export function knownProjectIcon(source?: string, id?: string) {
  initialize();
  return source && id ? byId.get(key(source, id))?.url || undefined : undefined;
}
export function matchedPackIcon(
  name?: string,
  game?: string,
  preferredSource?: string,
) {
  initialize();
  if (!name || !game) return;
  const candidates = byName
    .get(normalize(name))
    ?.filter((a) => a.versions.includes(game));
  if (candidates?.length === 1) return candidates[0].url || undefined;
  // Same display name on two catalogs is not shared install identity. Respect
  // the chosen catalog for artwork; never choose between collisions within it.
  const preferred = candidates?.filter((art) => art.source === preferredSource);
  return preferred?.length === 1 ? preferred[0].url || undefined : undefined;
}
