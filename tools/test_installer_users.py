"""Check the account request, password handling and desktop template parity."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/furros_data"))
import installer_cli as planner
import catalog

FIXTURE = "Account-fixture:quote'$*"
REQUEST = dict(username="tester", fullname="Test Account", password=FIXTURE,
               desktop="xfce", lock_root=True, dry_run=True)


@unittest.skipUnless(planner.BINARY.is_file(), "build the Rust installer planner first")
class AccountExecutionTests(unittest.TestCase):
    def public_output(self, request):
        return subprocess.run(
            [str(planner.BINARY), "--create-users"], input=json.dumps(request).encode(),
            capture_output=True, timeout=15,
        )

    @unittest.skipUnless(sys.platform == "linux", "Linux Live execution")
    def test_password_only_enters_the_account_stage_on_stdin(self):
        plan = dict(mode="whole", disk="/dev/vda", offline=True, desktop="xfce", layouts=["us"],
                    username="tester", password=FIXTURE, filesystem="ext4")
        outcome = subprocess.run([str(planner.BINARY), "--interactive", "--dry-run"],
                                 input=json.dumps(plan).encode() + b"\n", capture_output=True, timeout=20)
        self.assertEqual(outcome.returncode, 0)
        self.assertNotIn(FIXTURE.encode(), outcome.stdout + outcome.stderr)
        self.assertNotIn(FIXTURE, " ".join(outcome.args))
        self.assertIn(b"@@S user", outcome.stdout)

    def test_success_and_failure_responses_do_not_include_the_credentials(self):
        for changed, expected_code in (
            ({}, 0), ({"password": FIXTURE + "\nextra"}, 2),
            ({"command": [FIXTURE]}, 2), ({"username": "--" + FIXTURE}, 2),
            ({"dry_run": False, "target": None}, 2),
        ):
            with self.subTest(case=next(iter(changed), "success")):
                outcome = self.public_output(dict(REQUEST, **changed))
                self.assertEqual(outcome.returncode, expected_code)
                self.assertNotIn(FIXTURE.encode(), outcome.stdout + outcome.stderr)
                if expected_code == 0:
                    answer = json.loads(outcome.stdout)
                    self.assertTrue(answer["root_locked"])
                    self.assertNotIn("password", answer)

    def test_all_desktop_templates_match_the_installer_catalogue(self):
        for desktop in catalog.DESKTOPS:
            name = desktop["id"]
            templates = list(catalog.TILING_CONFIGS.get(name, ()))
            if name == "awesome":
                templates.append("awesome/rc.lua")
            result = planner.call("--create-users", dict(REQUEST, desktop=name, lock_root=False))
            self.assertEqual(result["templates"], templates)
            self.assertFalse(result["root_locked"])


if __name__ == "__main__":
    unittest.main()
