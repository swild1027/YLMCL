"""Package the signed or unsigned embedded Windows build without exposing helpers."""
import argparse
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


def player_zip(launcher: Path, supervisor: Path, output: Path):
    main = launcher.read_bytes()
    helper = supervisor.read_bytes()
    digest = sha256(helper).hexdigest()
    if not main.startswith(b"MZ") or not helper.startswith(b"MZ") or len(helper) < 65536:
        raise ValueError("expected Windows executables")
    if helper not in main or digest.encode("ascii") not in main:
        raise ValueError("the launcher must embed this supervisor and its digest")
    with ZipFile(output, "x", ZIP_DEFLATED, compresslevel=8) as archive:
        archive.writestr("YLMCL.exe", main)
    with ZipFile(output) as archive:
        if archive.namelist() != ["YLMCL.exe"] or archive.read("YLMCL.exe") != main:
            raise ValueError("unexpected player package contents")
    print("player ZIP", output.name, sha256(output.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for argument in ("launcher", "supervisor", "output"):
        parser.add_argument(argument, type=Path)
    args = parser.parse_args()
    player_zip(args.launcher, args.supervisor, args.output)
