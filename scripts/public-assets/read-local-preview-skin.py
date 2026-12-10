"""Read one original 26.2 skin from a user-supplied local client JAR.

Offline; never reads account data, extracts directories or modifies the JAR.
Import the resulting PNG with the launcher's existing local skin control.
"""
import argparse
import hashlib
from pathlib import Path
from zipfile import ZipFile

CLIENT_SHA1 = "2dc72797acbc1b63fc16a11c4ac393605f453754"
MODELS = ("wide", "slim")
NAMES = ("alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri")


def read_skin(client, model, name, expected=CLIENT_SHA1):
    if model not in MODELS or name not in NAMES:
        raise ValueError("Unsupported preview skin")
    if not client.is_file() or client.stat().st_size > 64 * 1024 * 1024:
        raise ValueError("Select a local Java 26.2 client JAR")
    with client.open("rb") as source:
        if hashlib.file_digest(source, "sha1").hexdigest() != expected:
            raise ValueError("This is not the exact Java 26.2 client recorded in the release manifest")
        source.seek(0)
        member = f"assets/minecraft/textures/entity/player/{model}/{name}.png"
        with ZipFile(source) as archive:
            entry = archive.getinfo(member)
            if entry.file_size > 256 * 1024:
                raise ValueError("Skin exceeds the launcher's input limit")
            png = archive.read(entry)
    dimensions = b"\0\0\0@\0\0\0@"
    if not png.startswith(b"\x89PNG\r\n\x1a\n") or png[12:24] != b"IHDR" + dimensions:
        raise ValueError("Expected an original 64×64 PNG preview skin")
    return png


def write_local(output, png):
    output = output.resolve()
    if output.suffix.lower() != ".png" or any((p / ".git").exists() for p in output.parents):
        raise ValueError("Choose a PNG destination outside all Git worktrees")
    with output.open("xb") as file:
        file.write(png)


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("client", type=Path)
    args.add_argument("output", type=Path)
    args.add_argument("--model", choices=MODELS, required=True)
    args.add_argument("--skin", choices=NAMES, required=True)
    request = args.parse_args()
    try:
        write_local(request.output, read_skin(request.client, request.model, request.skin))
    except (OSError, ValueError, KeyError) as error:
        args.exit(1, f"{error}\n")
