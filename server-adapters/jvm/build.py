"""Build a deterministic Java 8 startup agent. No Minecraft JAR, loader SDK or native library."""
import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("javac", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
here = Path(__file__).resolve().parent
with TemporaryDirectory(dir=args.output.resolve().parent) as scratch:
    subprocess.run([args.javac, "--release", "8", "-proc:none", "-encoding", "UTF-8", "-d", scratch, *sorted(here.glob("*.java"))], check=True)
    with ZipFile(args.output, "x") as jar:
        jar.writestr(ZipInfo("META-INF/MANIFEST.MF"), b"Manifest-Version: 1.0\r\nPremain-Class: org.ylmcl.capture.Agent\r\n\r\n")
        for f in sorted(Path(scratch).rglob("*.class")):
            jar.writestr(ZipInfo(f.relative_to(scratch).as_posix()), f.read_bytes(), ZIP_DEFLATED)
        license = here.parent / "forge-1.20.1/LICENSE-AdvancedBackups"
        jar.writestr(ZipInfo(license.name), license.read_text(encoding="utf8").encode(), ZIP_DEFLATED)
