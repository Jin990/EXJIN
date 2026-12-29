"""Regression tests for the candidate clean-checkout gate."""
from pathlib import Path
import subprocess
import tempfile
import unittest


CHECK = Path(__file__).resolve().parents[1] / "check-clean-checkout.sh"


class CheckoutTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.git("init", "-q")
        self.git("config", "user.name", "Fixture")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "core.autocrlf", "false")
        (self.root / ".gitattributes").write_bytes(
            b"*.rs text eol=lf\n*.mjs text eol=lf\n*.ps1 text eol=crlf\n"
        )
        (self.root / "fixture.rs").write_bytes(b"fn main() {}\n")
        (self.root / "fixture.ps1").write_bytes(b"Write-Host test\n")
        self.git("add", ".")
        self.git("commit", "-qm", "clean fixture")
        # Force the specified CRLF representation into the working tree.
        (self.root / "fixture.ps1").unlink()
        self.git("checkout", "--", "fixture.ps1")

    def git(self, *args, data=None):
        result = subprocess.run(
            ["git", *args], cwd=self.root, input=data, check=True,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        return result.stdout.decode().strip()

    def check(self):
        return subprocess.run(
            ["bash", str(CHECK)], cwd=self.root, capture_output=True, text=True
        )

    def raw_commit(self, name, content):
        blob = self.git("hash-object", "-w", "--no-filters", "--stdin", data=content)
        self.git("update-index", "--add", "--cacheinfo", f"100644,{blob},{name}")
        tree = self.git("write-tree")
        commit = self.git("commit-tree", tree, "-p", "HEAD", "-m", "raw fixture")
        self.git("reset", "--hard", commit)

    def test_clean_index_allows_intentional_crlf_checkout(self):
        self.assertEqual((self.root / "fixture.ps1").read_bytes(), b"Write-Host test\r\n")
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_mixed_committed_blob_is_rejected_and_named(self):
        self.raw_commit("fixture.mjs", b"// first\n// last\r\n")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Noncanonical tracked line endings", result.stderr)
        self.assertIn("fixture.mjs", result.stderr)
        self.assertIn("i/mixed", result.stderr)

    def test_crlf_index_blob_is_rejected_even_for_crlf_checkout(self):
        self.raw_commit("fixture.ps1", b"Write-Host test\r\n")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("fixture.ps1", result.stderr)
        self.assertIn("i/crlf", result.stderr)

    def test_other_working_tree_changes_are_rejected_and_named(self):
        (self.root / "fixture.rs").write_bytes(b"fn main() { println!(\"changed\"); }\n")
        (self.root / "unexpected.txt").write_bytes(b"untracked\n")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unexpected working-tree changes", result.stderr)
        self.assertIn("fixture.rs", result.stderr)
        self.assertIn("unexpected.txt", result.stderr)


if __name__ == "__main__":
    unittest.main()
