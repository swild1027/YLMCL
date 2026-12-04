import type { Account, PlayerSkin } from "./types";

export const DEFAULT_SKIN = "/minecraft/steve.png";
export const ALEX_SKIN = "/minecraft/alex.png";
export const MAX_SKIN_FILE_BYTES = 256 * 1024;
export const accountIdentity = (profile: Account) =>
  JSON.stringify([profile.type, profile.name, profile.serverUrl ?? ""]);

// Same PNG is used by the full model and by the face avatar. No name-based third-party lookup.
export function resolveSkin(account: Account): PlayerSkin {
  return (
    account.skin ?? {
      source: DEFAULT_SKIN,
      model: "classic",
      origin: "local",
      label: "默认 Steve 皮肤",
    }
  );
}

export function validPlayerSkin(value: unknown): value is PlayerSkin {
  if (!value || typeof value !== "object") return false;
  const skin = value as Partial<PlayerSkin>;
  return (
    typeof skin.source === "string" &&
    (["/minecraft/steve.png", "/minecraft/alex.png"].includes(skin.source) ||
      /^data:image\/png;base64,[A-Za-z0-9+/]+=*$/.test(skin.source)) &&
    skin.source.length <= MAX_SKIN_FILE_BYTES * 2 &&
    ["classic", "slim"].includes(skin.model ?? "") &&
    ["local", "account"].includes(skin.origin ?? "") &&
    typeof skin.label === "string" &&
    skin.label.length <= 100
  );
}

export type Face = "front" | "back" | "right" | "left" | "top" | "bottom";
export type UV = readonly [number, number, number, number];
export function cubeUV(
  u: number,
  v: number,
  width: number,
  height: number,
  depth: number,
): Record<Face, UV> {
  return {
    top: [u + depth, v, width, depth],
    bottom: [u + depth + width, v, width, depth],
    right: [u, v + depth, depth, height],
    front: [u + depth, v + depth, width, height],
    left: [u + depth + width, v + depth, depth, height],
    back: [u + depth * 2 + width, v + depth, width, height],
  };
}

export function skinManagementTarget(
  account: Account,
): { kind: "folder"; player: string } | { kind: "website"; url: string } {
  if (account.type === "offline") {
    if (!/^[A-Za-z0-9_]{3,16}$/.test(account.name))
      throw new Error("离线玩家名称不合法，无法定位皮肤目录。");
    return { kind: "folder", player: account.name };
  }
  if (account.type === "microsoft")
    return {
      kind: "website",
      url: "https://www.minecraft.net/msaprofile/mygames/editskin",
    };
  const url = new URL(account.serverUrl ?? "https://littleskin.cn");
  if (url.protocol !== "https:" || url.username || url.password)
    throw new Error("皮肤站地址需使用不含账号密码的 HTTPS 地址。");
  // Preserve a self-hosted skin site's base path while resolving its own wardrobe.
  url.pathname = url.pathname.replace(/\/$/, "") + "/user/closet";
  url.search = "";
  url.hash = "";
  return { kind: "website", url: url.href };
}

/** Local file decode only; never uploads or contacts an account provider. */
async function normalizedCanvas(
  file: File,
  model: "classic" | "slim",
): Promise<HTMLCanvasElement> {
  if (file.size > MAX_SKIN_FILE_BYTES)
    throw new Error("皮肤文件不能超过 256 KB。");
  const signature = new Uint8Array(await file.slice(0, 24).arrayBuffer());
  if (
    signature.length < 24 ||
    ![137, 80, 78, 71, 13, 10, 26, 10].every((b, i) => signature[i] === b)
  )
    throw new Error("请选择有效的 PNG 皮肤文件。");
  const view = new DataView(signature.buffer);
  const width = view.getUint32(16),
    height = view.getUint32(20);
  if (width !== 64 || (height !== 64 && height !== 32))
    throw new Error("支持 Minecraft Java 的 64×64 或旧版 64×32 皮肤。");
  if (height === 32 && model === "slim")
    throw new Error("旧版 64×32 皮肤使用经典模型，请切换后重试。");
  const bitmap = await createImageBitmap(file);
  try {
    return normalizeAtlas(bitmap, height === 32);
  } finally {
    bitmap.close();
  }
}

