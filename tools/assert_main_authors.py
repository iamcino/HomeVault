#!/usr/bin/env python3
"""Every commit in a range must be by Cino, merges and what they bring included.

    tools/assert_main_authors.py [--strict-identity] [range or commit]

A range has `..` in it. A commit alone, or nothing for HEAD, means all of its
history. With --strict-identity the committer counts too: Cino, or GitHub for a
pull request that was merged on its pages.

Ends with 0 when all are right, 1 when some are not, and 2 when git or the
arguments are wrong. How many commits it saw is always printed.
"""

import hashlib
import subprocess
import sys

# SHA-256 of "Name <address>", so that the addresses are not in a public file.
OWNERS = {
    "0847878ec46351a55f2d06186725fc6833c4dd66873bf8815231fab9f05d94ff",
    "1c982716d72da68a7d80795554bed1c461ddd992eaf16a9e3c0af4bbfad835b1",
    "39955d9173b2c36d0f6fb1da5114e7fdcdfb937e8eb9eb32899030eaad4cd293",
    "6245ed8ce9440d1e88cd972c64ebbc4ba6a6ed9f7ec5759f19438af25bf43040",
    "b1a9a04413313c013184260727c06ad21ad9c370b13770cdec32f760616edbfd",
    "e17728c2d596dcd69a42efe353ab5e79a37891bb8a61d1dbc46aa039817b68f5",
    "fa108634dc6ddb7610ee40bfec84a73b38d29e002c3a6a510de1507d0631df4f",
}
# What GitHub writes for this account when it merges.
ON_GITHUB = "3177672+iamcino@users.noreply.github.com"
WEB = ("GitHub", "noreply@github.com")
SPLIT = "\x1f"


def is_owner(name, address):
    if address == ON_GITHUB:
        return name in ("Cino", "iamcino")
    return hashlib.sha256(f"{name} <{address}>".encode()).hexdigest() in OWNERS


def commits(wanted):
    form = SPLIT.join(["%H", "%an", "%ae", "%cn", "%ce", "%s"])
    # No replaced names, and nothing that looks like an option.
    command = ["git", "log", "--no-mailmap", f"--format={form}", "--end-of-options", wanted, "--"]
    done = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.returncode:
        print(done.stderr.strip(), file=sys.stderr)
        return None
    return [line.split(SPLIT, 5) for line in done.stdout.split("\n") if line]


def main(given):
    strict = "--strict-identity" in given
    rest = [one for one in given if one != "--strict-identity"]
    if len(rest) > 1 or any(one.startswith("-") or not one for one in rest):
        print(__doc__, file=sys.stderr)
        return 2
    wanted = rest[0] if rest else "HEAD"
    found = commits(wanted)
    if found is None:
        return 2
    wrong = 0
    for commit, name, address, by, by_address, subject in found:
        right = is_owner(name, address)
        if strict:
            right = right and (is_owner(by, by_address) or (by, by_address) == WEB)
        if not right:
            wrong += 1
            print(f"{commit[:12]} by {name} <{address}>, committed by {by} <{by_address}>: {subject}")
    print(f"{wanted}: {len(found)} commits, {wrong} not by Cino")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
