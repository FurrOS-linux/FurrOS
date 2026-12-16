from dataclasses import replace
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_space as space
import furros_dl_nousb as checks

G = checks.GIB
GUID = "11111111-2222-3333-4444-555555555555"
PLAN = space.Layout(0, GUID, GUID, 200*G, 132*G, 100*G, 0, 1048576,
                    ((1048576, 200*G, GUID),), 200*G+2097152)


class SpaceTests(unittest.TestCase):
    def test_limit_diagnostics(self):
        for path, phrase in ((r"\Windows\System32\winevt\Logs\Application.evtx::$DATA", "Windows log"),
                             (r"\Temp\_MEI123:$I30:$INDEX_ALLOCATION", "Temporary"),
                             (r"\pagefile.sys::$DATA", "paging"), (r"\$MFT::$DATA", "NTFS"),
                             (r"\System Volume Information\private", "Restore")):
            self.assertIn(phrase, space.blocker_hint(path, False))

    def test_no_consolidation_on_stale_or_full_disk(self):
        for current in (replace(PLAN, number=1), replace(PLAN, minimum=0), replace(PLAN, free=25*G)):
            with patch.object(space, "inspect", return_value=current), patch.object(space.subprocess, "run") as run:
                self.assertEqual(space.consolidate(PLAN), 414)
                run.assert_not_called()

    def test_consolidation_command(self):
        with (patch.object(space, "inspect", return_value=PLAN), patch.object(space.boot, "system_directory", return_value=Path("system")),
              patch.object(space.subprocess, "CREATE_NO_WINDOW", 0, create=True), patch.object(space.subprocess, "run") as run):
            run.return_value.returncode = 1223
            self.assertEqual(space.consolidate(PLAN), 1223)
            command = run.call_args.args[0][-1]
            self.assertIn("'C:','/X'", command)
            self.assertNotIn("Resize-Partition", command)

    def test_pagefile_hint_cannot_override_windows_limit(self):
        plan = replace(PLAN, minimum=156*G)
        for result in ("pagefile", ""):
            with patch.object(space, "run", return_value=result):
                self.assertEqual(space.pagefile_limit(), bool(result))
                self.assertEqual(plan.limit(5*G), 44)
                with self.assertRaises(ValueError):
                    plan.validate(45, 5*G)
        with patch.object(space, "run", side_effect=OSError):
            self.assertFalse(space.pagefile_limit())

    def test_limit(self):
        self.assertEqual(PLAN.limit(5*G), 68)
        self.assertEqual(replace(PLAN, free=51*G).limit(5*G), 26)
        self.assertEqual(replace(PLAN, minimum=0).limit(5*G), 0)
        for n in (False, 0, 1, 23, 69, -40, "24"):
            with self.assertRaises(ValueError):
                PLAN.validate(n, 5*G)

    def test_free_only_never_resizes(self):
        p = replace(PLAN, gap=24*G, capacity=PLAN.capacity+24*G)
        with patch.object(space, "inspect", return_value=p), patch.object(space, "run") as run:
            space.apply(p, 0)
            run.assert_not_called()

    def test_changed_layout_or_insufficient_space(self):
        for changed in (replace(PLAN, size=199*G), replace(PLAN, disk="other"), replace(PLAN, free=25*G)):
            with patch.object(space, "inspect", return_value=changed), patch.object(space, "run") as run:
                with self.assertRaises(ValueError):
                    space.apply(PLAN, 32)
                run.assert_not_called()

    def test_larger_unrelated_gap(self):
        p = replace(PLAN, gap=40*G, capacity=PLAN.capacity+42*G,
                    parts=PLAN.parts+((PLAN.capacity, G, "recovery"),))
        with self.assertRaises(ValueError):
            p.validate(32, 0)
        self.assertTrue(p.can_use_gap())
        p.validate(42, 0)

    def test_small_efi_and_windows_tail(self):
        c = 1024086507520
        start = 122683392
        p = replace(PLAN, size=c, offset=start, minimum=976320835584, free=680*G,
                    parts=((1048576, 100*checks.MIB, "esp"), (101*checks.MIB, 16*checks.MIB, "msr"),
                           (start, c, GUID)), capacity=1024209543168)
        self.assertEqual((p.shrink_min(), p.limit(5*G)), (24, 44))
        for n in range(24, 45):
            p.validate(n, 5*G)
            self.assertEqual(p.extent(n)[1], n*G)

    def test_adjacent_space(self):
        p = replace(PLAN, gap=10*G, capacity=PLAN.capacity+10*G)
        p.validate(14, 0)
        self.assertEqual(p.extent(14)[1], 24*G)

    def test_exact_target_and_postcondition(self):
        resized = replace(PLAN, size=168*G, gap=32*G, parts=((1048576,168*G,GUID),))
        with patch.object(space, "inspect", side_effect=[PLAN, resized]), patch.object(space, "run") as run:
            space.apply(PLAN, 32)
            run.assert_called_once()
            self.assertIn(f"$newSize={168*G}", run.call_args.args[0])
        with patch.object(space, "inspect", return_value=PLAN), patch.object(space, "run") as run:
            with self.assertRaises(ValueError):
                space.apply(PLAN, 32)
            run.assert_called_once()

    def test_encryption_and_unknown_state(self):
        with patch.object(space, "run", return_value="unknown") as read:
            self.assertFalse(space.allowed(checks.Report((checks.Check("encryption", "fail"),))))
            read.assert_not_called()
            self.assertFalse(space.allowed(checks.Report((checks.Check("encryption", "unknown"),))))
            self.assertFalse(space.allowed(checks.Report((checks.Check("esp_free", "fail"),))))
