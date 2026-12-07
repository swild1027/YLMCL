import { mediaBlob } from "./mediaLibrary";
import { BLUE_CAMP, type Asset, type Workspace } from "./personalWorkspace";

const mib = 1024 * 1024;
const magic = new TextEncoder().encode("YLMCLMEDIA1\n");

async function bundleId(id: string) {
  if (/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(id))
    return id.replaceAll("-", "").toLowerCase();
  // Older preferences backups also accept non-UUID references. They might
  // lack a local blob, but must not prevent other assets from moving.
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode("ylmcl-workbench-media:" + id),
  );
  return Array.from(new Uint8Array(digest, 0, 16), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}

// The WebView owns these blobs. Compose them without base64 or reading the
// entire library into JS buffers; the WebView's download manager saves it.
export async function buildMediaBundle(workspace: Workspace, read = mediaBlob) {
  const blobs: Blob[] = [];
  const used = new Set<string>();
  async function collect(assets: Asset[], limit: number) {
    const entries = [];
    for (const { id, name: original } of assets) {
      const normalized = await bundleId(id);
      const name =
        original.replace(/[\x00-\x1f\x7f-\x9f]/g, "").trim() || "未命名素材";
      if (used.has(normalized))
        throw Error("素材编号重复，请先在旧版检查图库或音乐库。");
      used.add(normalized);
      const blob = await read(id);
      if (!blob?.size || blob.size > limit * mib) {
        entries.push({ id: normalized, name, bytes: 0 });
      } else {
        entries.push({ id: normalized, name, bytes: blob.size });
        blobs.push(blob);
      }
    }
    return entries;
  }
  const pictures = await collect(workspace.pictures, 24);
  const tracks = await collect(workspace.tracks, 96);
  const selected =
    pictures[
      workspace.pictures.findIndex(({ id }) => id === workspace.picture)
    ];
  const active =
    workspace.picture === BLUE_CAMP ? BLUE_CAMP : selected?.id ?? null;
  const scene = {
    active,
    unavailablePreset: active === null && workspace.picture !== "",
    rotate: workspace.rotate,
    framing: {
      fit: workspace.fit,
      x: Math.round(workspace.x),
      y: Math.round(workspace.y),
      dim: Math.round(workspace.dim),
      blur: Math.round(workspace.blur),
    },
  };
  const music = {
    volume: Math.round(workspace.volume),
    autoplay: workspace.autoplay,
    shuffle: workspace.shuffle,
    pauseInGame: workspace.pauseInGame,
  };
  const manifest = new TextEncoder().encode(
    JSON.stringify({ pictures, tracks, scene, music }),
  );
  if (manifest.length > 256 * 1024) throw Error("迁移包的素材清单过大。");
  const header = new Uint8Array(magic.length + 4);
  header.set(magic);
  new DataView(header.buffer).setUint32(magic.length, manifest.length, true);
  return new Blob([header, manifest, ...blobs], {
    type: "application/octet-stream",
  });
}

export async function exportMedia(workspace: Workspace) {
  const url = URL.createObjectURL(await buildMediaBundle(workspace));
  const link = document.createElement("a");
  link.href = url;
  link.download = "YLMCL-媒体迁移.ylmcl-media";
  link.click();
  // Don't cancel the asynchronous browser download by revoking on this tick.
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
