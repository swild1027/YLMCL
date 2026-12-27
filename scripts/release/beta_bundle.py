"""Assemble only the known launch files. The calling process verifies the suite signature."""
import hashlib
import json
import re
import sys
from pathlib import Path
from zipfile import ZipFile


def check(valid, reason):
    if not valid:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def check_binary(binary, version, launcher=False):
    check(binary.startswith(b"MZ"), "missing Windows program")
    pe = int.from_bytes(binary[60:64], "little")
    check(binary[pe:pe+6] == b"PE\0\0\x64\x86", "expected Windows x64")
    check(version.encode("utf-16le") in binary, "missing file version")
    home = str(Path.home())
    paths = [home, home.replace("\\", "/"), str(Path.cwd()), "--qa-release", "--ui-replay", "BEGIN PRIVATE KEY"]
    lower = binary.lower()
    for name in paths:
        for encoding in ["utf-8", "utf-16le"]:
            check(name.lower().encode(encoding) not in lower, "unexpected local, QA or private material in program")
    if launcher:
        check("请选择其他文件夹".encode("utf-16le") in binary, "not the closed beta launcher")


def assemble(edition, revision, launcher, supervisor, suite, pair):
    check(re.fullmatch(r"\d+\.\d+\.\d+-beta\.\d+(-HF[1-9]\d*)?", edition), "invalid version")
    version = edition.split("-HF")[0]
    display_version = Path("scripts/release/product-version.txt").read_text(encoding="utf-8").strip()
    check(re.fullmatch(r"\d+\.\d+(?:\.\d+)?", display_version), "invalid product version")
    check(re.fullmatch(r"[0-9a-f]{40}", revision), "invalid revision")
    program = launcher.read_bytes()
    check_binary(program, version, True)
    helper = supervisor.read_bytes()
    offset = program.find(helper)
    check(offset >= 0 and program.find(helper, offset+1) < 0, "missing or ambiguous embedded helper")
    check(suite.read_bytes() not in program, "operator suite must remain separate")
    check_binary(supervisor.read_bytes(), version)
    with ZipFile(suite) as z:
        check_binary(z.read("ylmcl-server-suite.exe"), version)
        check(len(z.infolist()) == 4 and set(z.namelist()) == {
            "ylmcl-server-suite.exe", "release.sig", "release.json", "YlmclPermissions.jar"
        } and z.testzip() is None, "wrong suite contents")
    # Exercise the canonical pair verifier without changing the two online archive formats.
    with ZipFile(pair, "x") as z:
        for file in [launcher, supervisor]:
            z.write(file, file.name)

    return {"sha256": digest(launcher), "bytes": launcher.stat().st_size,
            "embeddedSupervisorOffset": offset, "layout": "split-v1"}


if __name__ == "__main__":
    _, mode, version, revision, *paths = sys.argv
    check(mode == "pack" and len(paths) == 4, "expected launcher, supervisor, suite, pair")
    print(json.dumps(assemble(version, revision, *map(Path, paths))))
