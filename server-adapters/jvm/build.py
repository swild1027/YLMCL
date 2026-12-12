"""Build the agent with a private ASM namespace; no loader SDK or game classes."""
import argparse
import hashlib
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("javac", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("asm_sources", type=Path, help="org.ow2.asm:asm:9.9.1:sources")
args = parser.parse_args()
here = Path(__file__).resolve().parent
if hashlib.sha256(args.asm_sources.read_bytes()).hexdigest() != "057e39aa1800b25bc8944846a376509990f49b7fe1e07192b1d6e48e1a780eb2":
    parser.error("incorrect ASM source archive")
with TemporaryDirectory(dir=args.output.resolve().parent) as scratch:
    with ZipFile(args.asm_sources) as asm:
        for name in asm.namelist():
            if name.startswith("org/objectweb/asm/") and name.endswith(".java"):
                src = asm.read(name).decode("utf8").replace("@Deprecated(forRemoval = false)", "@Deprecated")
                (Path(scratch) / Path(name).name).write_text(
                    src.replace("org.objectweb.asm", "org.ylmcl.capture.asm")
                       .replace("org/objectweb/asm", "org/ylmcl/capture/asm"), encoding="utf8")
        license_asm = asm.read("org/objectweb/asm/ClassReader.java").split(b"package org")[0]
    subprocess.run([args.javac, "--release", "8", "-proc:none", "-encoding", "UTF-8", "-d", scratch, *sorted(here.glob("*.java")), *sorted(Path(scratch).glob("*.java"))], check=True)
    with ZipFile(args.output, "x") as jar:
        jar.writestr(ZipInfo("META-INF/MANIFEST.MF"), b"Manifest-Version: 1.0\r\nPremain-Class: org.ylmcl.capture.Startup\r\n\r\n")
        for f in sorted(Path(scratch).rglob("*.class")):
            jar.writestr(ZipInfo(f.relative_to(scratch).as_posix()), f.read_bytes(), ZIP_DEFLATED)
        license = here.parent / "forge-1.20.1/LICENSE-AdvancedBackups"
        jar.writestr(ZipInfo(license.name), license.read_text(encoding="utf8").encode(), ZIP_DEFLATED)
        jar.writestr(ZipInfo("LICENSE-ASM"), license_asm, ZIP_DEFLATED)
