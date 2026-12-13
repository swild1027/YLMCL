"""Inspect the two Windows archives without running or extracting their contents."""
import base64
import hashlib
import json
import sys
from pathlib import Path
from zipfile import ZipFile

pair = {"ylmcl-gpui.exe", "ylmcl-session-supervisor.exe"}
core = {"ylmcl-server-suite.exe", "index.html", "console.js", "console.css"}
extras = {"command_block.png", "YlmclPermissions.jar"}


def validate(condition, message):
    if not condition:
        raise ValueError(message)


def asset(path, launcher):
    data = Path(path)
    size = data.stat().st_size
    validate(0 < size <= 300 * 1024**2, "package size")
    with data.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    with ZipFile(data) as archive:
        names = set(archive.namelist())
        validate(len(names) == len(archive.infolist()), "duplicate entry")
        if launcher:
            validate(names == pair, "launcher must include exactly the matching pair")
        else:
            for name in ["release.json", "release.sig"]:
                names.remove(name)
                validate(archive.getinfo(name).file_size <= 16384, "signature record size")
            validate(core <= names <= core | extras, "unexpected suite contents")
        inventory = {}
        for name in sorted(names):
            length = archive.getinfo(name).file_size
            limit = 300 * 1024**2 if launcher else 65536 if name in extras else 100 * 1024**2
            validate(length <= limit, "oversized member")
            with archive.open(name) as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            inventory[name] = {"size": length, "sha256": digest}
        result = {"size": size, "sha256": sha, "inventory": inventory}
        if not launcher:
            raw = archive.read("release.json")
            info = json.loads(raw)
            validate(info["files"] == inventory and info["id"] == "ylmcl.server-suite"
                     and info["protocol"] == 1 and info["platform"] == "windows-x64",
                     "suite manifest mismatch")
            result.update(payload=base64.b64encode(raw).decode("ascii"),
                          signature=archive.read("release.sig").hex(), version=info["version"])
        return result


if __name__ == "__main__":
    print(json.dumps([asset(sys.argv[1], True), asset(sys.argv[2], False)]))
