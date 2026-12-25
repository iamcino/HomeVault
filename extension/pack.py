#!/usr/bin/env python3
"""Makes the packages for Chromium and Firefox out of the one source.

    python3 extension/pack.py [folder]

Each browser gets a folder to load while developing, and a zip file. Needs
`rustup target add wasm32-unknown-unknown` and the version of wasm-bindgen-cli
that Cargo.lock has for wasm-bindgen.
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import zipfile

SOURCE = pathlib.Path(__file__).resolve().parent / "src"
ROOT = SOURCE.parent.parent
TARGET = "wasm32-unknown-unknown"


def manifest(browser):
    made = json.loads((SOURCE / "manifest.json").read_text("utf-8"))
    if browser == "chromium":
        del made["browser_specific_settings"], made["background"]["scripts"]
    else:
        del made["key"], made["minimum_chrome_version"]
        made["permissions"].remove("offscreen")
        made["permissions"].remove("favicon")
        del made["background"]["service_worker"]
    return json.dumps(made, indent=2) + "\n"


def wasm(package, name, to):
    """The vault itself is crates/web, and the painter crates/web-town."""
    build = ["cargo", "build", "--locked", "--release", "-p", package, "--target", TARGET]
    build += ["--message-format", "json-render-diagnostics"]
    # wasm-bindgen reads what this would throw away, and drops it afterwards.
    env = {**os.environ, "CARGO_PROFILE_RELEASE_STRIP": "none"}
    out = subprocess.run(build, cwd=ROOT, env=env, check=True, stdout=subprocess.PIPE).stdout
    files = [name for line in out.splitlines() for name in json.loads(line).get("filenames", [])]
    made = next(name for name in files if name.endswith(f"{package.replace('-', '_')}.wasm"))
    bind = ["wasm-bindgen", made, "--target", "web", "--no-typescript"]
    subprocess.run([*bind, "--out-name", name, "--out-dir", str(to)], check=True)


def pack(browser, parts, to):
    folder = to / browser
    shutil.rmtree(folder, ignore_errors=True)
    shutil.copytree(SOURCE, folder)
    shutil.copytree(parts, folder / "wasm")
    (folder / "manifest.json").write_text(manifest(browser), "utf-8")
    with zipfile.ZipFile(to / f"home-vault-{browser}.zip", "w", zipfile.ZIP_DEFLATED) as made:
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                # The same files always give the same package.
                info = zipfile.ZipInfo(path.relative_to(folder).as_posix())
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = 0o644 << 16
                made.writestr(info, path.read_bytes())


if __name__ == "__main__":
    target = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else SOURCE.parent / "dist")
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as made:
        wasm("vault-web", "vault", made)
        wasm("vault-web-town", "town", made)
        for name in ("chromium", "gecko"):
            pack(name, made, target)
            print(target / f"home-vault-{name}.zip")
