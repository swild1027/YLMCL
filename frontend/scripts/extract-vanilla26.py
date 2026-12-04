"""Extract/check the small preview assets against an official, unmodified 26.2 jar.

Usage: python scripts/extract-vanilla26.py path/to/client.jar [--check]
No downloads, Java execution or third-party Python dependencies.
"""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    target = Path(__file__).resolve().parents[1] / "public" / "minecraft"
    evidence = json.loads((target / "26.2/evidence.json").read_text("utf-8"))
    actual = hashlib.sha1(args.client.read_bytes()).hexdigest()
    if actual != evidence["clientSha1"]:
        raise SystemExit("Client SHA-1 differs from the verified Java 26.2 client")
    with ZipFile(args.client) as jar:
        files = {
            "steve.png": jar.read("assets/minecraft/textures/entity/player/wide/steve.png"),
            "alex.png": jar.read("assets/minecraft/textures/entity/player/slim/alex.png"),
            "26.2/ascii.png": jar.read("assets/minecraft/textures/font/ascii.png"),
        }
        for model in ("slim", "wide"):
            for name in ("alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"):
                if (model, name) not in (("slim","alex"), ("wide","steve")):
                    files[f"26.2/{model}/{name}.png"] = jar.read(f"assets/minecraft/textures/entity/player/{model}/{name}.png")
        providers = json.loads(jar.read("assets/minecraft/font/include/default.json"))["providers"]
        provider = next(p for p in providers if p.get("file") == "minecraft:font/ascii.png")
        files["26.2/ascii-provider.json"] = (
            json.dumps(provider, ensure_ascii=False, indent=2) + "\n"
        ).encode("utf-8")
    for name, data in files.items():
        destination = target / name
        if args.check:
            # JSON whitespace is not part of the resource's meaning.
            identical = (
                json.loads(destination.read_text("utf-8")) == json.loads(data)
                if name.endswith(".json")
                else destination.read_bytes() == data
            )
            if not identical:
                raise SystemExit(f"Asset differs from client: {name}")
        else:
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
        print(f"{'CHECK' if args.check else 'EXTRACT'} {name}: {len(data)} bytes")
    print(f"{len(files)} assets verified; client SHA-1 {actual}")


if __name__ == "__main__":
    main()
