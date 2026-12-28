import os
from pathlib import Path
import subprocess
import tempfile
import unittest


WRAPPER = Path(__file__).resolve().parents[1] / "with-target.sh"


class BuildTargetTest(unittest.TestCase):
    def test_removes_only_own_target_on_success_and_failure(self):
        with tempfile.TemporaryDirectory(prefix="quest build ") as tmp:
            root = Path(tmp)
            sibling = root / "nfs5-vr-build.existing"
            sibling.mkdir()
            for code in (0, 17):
                result = subprocess.run(
                    ["sh", WRAPPER, "sh", "-eu", "-c",
                     'echo "$CARGO_TARGET_DIR"; touch "$CARGO_TARGET_DIR/output"; exit "$1"', "test", str(code)],
                    env={**os.environ, "TMPDIR": tmp, "CARGO_TARGET_DIR": ""},
                    text=True, stdout=subprocess.PIPE,
                )
                self.assertEqual(result.returncode, code)
                target = Path(result.stdout.strip())
                self.assertEqual(target.parent, root)
                self.assertFalse(target.exists())
                self.assertTrue(sibling.is_dir())

    def test_explicit_target_survives(self):
        with tempfile.TemporaryDirectory() as tmp:
            subprocess.run(
                ["sh", WRAPPER, "sh", "-eu", "-c", 'touch "$CARGO_TARGET_DIR/output"'],
                env={**os.environ, "CARGO_TARGET_DIR": tmp}, check=True,
            )
            self.assertTrue((Path(tmp) / "output").is_file())
