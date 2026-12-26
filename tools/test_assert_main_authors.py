#!/usr/bin/env python3
"""Tests of tools/assert_main_authors.py, on throwaway repositories."""
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

TOOLS = pathlib.Path(__file__).resolve().parent
CINO = ("Cino", "duongtheson@proton.me")
AGENT = ("Agent", "agent@example.com")
WEB = ("GitHub", "noreply@github.com")


class Repo:
    """A throwaway repository, away from the settings of this computer."""

    def __init__(self, folder):
        self.folder = folder
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        self.git("init", "-q", "-b", "main")
        self.base = self.commit(CINO)

    def git(self, *args, **env):
        return subprocess.run(["git", *args], cwd=self.folder, env={**self.env, **env},
                              check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, author, committer=None, command=("commit", "-q", "--allow-empty", "-m", "x")):
        committer = committer or author
        self.git(*command, GIT_AUTHOR_NAME=author[0], GIT_AUTHOR_EMAIL=author[1],
                 GIT_COMMITTER_NAME=committer[0], GIT_COMMITTER_EMAIL=committer[1])
        return self.git("rev-parse", "HEAD")

    def run(self, script, *args, stdin=""):
        proc = subprocess.run([sys.executable, str(TOOLS / script), *args], cwd=self.folder, env=self.env,
                              input=stdin, capture_output=True, text=True)
        return proc.returncode, proc.stdout + proc.stderr


class Case(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        self.repo = Repo(folder.name)

    def guard(self, *args):
        return self.repo.run("assert_main_authors.py", *args)

    def assert_passes(self, author, committer=None):
        self.repo.commit(author, committer)
        code, out = self.guard("HEAD~1..HEAD")
        self.assertEqual(code, 0, out)
        self.assertIn("1 commit(s)", out)

    def assert_blocked(self, author, committer=None):
        sha = self.repo.commit(author, committer)
        code, out = self.guard("HEAD~1..HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn(sha, out)

    def test_six_emails(self):
        for email in ("duongtheson@proton.me", "iamcino@yahoo.com", "dtson.us@gmail.com",
                      "bmt.cino@gmail.com", "techlab.cino@gmail.com", "iamcino@live.com"):
            with self.subTest(email):
                self.assert_passes(("Cino", email))

    def test_squash_on_the_web(self):
        for name in ("Cino", "iamcino"):
            for email in ("iamcino@yahoo.com", "3177672+iamcino@users.noreply.github.com"):
                with self.subTest(f"{name} {email}"):
                    self.assert_passes((name, email), WEB)

    def test_foreign_author(self):
        self.assert_blocked(AGENT)

    def test_foreign_author_with_an_accepted_committer(self):
        for committer in (CINO, WEB):
            with self.subTest(committer[0]):
                self.assert_blocked(AGENT, committer)

    def test_foreign_committer(self):
        self.assert_blocked(CINO, AGENT)

    def test_bot(self):
        bot = ("github-actions[bot]", "41898282+github-actions[bot]@users.noreply.github.com")
        self.assert_blocked(bot, WEB)

    def test_other_email(self):
        for email in ("cino@example.com", "iamcino@users.noreply.github.com",
                      "1+iamcino@users.noreply.github.com"):
            with self.subTest(email):
                self.assert_blocked(("Cino", email))

    def test_wrong_name(self):
        self.assert_blocked(("Agent", CINO[1]))
        self.assert_blocked(("iamcino", CINO[1]))

    def test_merge_that_brings_a_foreign_author(self):
        self.repo.git("switch", "-q", "-c", "side")
        foreign = self.repo.commit(AGENT)
        self.repo.git("switch", "-q", "main")
        self.repo.commit(CINO)
        self.repo.commit(CINO, command=("merge", "-q", "--no-ff", "-m", "x", "side"))
        code, out = self.guard(f"{self.repo.base}..HEAD")
        self.assertEqual(code, 1, out)
        self.assertIn(foreign, out)
        self.assertIn("3 commit(s)", out)

    def test_empty_range_says_so(self):
        code, out = self.guard("HEAD..HEAD")
        self.assertEqual(code, 0, out)
        self.assertIn("0 commit(s)", out)

    def test_broken_ranges(self):
        self.repo.commit(AGENT)
        for args in ([], [""], ["HEAD"], [".."], ["..HEAD"], ["HEAD.."], ["HEAD~1...HEAD"], ["--all"],
                     ["--since=1..2"], ["no-such..HEAD"], ["0" * 40 + "..HEAD"], ["HEAD~1..HEAD", "more"]):
            with self.subTest(args):
                code, out = self.guard(*args)
                self.assertEqual(code, 2, out)

    def test_outside_a_repository(self):
        with tempfile.TemporaryDirectory() as folder:
            self.repo.folder = folder
            code, out = self.guard("HEAD~1..HEAD")
            self.assertEqual(code, 2, out)


if __name__ == "__main__":
    unittest.main()
