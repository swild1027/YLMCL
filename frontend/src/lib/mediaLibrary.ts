import { useEffect, useState } from "react";
import type { Asset } from "./personalWorkspace";
function openDb(): Promise<IDBDatabase> {
  return new Promise((ok, no) => {
    const r = indexedDB.open("ylmcl-workbench-media", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("files");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
}
export async function addMedia(
  files: File[],
  kind: "image" | "audio",
  existing: number,
): Promise<Asset[]> {
  const selected = files.filter((f) =>
    kind === "image"
      ? /\.(png|jpe?g|webp)$/i.test(f.name)
      : /\.(mp3|ogg|wav|m4a)$/i.test(f.name),
  );
  if (!selected.length)
    throw Error(
      kind === "image" ? "没有 PNG、JPEG 或 WebP 图片" : "没有可播放的音频文件",
    );
  if (
    existing + selected.length > 100 ||
    selected.some((f) => f.size > (kind === "image" ? 24 : 96) * 1024 * 1024) ||
    selected.reduce((n, f) => n + f.size, 0) > 256 * 1024 * 1024
  )
    throw Error(
      "一次最多导入 256 MiB，每个素材库最多 100 项；图片限 24 MiB、音频限 96 MiB。",
    );
  const db = await openDb();
  try {
    return await new Promise((ok, no) => {
      const tx = db.transaction("files", "readwrite");
      const refs = selected.map((f) => {
        const id = crypto.randomUUID();
        tx.objectStore("files").put(f, id);
        return { id, name: f.name };
      });
      tx.oncomplete = () => ok(refs);
      tx.onabort = () => no(tx.error ?? new Error("素材未保存"));
    });
  } finally {
    db.close();
  }
}
export async function mediaBlob(id: string): Promise<Blob | undefined> {
  const db = await openDb();
  try {
    return await new Promise((ok, no) => {
      const r = db.transaction("files").objectStore("files").get(id);
      r.onsuccess = () => ok(r.result);
      r.onerror = () => no(r.error);
    });
  } finally {
    db.close();
  }
}
export async function relinkMedia(
  asset: Asset,
  file: File,
  kind: "image" | "audio",
) {
  const valid =
    kind === "image" ? /\.(png|jpe?g|webp)$/i : /\.(mp3|ogg|wav|m4a)$/i;
  if (
    !valid.test(file.name) ||
    file.size > (kind === "image" ? 24 : 96) * 1024 * 1024
  )
    throw Error("素材类型或大小不支持");
  const db = await openDb();
  try {
    await new Promise<void>((ok, no) => {
      const tx = db.transaction("files", "readwrite");
      tx.objectStore("files").put(file, asset.id);
      tx.oncomplete = () => ok();
      tx.onabort = () => no(tx.error);
    });
  } finally {
    db.close();
  }
  window.dispatchEvent(
    new CustomEvent("workbench-media-relinked", { detail: asset.id }),
  );
}
export async function removeMedia(ids: string[]) {
  const db = await openDb();
  try {
    await new Promise<void>((ok, no) => {
      const tx = db.transaction("files", "readwrite");
      ids.forEach((id) => tx.objectStore("files").delete(id));
      tx.oncomplete = () => ok();
      tx.onabort = () => no(tx.error);
    });
  } finally {
    db.close();
  }
}
export function useAssetUrl(id: string) {
  const [revision, reload] = useState(0);
  useEffect(() => {
    const fn = (e: Event) => {
      if ((e as CustomEvent<string>).detail === id) reload((v) => v + 1);
    };
    window.addEventListener("workbench-media-relinked", fn);
    return () => window.removeEventListener("workbench-media-relinked", fn);
  }, [id]);
  const [result, set] = useState({ id: "", url: "", error: "" });
  useEffect(() => {
    if (!id) return;
    let live = true,
      owned = "";
    mediaBlob(id)
      .then((blob) => {
        if (!live) return;
        if (!blob) throw Error("本机缺少这份素材");
        owned = URL.createObjectURL(blob);
        set({ id, url: owned, error: "" });
      })
      .catch((e) => {
        if (live) set({ id, url: "", error: String(e.message ?? e) });
      });
    return () => {
      live = false;
      if (owned) URL.revokeObjectURL(owned);
    };
  }, [id, revision]);
  return result.id === id ? result : { id, url: "", error: "" };
}
