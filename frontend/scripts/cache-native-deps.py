"""Optional Cargo download recovery using official archives and the committed lock.

Python >=3.11. Run from frontend/: python scripts/cache-native-deps.py
Does not change registries, dependency versions, TLS checks or Cargo configuration.
"""
import concurrent.futures
import hashlib
import os
from pathlib import Path
import time
import tomllib
import urllib.request


def main():
    root = Path(__file__).resolve().parents[1]
    lock = tomllib.loads((root / "src-tauri/Cargo.lock").read_text("utf-8"))
    cargo_root = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    cache = cargo_root / "registry/cache/index.crates.io-1949cf8c6b5b557f"
    cache.mkdir(parents=True, exist_ok=True)
    packages = [p for p in lock["package"] if p.get("source", "").startswith("registry+")]
    if any(p["source"] != "registry+https://github.com/rust-lang/crates.io-index" for p in packages):
        raise SystemExit("This recovery helper only supports the official crates.io registry")

    def fetch(package):
        name = package["name"] + "-" + package["version"] + ".crate"
        destination = cache / name
        if destination.exists() and hashlib.sha256(destination.read_bytes()).hexdigest() == package["checksum"]:
            return
        for attempt in range(3):
            try:
                url = "https://static.crates.io/crates/" + package["name"] + "/" + name
                with urllib.request.urlopen(url, timeout=30) as response:
                    data = response.read()
                if hashlib.sha256(data).hexdigest() != package["checksum"]:
                    raise ValueError("Cargo.lock checksum mismatch: " + name)
                temporary = destination.with_suffix(".bootstrap")
                temporary.write_bytes(data)
                temporary.replace(destination)
                return
            except Exception:
                if attempt == 2:
                    raise
                time.sleep(1)

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        for _ in pool.map(fetch, packages):
            pass
    print(f"Verified {len(packages)} official archives against Cargo.lock SHA-256")


if __name__ == "__main__":
    main()