function normalizeAtlas(
  image: CanvasImageSource,
  legacy: boolean,
): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const ctx = canvas.getContext("2d")!;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(image, 0, 0, 64, legacy ? 32 : 64);
  // Legacy limbs reuse the opposite limb with mirrored face orientation.
  if (legacy) {
    const mirror = (
      sx: number,
      sy: number,
      sw: number,
      sh: number,
      dx: number,
      dy: number,
    ) => {
      ctx.save();
      ctx.translate(dx + sw, dy);
      ctx.scale(-1, 1);
      ctx.drawImage(canvas, sx, sy, sw, sh, 0, 0, sw, sh);
      ctx.restore();
    };
    for (const [su, sv, du, dv] of [
      [0, 16, 16, 48],
      [40, 16, 32, 48],
    ]) {
      const original = cubeUV(su, sv, 4, 12, 4),
        target = cubeUV(du, dv, 4, 12, 4);
      for (const face of [
        "front",
        "back",
        "top",
        "bottom",
        "left",
        "right",
      ] as Face[]) {
        const from =
            original[
              face === "left" ? "right" : face === "right" ? "left" : face
            ],
          to = target[face];
        mirror(...from, to[0], to[1]);
      }
    }
    // Unused opaque pixels in legacy skins are not a jacket or sleeves.
    ctx.clearRect(0, 32, 64, 16);
    ctx.clearRect(0, 48, 16, 16);
    ctx.clearRect(48, 48, 16, 16);
    const hat = ctx.getImageData(32, 0, 32, 16);
    if (!hat.data.some((value, index) => index % 4 === 3 && value < 128))
      ctx.clearRect(32, 0, 32, 16);
  }
  // Vanilla base layers are opaque, even when an imported texture has alpha holes.
  for (const [x, y, w, h] of [
    [0, 0, 32, 16],
    [0, 16, 64, 16],
    [16, 48, 32, 16],
  ]) {
    const pixels = ctx.getImageData(x, y, w, h);
    for (let i = 3; i < pixels.data.length; i += 4) pixels.data[i] = 255;
    ctx.putImageData(pixels, x, y);
  }
  return canvas;
}

export async function legacySkinSource(url: string) {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  return normalizeAtlas(img, true).toDataURL("image/png");
}

// Java 26.2 DefaultPlayerSkin.get(UUID): Java UUID.hashCode followed by floorMod.
export function defaultIdentitySkin(uuid: string): PlayerSkin {
  const key = uuid.replaceAll("-", "");
  if (!/^[0-9a-f]{32}$/i.test(key)) throw Error("无效的角色 UUID");
  const hash = [0, 8, 16, 24].reduce(
    (h, i) => h ^ parseInt(key.slice(i, i + 8), 16),
    0,
  );
  const index = ((hash % 18) + 18) % 18,
    slim = index < 9;
  const name = [
    "alex",
    "ari",
    "efe",
    "kai",
    "makena",
    "noor",
    "steve",
    "sunny",
    "zuri",
  ][index % 9];
  return {
    model: slim ? "slim" : "classic",
    origin: "account",
    label: "默认角色 · " + name,
    source:
      slim && name === "alex"
        ? ALEX_SKIN
        : !slim && name === "steve"
          ? DEFAULT_SKIN
          : `/minecraft/26.2/${slim ? "slim" : "wide"}/${name}.png`,
  };
}

export async function readSkinFile(
  file: File,
  model: PlayerSkin["model"],
): Promise<PlayerSkin> {
  const canvas = await normalizedCanvas(file, model);
  return {
    source: canvas.toDataURL("image/png"),
    model,
    origin: "local",
    label: file.name.slice(0, 100),
  };
}

export async function readNativeSkin(file: File, model: PlayerSkin["model"]) {
  const canvas = await normalizedCanvas(file, model);
  const blob = await new Promise<Blob>((resolve, reject) =>
    canvas.toBlob(
      (value) => (value ? resolve(value) : reject(new Error("无法编码 PNG"))),
      "image/png",
    ),
  );
  return { model, png: new Uint8Array(await blob.arrayBuffer()) };
}
