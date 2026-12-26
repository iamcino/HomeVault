#!/usr/bin/env python3
"""Makes the packages for Chromium and Firefox out of the one source, and the
pages that the server has for browsers without the extension.

    python3 extension/pack.py [folder]

Each browser gets a folder to load while developing, and a zip file. Needs
`rustup target add wasm32-unknown-unknown` and the version of wasm-bindgen-cli
that Cargo.lock has for wasm-bindgen.
"""

import gzip
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

SOURCE = pathlib.Path(__file__).resolve().parent / "src"
ROOT = SOURCE.parent.parent
WEB = SOURCE.parent / "web"
# What only an extension needs.
ONLY_THERE = {"background.js", "confirm.html", "confirm.js", "content.js", "manifest.json", "offscreen.html", "offscreen.js", "page.js", "popup.html", "popup.js", "setup.html", "vault.html"}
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


def words():
    """What the pages say. A browser puts names in the place of these marks."""
    found = {}
    for language in ("en", "vi"):
        found[language] = {}
        for key, one in json.loads((SOURCE / "_locales" / language / "messages.json").read_text("utf-8")).items():
            marks = {name.lower(): mark["content"] for name, mark in one.get("placeholders", {}).items()}
            found[language][key] = re.sub(r"\$(\w+)\$", lambda mark: marks[mark[1].lower()], one["message"])
    return f"globalThis.homeVaultWords = {json.dumps(found, ensure_ascii=False, separators=(',', ':'))};\n"


def pack_web(parts, folder):
    """The server is built with these, see crates/server/build.rs."""
    shutil.rmtree(folder, ignore_errors=True)
    skip = lambda at, names: {name for name in names if name == "_locales" or (pathlib.Path(at) == SOURCE and name in ONLY_THERE)}
    shutil.copytree(SOURCE, folder, ignore=skip)
    shutil.copytree(WEB, folder, dirs_exist_ok=True)
    shutil.copytree(parts, folder / "wasm")
    (folder / "words.js").write_text(words(), "utf-8")
    for path in [*folder.rglob("*")]:
        if path.suffix in (".html", ".js", ".css", ".wasm"):
            # The same files always give the same bytes.
            path.with_name(f"{path.name}.gz").write_bytes(gzip.compress(path.read_bytes(), 9, mtime=0))
            path.unlink()


if __name__ == "__main__":
    target = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else SOURCE.parent / "dist")
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as made:
        wasm("vault-web", "vault", made)
        wasm("vault-web-town", "town", made)
        for name in ("chromium", "gecko"):
            pack(name, made, target)
            print(target / f"home-vault-{name}.zip")
        pack_web(made, target / "web")
        print(target / "web")
