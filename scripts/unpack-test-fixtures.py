"""Extract only the bounded, digest-pinned JSON members used by M4 tests."""
import hashlib
import json
from pathlib import Path
import re
import sys
from urllib.parse import urlsplit
from zipfile import ZipFile


def restore(archive, member, relative, digest):
    if not re.fullmatch(r"(?:[\w.-]+/)?[\w.-]+\.json", relative) or ".." in relative:
        raise ValueError(f"Unexpected fixture destination: {relative}")
    output = root / relative
    if output.is_file():
        data = output.read_bytes()
        if len(data) <= 1024 * 1024 and hashlib.sha256(data).hexdigest() == digest:
            print(f"Verified {relative}")
            return
        raise ValueError(f"Refusing to overwrite changed fixture: {output}")
    with ZipFile(archive) as reader:
        entry = reader.getinfo(member)
        if entry.file_size > 1024 * 1024:
            raise ValueError(f"Unexpected fixture size: {member}")
        data = reader.read(entry)
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Unexpected fixture SHA-256: {relative}")
    output.parent.mkdir(exist_ok=True)
    try:
        with output.open("xb") as file:
            file.write(data)
    except FileExistsError:
        if output.read_bytes() != data:
            raise ValueError(f"Refusing to overwrite changed fixture: {output}")
    print(f"Verified {relative}")


if __name__ == "__main__":
    root = Path(sys.argv[1])
    for sample in json.loads((root / "sources.json").read_text(encoding="utf-8"))["samples"]:
        if "installer_url" in sample:
            archive_name = Path(urlsplit(sample["installer_url"]).path).name
            archive = root / ".downloads" / archive_name
            restore(archive, "install_profile.json", sample["install_profile"], sample["install_profile_sha256"])
            restore(archive, "version.json", sample["version_document"], sample["version_sha256"])
        else:
            restore(root / sample["file"], "modrinth.index.json", sample["index_file"], sample["index_sha256"])
