import { VANILLA_26_2 as V, NAME_ANCHOR_Y } from "./profile";
import type { Vec3 } from "./math";
export interface Glyph {
  u: number;
  v: number;
  advance: number;
}
export interface VanillaFont {
  image: HTMLImageElement;
  glyphs: Map<string, Glyph>;
  cellWidth: number;
  cellHeight: number;
}
let pending: Promise<VanillaFont> | undefined;
export function imageAsset(source: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    if (source.startsWith("http://raster.localhost/")) image.crossOrigin = "anonymous";
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("皮肤或原版字体资源未能加载。"));
    image.src = source;
  });
}
export function vanillaFont() {
  return (pending ??= Promise.all([
    imageAsset("/minecraft/26.2/ascii.png"),
    fetch("/minecraft/26.2/ascii-provider.json").then((r) => {
      if (!r.ok) throw new Error("原版字体配置未能读取。");
      return r.json() as Promise<{
        chars: string[];
        ascent: number;
        height?: number;
      }>;
    }),
  ])
    .then(([image, provider]) => {
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
      ctx.drawImage(image, 0, 0);
      const pixels = ctx.getImageData(0, 0, image.width, image.height).data;
      const columns = [...provider.chars[0]].length,
        cw = image.width / columns,
        ch = image.height / provider.chars.length,
        scale = (provider.height ?? 8) / ch;
      const glyphs = new Map<string, Glyph>();
      provider.chars.forEach((row, y) =>
        [...row].forEach((char, x) => {
          if (char === "\0") return;
          let actual = 0;
          for (let dx = 0; dx < cw; dx++)
            for (let dy = 0; dy < ch; dy++)
              if (
                pixels[((y * ch + dy) * image.width + x * cw + dx) * 4 + 3] !==
                0
              )
                actual = Math.max(actual, dx + 1);
          glyphs.set(char, {
            u: x * cw,
            v: y * ch,
            advance: Math.floor(actual * scale + 0.5) + 1,
          });
        }),
      );
      glyphs.set(" ", { u: 0, v: 0, advance: V.spaceAdvance });
      return { image, glyphs, cellWidth: cw, cellHeight: ch };
    })
    .catch((error) => {
      pending = undefined;
      throw error;
    }));
}

export function textWidth(name: string, font: VanillaFont) {
  return [...name].reduce(
    (sum, char) =>
      sum + (font.glyphs.get(char) ?? font.glyphs.get("?")!).advance,
    0,
  );
}
export function labelVertices(
  name: string,
  font: VanillaFont,
  right: Vec3,
  up: Vec3,
  back: Vec3,
  background = false,
) {
  const width = textWidth(name, font),
    out: number[] = [];
  const s = V.namePixel;
  const quad = (
    x: number,
    y: number,
    w: number,
    h: number,
    u: number,
    v: number,
    uw: number,
    vh: number,
    depth: number,
  ) => {
    for (const i of [0, 2, 1, 0, 3, 2]) {
      const dx = [0, w, w, 0][i],
        dy = [0, 0, h, h][i];
      out.push(
        (x + dx) * s * right[0] - (y + dy) * s * up[0] + depth * s * back[0],
        NAME_ANCHOR_Y +
          (x + dx) * s * right[1] -
          (y + dy) * s * up[1] +
          depth * s * back[1],
        (x + dx) * s * right[2] - (y + dy) * s * up[2] + depth * s * back[2],
        (u + [0, uw, uw, 0][i]) / font.image.width,
        (v + [0, 0, vh, vh][i]) / font.image.height,
        0,
        0,
        1,
      );
    }
  };
  if (background) quad(-width / 2 - 1, -1, width + 2, 10, 0, 0, 1, 1, 0);
  else {
    let x = -width / 2;
    for (const char of name) {
      const g = font.glyphs.get(char) ?? font.glyphs.get("?")!;
      if (char !== " ")
        quad(
          x,
          7 - V.glyphAscent,
          V.glyphHeight,
          V.glyphHeight,
          g.u + 0.01,
          g.v + 0.01,
          font.cellWidth - 0.02,
          font.cellHeight - 0.02,
          0.03,
        );
      x += g.advance;
    }
  }
  return new Float32Array(out);
}
