"""Generate YLMCL display art. No game, launcher, logo or stock image is an input.

Requires Python 3.13 and Pillow 12.2.0 for regeneration, not for app builds.
The only third-party visual input is the attributed public-domain font8x8.
"""

import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import random
import re

from PIL import Image, ImageColor, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
COVERS = "frontend/src/assets/covers"
SKINS = "frontend/public/minecraft"
OUTPUT = {}


def image(path, art, fmt="PNG", **options):
    buffer = BytesIO()
    art.save(buffer, format=fmt, **options)
    OUTPUT[path] = buffer.getvalue()


def shade(color, weight):
    return tuple(round(c * weight) for c in ImageColor.getrgb(color))


def block(top, left, right, mark, with_background=False):
    im = Image.new("RGBA", (96, 96))
    d = ImageDraw.Draw(im)
    if with_background:
        d.rounded_rectangle((3, 3, 92, 92), 20, fill="#203249")
    d.ellipse((15, 64, 81, 82), fill=(9, 16, 24, 108))
    d.polygon([(13, 34), (48, 51), (48, 86), (13, 68)], fill=left)
    d.polygon([(48, 51), (83, 34), (83, 68), (48, 86)], fill=right)
    d.polygon([(13, 34), (48, 15), (83, 34), (48, 52)], fill=top)
    d.line([(14, 34), (48, 16), (82, 34)], fill="#dbcdae", width=2)
    if mark == "spark":
        d.polygon([(48, 23), (52, 31), (63, 34), (52, 38), (48, 45), (44, 38), (33, 34), (44, 31)], fill="#fff3d3")
    elif mark == "rails":
        for x in (26, 37, 48):
            d.line((x, 45 - (x - 26) // 2, x + 19, 54 - (x - 26) // 2), fill="#e8c99d", width=3)
    elif mark == "grid":
        for x in (38, 48, 58):
            d.polygon(((x, 30), (x + 4, 32), (x, 34), (x - 4, 32)), fill="#fff1d3")
            d.polygon(((x + 3, 36), (x + 7, 38), (x + 3, 40), (x - 1, 38)), fill="#fff1d3")
    else:
        d.line((31, 33, 43, 39, 62, 29), fill="#f0e5cb", width=3)
    for x, y in ((22, 53), (32, 65), (41, 60), (67, 52), (74, 62), (57, 69)):
        d.rectangle((x, y, x + 3, y + 2), fill=(232, 218, 182, 128))
    return im


def valley():
    """Original quiet northern valley, rasterized at the existing 3:1 budget."""
    w, h = 450, 150
    im = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = min(1, y / 110)
        d.line((0, y, w, y), fill=tuple(round(a * (1 - t) + b * t) for a, b in zip((15, 39, 54), (125, 172, 156))))
    rng = random.Random(91362)
    for _ in range(63):
        x, y = rng.randrange(w), rng.randrange(44)
        d.point((x, y), fill=("#92b5a5" if rng.randrange(5) else "#d7d6af"))
    d.ellipse((315, 23, 340, 48), fill="#d4dcb1")
    d.polygon([(0, 99), (34, 80), (70, 73), (114, 48), (137, 74),
               (162, 67), (230, 92), (286, 69), (320, 46), (369, 79),
               (404, 57), (450, 83), (450, 150), (0, 150)], fill="#678c86")
    d.polygon([(0, 112), (52, 77), (81, 90), (135, 73), (192, 109),
               (239, 120), (305, 100), (380, 77), (408, 86), (450, 67),
               (450, 150), (0, 150)], fill="#335b5a")
    d.polygon([(0, 113), (68, 103), (153, 118), (194, 117), (249, 136),
               (307, 116), (389, 101), (450, 104), (450, 150), (0, 150)], fill="#294b49")
    d.polygon([(222, 107), (236, 119), (269, 125), (278, 137), (316, 150), (247, 150),
               (231, 139), (221, 130), (229, 124)], fill="#719e99")
    for y, x, span in [(125, 238, 18), (133, 255, 14), (139, 255, 29), (145, 277, 11)]:
        d.line((x, y, x + span, y), fill="#b7c8ac")
    for x in list(range(3, 184, 7)) + list(range(309, 450, 7)):
        trunk = rng.randrange(104, 146)
        height = rng.randrange(14, 42)
        y = trunk - height
        color = rng.choice(("#102e31", "#173c3b", "#1d4941", "#244e45"))
        d.line((x, y + 4, x, trunk), fill="#203835")
        for pad, span in ((2, 3), (5, 5), (9, 8)):
            d.polygon([(x, y + pad), (x - span, y + height * (pad + 10) // 22),
                       (x + span, y + height * (pad + 10) // 22)], fill=color)
    d.polygon([(0, 138), (63, 133), (131, 145), (173, 150), (0, 150)], fill="#173332")
    d.polygon([(450, 136), (399, 133), (353, 146), (322, 150), (450, 150)], fill="#173332")
    return im.resize((1800, 600), Image.Resampling.NEAREST)


def skin(profile, slim):
    # UVs are the public skin file interface; all pixels and wardrobes are new.
    tone, hair, jacket, pocket, pants = profile
    im = Image.new("RGBA", (64, 64))
    d = ImageDraw.Draw(im)

    def box(u, v, w, h, depth, color):
        faces = [
            (u + depth, v, w, depth), (u + depth + w, v, w, depth),
            (u, v + depth, depth, h), (u + depth, v + depth, w, h),
            (u + depth + w, v + depth, depth, h), (u + 2 * depth + w, v + depth, w, h),
        ]
        for (x, y, width, height), level in zip(faces, (1, .69, .85, 1, .9, .8)):
            d.rectangle((x, y, x + width - 1, y + height - 1), fill=shade(color, level))
        return faces

    box(0, 0, 8, 8, 8, tone)
    for x, y, r, b in ((8, 0, 15, 7), (0, 8, 7, 11), (16, 8, 31, 11), (8, 8, 15, 9)):
        d.rectangle((x, y, r, b), fill=hair)
    d.rectangle((9, 10, 11, 10), fill=hair)
    d.rectangle((10, 12, 11, 12), fill="#efe5cf")
    d.rectangle((13, 12, 14, 12), fill="#efe5cf")
    d.point((11, 12), fill="#27323a")
    d.point((13, 12), fill="#27323a")
    d.line((11, 14, 13, 14), fill=shade(tone, .71))
    # Decorative outer layer and a contrast pocket make the layers distinguishable.
    d.rectangle((41, 8, 46, 8), fill=pocket)
    d.point((41, 9), fill=pocket)
    box(16, 16, 8, 12, 4, jacket)
    d.line((23, 21, 23, 30), fill=shade(jacket, .67))
    d.rectangle((25, 24, 26, 25), fill=pocket)
    d.rectangle((21, 36, 26, 36), fill=pocket)
    for u, v in ((40, 16), (32, 48)):
        for x, y, width, height in box(u, v, 3 if slim else 4, 12, 4, jacket)[2:]:
            d.rectangle((x, y + 9, x + width - 1, y + height - 1), fill=tone)
            d.line((x, y + 8, x + width - 1, y + 8), fill=pocket)
    for u, v in ((0, 16), (16, 48)):
        for x, y, width, height in box(u, v, 4, 12, 4, pants)[2:]:
            d.rectangle((x, y + 9, x + width - 1, y + height - 1), fill="#25303c")
            d.line((x, y + 11, x + width - 1, y + 11), fill="#728180")
    return im


def font():
    source = Path(__file__).with_name("font8x8_basic.h").read_text(encoding="utf-8")
    glyphs = re.findall(r"\{\s*((?:0x[\dA-Fa-f]{2},?\s*){8})\}", source)
    assert len(glyphs) == 128
    im = Image.new("RGBA", (128, 128))
    rows = []
    for row in range(16):
        label = ""
        for col in range(16):
            cp = row * 16 + col
            label += chr(cp) if 32 <= cp < 127 else "\0"
            if not 32 <= cp < 127:
                continue
            bits = [int(byte, 16) for byte in re.findall(r"0x(..)", glyphs[cp])]
            for y, value in enumerate(bits):
                for x in range(8):
                    if value & (1 << x):
                        im.putpixel((col * 8 + x, row * 8 + y), (255, 255, 255, 255))
        rows.append(label)
    OUTPUT[f"{SKINS}/26.2/ascii-provider.json"] = (
        json.dumps({"height": 8, "ascent": 7, "chars": rows}, indent=2) + "\n"
    ).encode()
    image(f"{SKINS}/26.2/ascii.png", im)


def create():
    palette = {
        "Grass": ("#6eaa6d", "#437454", "#315745", "check"),
        "Anvil": ("#968ea2", "#5f687d", "#424f63", "rails"),
        "Fabric": ("#dda867", "#b07950", "#8e5b50", "grid"),
        "NeoForge": ("#e79166", "#ac6153", "#824b46", "spark"),
        "Quilt": ("#b19ad4", "#7c699d", "#675782", "grid"),
        "RedstoneBlock": ("#dc8182", "#ad525c", "#8d3e52", "spark"),
        "command_block": ("#e8ae82", "#ad785e", "#875a55", "grid"),
        "crafting_table": ("#b99868", "#916441", "#685146", "grid"),
        "dirt": ("#b08c65", "#856246", "#6b5043", "rails"),
        "end_stone": ("#c1be91", "#8d9172", "#717764", "spark"),
        "mycelium": ("#ad9aa1", "#796a85", "#665765", "check"),
        "sand": ("#dcc288", "#ad8e60", "#8c755d", "rails"),
    }
    for name, colors in palette.items():
        image(f"{COVERS}/{name}.png", block(*colors))
    image("frontend/src/assets/taiga-valley.webp", valley(), "WEBP", quality=88, method=6)
    badge = block("#79adba", "#427e99", "#385d88", "spark", with_background=True)
    image("frontend/src/assets/java-runtime.png", badge)
    badge = block("#96b171", "#577d55", "#3d644e", "check", with_background=True)
    image("frontend/src-tauri/icons/icon.png", badge.resize((64, 64), Image.Resampling.LANCZOS))
    image("frontend/src-tauri/icons/icon.ico", badge, "ICO", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64)])
    profiles = [
        ("#b9836e", "#342c38", "#627f8a", "#d1af69", "#485163"),
        ("#bf967c", "#5a4239", "#887b9f", "#d3b67e", "#505473"),
        ("#975f4e", "#322e35", "#64887c", "#c1ab71", "#45576c"),
        ("#d0a38c", "#493d4c", "#957863", "#f0c582", "#535874"),
        ("#754b49", "#342738", "#756d99", "#dda77b", "#435775"),
        ("#b67f71", "#463135", "#788e69", "#e1b38c", "#515065"),
        ("#d4a689", "#63503d", "#737fa1", "#ddaa73", "#455b64"),
        ("#956c5e", "#372d36", "#a07678", "#cec98b", "#4b536b"),
        ("#bb8f73", "#4b3941", "#527a84", "#cdbb79", "#4f5869"),
    ]
    for name, profile in zip(("alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"), profiles):
        for wide in (False, True):
            path = (f"{SKINS}/{name}.png" if (name, wide) in (("alex", False), ("steve", True))
                    else f"{SKINS}/26.2/{'wide' if wide else 'slim'}/{name}.png")
            image(path, skin(profile, not wide))
    font()
    exif = Image.Exif()
    exif[274] = 3
    orientation = Image.new("RGB", (16, 32), "#000000")
    ImageDraw.Draw(orientation).rectangle((0, 16, 15, 31), fill="#ffffff")
    image("desktop-gpui/vendor/gpui-pre/examples/image/exif-orientation-rotate-180.jpg",
          orientation, "JPEG", exif=exif, quality=100)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    create()
    catalog = {name: hashlib.sha256(data).hexdigest() for name, data in sorted(OUTPUT.items())}
    OUTPUT["scripts/public-assets/generated.json"] = (json.dumps(catalog, indent=2) + "\n").encode()
    for name, data in OUTPUT.items():
        path = ROOT / name
        if args.check:
            if not path.is_file() or path.read_bytes() != data:
                raise SystemExit(f"Generated file differs: {name}")
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    print(f"{'Verified' if args.check else 'Generated'} {len(catalog)} display assets")


if __name__ == "__main__":
    main()
