"""Check the account request, password handling and desktop template parity."""
import json
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
if os.name == "nt":
    with patch.dict(sys.modules, {"fcntl": ModuleType("fcntl")}):
        import backend
else:
    import backend

planner = backend.planner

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

    def test_password_only_enters_the_account_stage_on_stdin(self):
        plan = dict(username="tester", desktop="xfce", password=FIXTURE, _mounted_target="/dev/vda2")
        with (patch.object(backend, "DRY", False), patch.object(backend, "run") as run):
            backend.users(plan)
        arguments = run.call_args.args[0]
        self.assertEqual(arguments, [str(planner.BINARY), "--create-users"])
        self.assertNotIn(FIXTURE, " ".join(arguments))
        request = json.loads(run.call_args.kwargs["input"])
        self.assertEqual(request["password"], FIXTURE)
        self.assertEqual(request["target"], "/dev/vda2")
        self.assertTrue(request["lock_root"])
        self.assertFalse(request["dry_run"])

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
        for desktop in backend.catalog.DESKTOPS:
            name = desktop["id"]
            templates = list(backend.catalog.TILING_CONFIGS.get(name, ()))
            if name == "awesome":
                templates.append("awesome/rc.lua")
            result = planner.call("--create-users", dict(REQUEST, desktop=name, lock_root=False))
            self.assertEqual(result["templates"], templates)
            self.assertFalse(result["root_locked"])


if __name__ == "__main__":
    unittest.main()
