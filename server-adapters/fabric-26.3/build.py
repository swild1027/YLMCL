"""Build the server-only bridge from a Fabric 0.20.1 installer layout and Mojang's 26.3 bundler."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

parser = argparse.ArgumentParser(description=__doc__)
for arg in ("runtime", "javac", "output"):
    parser.add_argument(arg, type=Path)
args = parser.parse_args()
here = Path(__file__).resolve().parent
forge = here.parent / "forge-1.20.1"
libraries = args.runtime / "libraries"
with TemporaryDirectory(dir=args.output.resolve().parent) as directory:
    scratch = Path(directory)
    classes = scratch / "classes"
    classes.mkdir()
    with ZipFile(args.runtime / "server.jar") as bundle:
        game = bundle.read("META-INF/versions/26.3/server-26.3.jar")
    if hashlib.sha256(game).hexdigest() != "a362163eec5d1612d520772bc16e5b39c09e3b234fdc045f56bf544284ee8ae6":
        raise ValueError("Expected the official 26.3 server")
    core = scratch / "server.jar"
    core.write_bytes(game)
    cp = [core, libraries / "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar",
          libraries / "net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar"]
    for artifact in ("asm", "asm-tree"):
        cp.append(libraries / f"org/ow2/asm/{artifact}/9.10.1/{artifact}-9.10.1.jar")
    subprocess.run([args.javac, "--release", "17", "-proc:none", "-cp",
                    os.pathsep.join(str(p.resolve(strict=True)) for p in cp), "-d", classes,
                    *sorted(here.glob("*.java")), forge / "FrozenWorld.java"], check=True)
    with ZipFile(args.output, "x") as jar:
        for f in sorted(classes.rglob("*.class")):
            jar.writestr(ZipInfo(f.relative_to(classes).as_posix()), f.read_bytes(), ZIP_DEFLATED)
        for f in (here / "fabric.mod.json", here / "ylmcl-capture.mixins.json", forge / "LICENSE-AdvancedBackups"):
            jar.writestr(ZipInfo(f.name), f.read_text(encoding="utf8").encode(), ZIP_DEFLATED)
