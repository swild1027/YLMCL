import { useCallback, useEffect, useRef, useState } from "react";
import type { ResourceProject } from "../../lib/acquisition";
import { reason } from "../contract";
export const families = {
  plugin: ["paper", "spigot", "bukkit"],
  mod: ["fabric", "forge", "neoforge"],
  data: ["datapack"],
} as const;
export const titles = {
  plugin: "服务端插件",
  mod: "服务端模组",
  data: "数据包",
};
export const labels: Record<string, string> = {
  paper: "Paper",
  spigot: "Spigot",
  bukkit: "Bukkit",
  fabric: "Fabric",
  forge: "Forge",
  neoforge: "NeoForge",
  datapack: "数据包",
};
export type Family = keyof typeof families;
export type Target = { kind?: string; version?: string };
export type Filters = {
  group: Family;
  loader: string;
  game: string;
  term: string;
  offset: number;
};
export function automatic(target: Target): Filters {
  const kind = (target.kind ?? "").toLowerCase();
  const group: Family =
    kind === "vanilla"
      ? "data"
      : families.mod.some((v) => v === kind)
        ? "mod"
        : "plugin";
  return {
    group,
    loader: (families[group] as readonly string[]).includes(kind)
      ? kind
      : families[group][0],
    game: target.version ?? "",
    term: "",
    offset: 0,
  };
}
export function canStage(target: Target, loader: string, game: string) {
  if (!game || target.version !== game) return false;
  const kind = (target.kind ?? "").toLowerCase();
  return (
    (kind === "paper" && families.plugin.some((l) => l === loader)) ||
    (kind === loader && loader !== "datapack")
  );
}
type Read<T> = { value: T } | { error: string };
export function useRead<T>(load: () => Promise<T>) {
  const [result, setResult] = useState<{
    source: typeof load;
    data: Read<T>;
  }>();
  const [attempt, retry] = useState(0);
  const refresh = useCallback(() => retry((n) => n + 1), []);
  useEffect(() => {
    let live = true;
    void load().then(
      (value) => {
        if (live) setResult({ source: load, data: { value } });
      },
      (e) => {
        if (live) setResult({ source: load, data: { error: reason(e) } });
      },
    );
    return () => {
      live = false;
    };
  }, [load, attempt]);
  return [result?.source === load ? result.data : undefined, refresh] as const;
}
export function Feedback({
  data,
  retry,
  waiting,
}: {
  data: { error: string } | undefined;
  retry: () => void;
  waiting: string;
}) {
  return data ? (
    <div className="catalog-feedback" role="alert">
      <strong>没有读到结果</strong>
      <p>{data.error}</p>
      <button onClick={retry}>重试</button>
    </div>
  ) : (
    <p className="catalog-feedback" role="status">
      {waiting}
    </p>
  );
}
export function Art({ p }: { p: ResourceProject }) {
  const [loaded, setLoaded] = useState("");
  return (
    <span className="catalog-art" aria-hidden="true">
      <strong>{Array.from(p.localized_title || p.title)[0]}</strong>
      {p.icon_url && (
        <img
          src={p.icon_url}
          alt=""
          loading="lazy"
          referrerPolicy="no-referrer"
          data-loaded={loaded === p.icon_url}
          onLoad={() => setLoaded(p.icon_url!)}
          onError={() => setLoaded("")}
        />
      )}
    </span>
  );
}
export function Pager({
  offset,
  hasMore,
  move,
  limit,
}: {
  offset: number;
  hasMore: boolean;
  move: (n: number) => void;
  limit: number;
}) {
  if (!offset && !hasMore) return null;
  return (
    <div className="catalog-pager">
      <button
        disabled={!offset}
        onClick={() => move(Math.max(0, offset - limit))}
      >
        上一页
      </button>
      <span>第 {Math.floor(offset / limit) + 1} 页</span>
      <button disabled={!hasMore} onClick={() => move(offset + limit)}>
        下一页
      </button>
    </div>
  );
}
export type Notice = {
  text: string;
  kind: "error" | "saved" | "staged" | "info";
};
export type Operate = (
  work: () => Promise<unknown>,
  success: Notice,
) => Promise<void>;

export function useCatalogActions() {
  const [notice, setNotice] = useState<Notice>(),
    [busy, setBusy] = useState(false),
    [revision, bump] = useState(0);
  const op = useRef(false);
  const operate: Operate = async (work, success) => {
    if (op.current) return;
    op.current = true;
    setBusy(true);
    setNotice(undefined);
    try {
      const result = await work();
      setNotice(
        result &&
          typeof result === "object" &&
          "cancelled" in result &&
          result.cancelled === true
          ? { kind: "info", text: "已取消下载，没有新增下载文件或安装计划。" }
          : success,
      );
    } catch (e) {
      setNotice({ kind: "error", text: reason(e) });
    } finally {
      op.current = false;
      setBusy(false);
      bump((v) => v + 1);
    }
  };
  return { notice, setNotice, busy, revision, operate };
}
