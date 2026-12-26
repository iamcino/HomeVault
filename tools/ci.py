"""Says which checks a pull request needs, from the files it changes.

    python3 tools/ci.py BASE            what CI runs for the changes since BASE
    python3 tools/ci.py BASE HEAD       the same for two commits

A crate is checked when it, a crate it rests on, or one of its libraries in
Cargo.lock changed. Texts, pictures of the README and a new version number need
no checks. What cannot be told apart runs everything.
"""

import os
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
# They hold code that only Windows compiles.
WINDOWS = {"agents", "app", "cli", "client", "server", "setup"}
BROWSER = {"web", "web-town"}
# Files outside of a crate that are built into it.
INSIDE = {"skills/home-vault-gateway/": ["agents", "cli"], "skills/home-vault/": ["cli"]}
ALL = re.compile(r"\.github/(workflows/(ci|cache)\.yml|actions/)|tools/ci\.py|\.cargo/|rust-toolchain|rustfmt|clippy")


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True, text=True).stdout


def read(commit, path):
    try:
        return tomllib.loads(git("show", f"{commit}:{path}"))
    except subprocess.CalledProcessError:
        return {}


def members(commit):
    """The crates, each with those of ours it rests on: always, only outside of
    browsers, and only in its tests."""
    found = {}
    for path in git("ls-tree", "-r", "--name-only", commit, "crates").split():
        if not re.fullmatch(r"crates/[^/]+/Cargo.toml", path):
            continue
        crate = read(commit, path)
        native = [part for of, part in crate.get("target", {}).items() if "not(target_arch = \"wasm32\")" in of]
        parts = [crate, *(part for part in crate.get("target", {}).values() if part not in native)]
        ours = lambda parts, *kinds: {
            name.removeprefix("vault-") for part in parts for kind in kinds for name in part.get(kind, {}) if name.startswith("vault-")
        }
        found[path.split("/")[1]] = (
            ours(parts, "dependencies", "build-dependencies"),
            ours(native, "dependencies"),
            ours([*parts, *native], "dev-dependencies"),
        )
    return found


def libraries(commit):
    """For each crate the libraries below it, with their versions, but not those
    of our other crates."""
    packages = read(commit, "Cargo.lock").get("package", [])
    by_name = {}
    for one in packages:
        by_name.setdefault(one["name"], []).append(one)

    def below(package):
        for words in package.get("dependencies", []):
            name, *version = words.split()
            yield from (one for one in by_name[name] if not version or one["version"] == version[0])

    found = {}
    for start in packages:
        if "source" in start or not start["name"].startswith("vault-"):
            continue
        seen, left = set(), [start]
        while left:
            for one in below(left.pop()):
                key = (one["name"], one["version"])
                # Ours change by their files, not by their version.
                if "source" in one and key not in seen:
                    seen.add(key)
                    left.append(one)
        found[start["name"].removeprefix("vault-")] = seen
    return found


def without_version(manifest):
    manifest.get("workspace", {}).get("package", {}).pop("version", None)
    return manifest


def checks(base, head):
    files = git("diff", "--name-only", "--no-renames", base, head).split("\n")[:-1]
    crates = members(head)
    everything = any(ALL.match(file) for file in files)
    if "Cargo.toml" in files:
        everything |= without_version(read(base, "Cargo.toml")) != without_version(read(head, "Cargo.toml"))

    # Those whose code changed, those where only the tests did, and those with
    # code that Windows might see in another way.
    changed, tested, on_windows = set(), set(), set()
    for file in files:
        of = [crate for folder, all_ in INSIDE.items() if file.startswith(folder) for crate in all_]
        if match := re.match(r"crates/([^/]+)/(.*)", file):
            of = [match[1]]
            # The page for phones has a test of its own.
            if match[2].endswith((".py", ".md")) or re.match(r"server/src/phone/", file.removeprefix("crates/")):
                continue
            if re.match(r"tests/|examples/|src/tests\.rs", match[2]):
                tested.update(of)
                on_windows.update(of)
                continue
        changed.update(of)
        if not file.endswith((".slint", ".html", ".css", ".js", ".md", ".png", ".webp", ".svg")):
            on_windows.update(of)

    now, before = libraries(head), libraries(base)
    raised = {crate for crate in crates if now.get(crate) != before.get(crate)}
    names = {name for crate in raised for name, _ in now.get(crate, set()) ^ before.get(crate, set())}
    changed |= raised
    on_windows |= raised

    def above(some, in_browsers):
        some = set(some)
        while more := {crate for crate, (on, native, _) in crates.items() if (on if in_browsers else on | native) & some} - some:
            some |= more
        return some

    affected = above(changed, False)
    in_browsers = above(changed, True) & BROWSER
    tested |= affected | {crate for crate, (*_, on) in crates.items() if on & affected}
    if everything:
        tested = on_windows = set(crates)
        in_browsers = BROWSER
    tested &= set(crates)

    def touched(pattern):
        return everything or any(re.match(pattern, file) for file in files)

    windows_library = any(name.startswith("windows") for name in names)
    web = bool(in_browsers) or touched(r"extension/(src/|pack\.py|tests/common\.py)")
    # The server that the pages talk to.
    server = touched(r"crates/server/src/(http|asks)\.rs")
    options = lambda some: " ".join(f"-p vault-{crate}" for crate in sorted(some))
    return {
        "format": touched(r".*\.rs$"),
        "linux": options(tested - BROWSER),
        # Whether it still compiles, and the tests of what changed itself.
        "windows": options(tested & WINDOWS if on_windows else ()),
        "windows_tests": options(on_windows & tested & WINDOWS),
        "package": windows_library or touched(r"packaging/windows/(AppxManifest|pack|test\.|images)|crates/app/(src/(main|windows|host)|build\.rs)"),
        "installer": bool(raised & {"setup"}) or windows_library or touched(r"packaging/windows/(setup|test-setup)|crates/setup/|crates/cli/src/main"),
        "login_script": touched(r"skills/home-vault-gateway/|crates/agents/src/gateway|crates/cli/tests/"),
        "web": options(in_browsers),
        "chromium": web or server or touched(r"extension/tests/chromium\.py"),
        "firefox": web or touched(r"extension/tests/gecko\.py"),
        "phone": server or touched(r"crates/server/(src/(phone/|push)|tests/phone\.py)|crates/core/src/phone|extension/tests/common\.py"),
        "pages": web or server or touched(r"extension/(web/|tests/web\.py)|crates/server/(build\.rs|src/web\.rs)"),
    }


if __name__ == "__main__":
    found = checks(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "HEAD")
    lines = [f"{name}={str(value).lower() if isinstance(value, bool) else value}" for name, value in found.items()]
    print("\n".join(lines))
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
            out.write("\n".join(lines) + "\n")
