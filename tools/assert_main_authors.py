#!/usr/bin/env python3
"""Author guard: every commit that enters main is authored by Cino.

    python3 tools/assert_main_authors.py OLD..NEW

The whole range is checked, with the commits a merge brings in. The author must
be one of the owner's identities. So must the committer, or it is GitHub's own
(a squash merge on the web), which never makes up for a foreign author.

Exit 0: the range is clean. The number of commits is printed, also when it is 0.
Exit 1: foreign commits, each one named.
Exit 2: a wrong call or a git error. Never 0 when nothing could be checked.
"""
import subprocess
import sys

OWNER_EMAILS = (
    "duongtheson@proton.me",
    "iamcino@yahoo.com",
    "dtson.us@gmail.com",
    "bmt.cino@gmail.com",
    "techlab.cino@gmail.com",
    "iamcino@live.com",
)
# What GitHub writes for the owner's merges on the web. The number is the id of
# the account, so no other account has this address.
OWNER_NOREPLY = "3177672+iamcino@users.noreply.github.com"
OWNER_IDENTITIES = {("Cino", email) for email in (*OWNER_EMAILS, OWNER_NOREPLY)} | {
    ("iamcino", "iamcino@yahoo.com"),
    ("iamcino", OWNER_NOREPLY),
}
WEB_FLOW_COMMITTER = ("GitHub", "noreply@github.com")
FIELDS = 5


class GuardError(Exception):
    pass


def git(*args):
    try:
        proc = subprocess.run(["git", *args], capture_output=True)
    except OSError as exc:
        raise GuardError(f"cannot run git: {exc}") from exc
    if proc.returncode != 0:
        raise GuardError(f"git {args[0]} failed: {proc.stderr.decode('utf-8', 'replace').strip()}")
    return proc.stdout.decode("utf-8", "replace")


def ends_of(range_expr):
    """Both ends, always named: git reads a missing one as HEAD, and the range
    could then be empty and pass."""
    old, dots, new = range_expr.partition("..")
    if not dots or not old or not new or old.startswith("-") or ".." in new or new.startswith("."):
        raise GuardError(f"range must look like OLD..NEW, not {range_expr!r}")
    return old, new


def commits_of(range_expr):
    ends_of(range_expr)
    # NUL cannot be part of a name, so nothing in a commit can shift the fields.
    out = git("log", "--no-show-signature", "-z", "--format=%H%x00%an%x00%ae%x00%cn%x00%ce", range_expr, "--")
    parts = out.split("\0")[:-1]
    if len(parts) % FIELDS:
        raise GuardError("cannot read the output of git log")
    return [parts[i:i + FIELDS] for i in range(0, len(parts), FIELDS)]


def is_owned(commit):
    _, name, email, committer, committer_email = commit
    return (name, email) in OWNER_IDENTITIES and (
        (committer, committer_email) in OWNER_IDENTITIES
        or (committer, committer_email) == WEB_FLOW_COMMITTER
    )


def main(argv):
    if len(argv) != 2:
        print("usage: assert_main_authors.py OLD..NEW", file=sys.stderr)
        return 2
    try:
        commits = commits_of(argv[1])
    except GuardError as exc:
        print(f"author guard: {exc}", file=sys.stderr)
        return 2
    foreign = [commit for commit in commits if not is_owned(commit)]
    print(f"author guard: {len(commits)} commit(s) in {argv[1]}, {len(foreign)} foreign")
    for sha, name, email, committer, committer_email in foreign:
        print(f"foreign: {sha} by {name} <{email}>, committed by {committer} <{committer_email}>")
    return 1 if foreign else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
