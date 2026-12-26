#!/usr/bin/env python3
"""Shows the guard good and bad histories, in a repository made for this."""

import os
import pathlib
import subprocess
import sys
import tempfile

GUARD = pathlib.Path(__file__).resolve().parent / "assert_main_authors.py"
CINO = ("Cino", "3177672+iamcino@users.noreply.github.com")
WEB = ("GitHub", "noreply@github.com")
BOT = ("github-actions[bot]", "41898282+github-actions[bot]@users.noreply.github.com")
STRANGER = ("Someone", "someone@example.com")


def git(*args, author=CINO, committer=CINO):
    names = {"GIT_AUTHOR_NAME": author[0], "GIT_AUTHOR_EMAIL": author[1]}
    names |= {"GIT_COMMITTER_NAME": committer[0], "GIT_COMMITTER_EMAIL": committer[1]}
    env = {**os.environ, **names, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
    return subprocess.run(["git", *args], env=env, check=True, capture_output=True, text=True).stdout.strip()


def commit(author=CINO, committer=CINO):
    git("commit", "--allow-empty", "-qm", "x", author=author, committer=committer)


def ends(code, *args, says=""):
    done = subprocess.run([sys.executable, GUARD, *args], capture_output=True, text=True)
    assert done.returncode == code, (args, done)
    assert says in done.stdout, (args, done)


def main():
    git("init", "-qb", "main")
    commit()
    start = git("rev-parse", "HEAD")

    def fresh(*who, **what):
        git("checkout", "-qB", "main", start)
        commit(*who, **what)

    ends(0, f"{start}..{start}", says="0 commits")
    ends(0, says="1 commits")
    fresh(CINO, WEB)
    ends(0, "--strict-identity", f"{start}..HEAD", says="1 commits")
    fresh(("iamcino", CINO[1]), WEB)
    ends(0, "--strict-identity", f"{start}..HEAD")
    for wrong in (STRANGER, BOT, WEB, ("Cino", STRANGER[1]), ("Someone", CINO[1]), ("Claude", "noreply@anthropic.com")):
        fresh(wrong)
        ends(1, f"{start}..HEAD", says="1 not by Cino")
        ends(1, git("rev-parse", "HEAD"), says="1 not by Cino")
    fresh(CINO, BOT)
    ends(0, f"{start}..HEAD")
    ends(1, "--strict-identity", f"{start}..HEAD")

    # A merge by Cino that brings a commit of someone else.
    fresh()
    git("checkout", "-qb", "side", start)
    commit(STRANGER)
    git("checkout", "-q", "main")
    git("merge", "-q", "--no-ff", "-m", "Merge", "side")
    ends(1, f"{start}..HEAD", says="3 commits, 1 not by Cino")

    ends(2, "nothing..HEAD")
    ends(2, "")
    ends(2, "--wrong")
    ends(2, start, start)
    print("the guard lets only Cino through")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        os.chdir(folder)
        main()
