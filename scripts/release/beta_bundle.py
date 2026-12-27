"""Assemble only the known launch files. The calling process verifies the suite signature."""
import hashlib
import json
import re
import sys
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED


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
        check("请先完整解压".encode("utf-16le") in binary, "not the closed beta launcher")


def assemble(edition, revision, launcher, supervisor, suite, pair, product):
    check(re.fullmatch(r"\d+\.\d+\.\d+-beta\.\d+(-HF[1-9]\d*)?", edition), "invalid version")
    version = edition.split("-HF")[0]
    display_version = Path("scripts/release/product-version.txt").read_text(encoding="utf-8").strip()
    check(re.fullmatch(r"\d+\.\d+(?:\.\d+)?", display_version), "invalid product version")
    check(re.fullmatch(r"[0-9a-f]{40}", revision), "invalid revision")
    check_binary(launcher.read_bytes(), version, True)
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

    guide = Path("scripts/release/playtest.txt").read_text(encoding="utf-8").replace("@VERSION@", display_version)
    if edition != version:
        guide = guide.replace("资料和换版", "资料和换版\n  本版沿用此前内测的服主套件，无需重新载入或解除配对。")
    guide = guide.replace("\n", "\r\n").encode("utf-8-sig")
    prefix = f"YLMCL {display_version}/"
    files = {
        "YLMCL.exe": launcher,
        "runtime/ylmcl-session-supervisor.exe": supervisor,
        f"开服/YLMCL-Server-{display_version}.zip": suite,
        "关于/开源致谢.txt": Path("desktop-gpui/assets/thanks.txt"),
        "关于/LICENSE.txt": Path("LICENSE"),
        "关于/NOTICE.txt": Path("NOTICE"),
        "关于/THIRD-PARTY.md": Path("THIRD-PARTY.md"),
    }
    for path in sorted(Path("LICENSES").glob("*.txt")):
        files["关于/LICENSES/" + path.name] = path
    with ZipFile(product, "x", compression=ZIP_DEFLATED, compresslevel=6) as z:
        for name, source in files.items():
            check(source.is_file() and not source.is_symlink(), "expected a regular file")
            z.write(source, prefix+name, compress_type=ZIP_STORED if source == suite else ZIP_DEFLATED)
        z.writestr(prefix+"开始使用.txt", guide)
        z.writestr(prefix+"关于/版本.txt", f"YLMCL {display_version}\r\n\r\n技术信息\r\n内部兼容版本  {version}\r\n构建  {edition}\r\n提交  {revision}\r\n".encode("utf-8-sig"))
    with ZipFile(product) as z:
        check(len(z.infolist()) == len(files)+2 and z.testzip() is None, "unexpected playtest ZIP")
        for name, source in files.items():
            with z.open(prefix+name) as published:
                check(hashlib.file_digest(published, "sha256").hexdigest() == digest(source), name)
        check(z.read(prefix+"开始使用.txt") == guide, "incorrect start guide")
    return {"sha256": digest(product), "bytes": product.stat().st_size, "members": len(files)+2}


if __name__ == "__main__":
    _, mode, version, revision, *paths = sys.argv
    check(mode == "pack" and len(paths) == 5, "expected launcher, supervisor, suite, pair, product")
    print(json.dumps(assemble(version, revision, *map(Path, paths))))
