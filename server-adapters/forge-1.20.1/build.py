"""Build against the installed Forge 47.4.0 dedicated server, without bundling its libraries."""
from pathlib import Path
from tempfile import TemporaryDirectory
import argparse
import os
import subprocess
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("libraries", type=Path)
parser.add_argument("javac", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
here = Path(__file__).resolve().parent
lib = args.libraries.resolve(strict=True)
forge = lib / "net/minecraftforge/forge/1.20.1-47.4.0"
srg = lib / "net/minecraft/server/1.20.1-20230612.114412/server-1.20.1-20230612.114412-srg.jar"
classpath = [srg, forge / "forge-1.20.1-47.4.0-universal.jar"]
for group in ["net/minecraftforge/eventbus/6.0.5", "net/minecraftforge/javafmllanguage/1.20.1-47.4.0",
              "com/mojang/logging/1.1.1", "org/slf4j/slf4j-api/2.0.1", "com/mojang/brigadier/1.1.8"]:
    classpath.extend(sorted((lib / group).rglob("*.jar")))
with TemporaryDirectory(dir=args.output.resolve().parent) as scratch:
    (Path(scratch) / "org/ylmcl/capture").mkdir(parents=True)
    subprocess.run([str(args.javac), "--release", "17", "-proc:none", "-d", scratch,
                    "-cp", os.pathsep.join(str(p.resolve(strict=True)) for p in classpath),
                    str(here / "FrozenWorld.java"), str(here / "WorldCapture.java")], check=True)
    with ZipFile(args.output, "x") as jar:
        for f in sorted(Path(scratch).rglob("*.class")):
            jar.writestr(ZipInfo(f.relative_to(scratch).as_posix()), f.read_bytes(), ZIP_DEFLATED)
        for name in ["META-INF/mods.toml", "LICENSE-AdvancedBackups"]:
            jar.writestr(ZipInfo(name), (here / name).read_text(encoding="utf8").encode(), ZIP_DEFLATED)
