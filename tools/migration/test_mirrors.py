import io
import logging
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/furros_data"))

import migrate
import mirrors


CORE = "[core]\nInclude = /etc/pacman.d/mirrorlist\n"
EXTRA = "[extra]\nSigLevel = PackageRequired\n"
STOCK_CONFIG = "[options]\nArchitecture = auto\n" + CORE + EXTRA


class ArchMirrorTests(unittest.TestCase):
    def test_only_complete_https_range_responses_count(self):
        server = "https://mirror.example/$repo/os/$arch"
        size = mirrors.SAMPLE_BYTES
        with patch.object(mirrors.platform, "machine", return_value="AMD64"), \
                patch.object(mirrors.subprocess, "run") as run:
            for response in ("200 65536 0.1", "206 12 0.1", "206 65536 0", "bad response"):
                run.return_value = subprocess.CompletedProcess([], 0, stdout=response)
                self.assertIsNone(mirrors.probe(server))
            run.return_value = subprocess.CompletedProcess([], 0, stdout=f"206 {size} 0.25")
            self.assertEqual(mirrors.probe(server), (0, 0.25))
            args = run.call_args.args[0]
            self.assertEqual(args[-1], "https://mirror.example/extra/os/x86_64/extra.db")
            self.assertEqual(args[args.index("--range") + 1], f"0-{size - 1}")
            self.assertEqual(args[args.index("--proto-redir") + 1], "=https")

    def test_fresh_mirror_precedes_fast_stale_copy_and_undated_fallback(self):
        copies = {
            "stale": "0.15 Sat, 19 Dec 2026 10:00:00 GMT",
            "undated": "0.08",
            "bad-date": "0.20 invalid",
            "fresh": "0.45 Sun, 20 Dec 2026 10:00:00 GMT",
            "fast-fresh": "0.33 Sun, 20 Dec 2026 10:00:00 GMT",
        }

        def response(args, **kwargs):
            key = args[-1].split("/")[2]
            return subprocess.CompletedProcess(args, 0, stdout=f"206 {mirrors.SAMPLE_BYTES} {copies[key]}")

        candidates = [f"https://{name}/$repo/os/$arch" for name in copies]
        with patch.object(mirrors.subprocess, "run", side_effect=response):
            order = mirrors.rank_mirrors(candidates)
        self.assertEqual([url.split("/")[2] for url in order],
                         ["fast-fresh", "fresh", "stale", "undated", "bad-date"])

    def test_rank_keeps_input_and_order_when_probes_tie(self):
        candidates = ["slow", "b", "off", "a", "b"]
        report = []
        with patch.object(mirrors, "probe", side_effect={"slow": 3, "a": 1, "b": 1}.get) as check:
            ranked = mirrors.rank_mirrors(candidates, lambda *args: report.append(args))
        self.assertEqual(candidates, ["slow", "b", "off", "a", "b"])
        self.assertEqual(ranked, ["b", "a", "slow"])
        self.assertEqual(check.call_count, 4)
        self.assertEqual(report, [(0, 4), (4, 4)])

    def test_stalled_repository_falls_back_and_verifies_next_mirror(self):
        calls = []

        def run(*cmd):
            if cmd[0] == "bsdtar":
                return migrate.TARGET_VERSION
            self.assertEqual(cmd[0], "curl")
            self.assertIn("--speed-time", cmd)
            self.assertIn("--speed-limit", cmd)
            self.assertIn("--max-time", cmd)
            calls.append(cmd[-1])
            if cmd[-1].startswith("https://slow/"):
                raise migrate.MigrationError("transfer stalled")

        targets = {"furros-branding": ("1", "branding.pkg.tar.zst")}
        with (tempfile.TemporaryDirectory() as directory,
              patch.object(migrate, "run", side_effect=run),
              patch.object(migrate, "read_database", return_value=targets),
              patch.object(migrate, "verify") as verify):
            url, repo, _ = migrate.download_repository(
                ["https://slow", "https://fast"], Path(directory), "keys", "fingerprint")
            self.assertEqual(url, "https://fast")
            self.assertEqual(calls[0], "https://slow/furros.db")
            self.assertEqual([call.args[-1] for call in verify.call_args_list],
                             [repo / "furros.db", repo / "branding.pkg.tar.zst"])

    def test_migrator_ranks_reachable_mirrors(self):
        fastly, yandex, berlin, warsaw, geo = migrate.ARCH_MIRRORS
        times = {fastly: 0.30, yandex: 0.16, berlin: None, warsaw: 0.42, geo: None}
        with patch.object(mirrors, "probe", side_effect=times.get):
            ranked = mirrors.rank_mirrors(migrate.ARCH_MIRRORS)
            self.assertEqual(ranked, [yandex, fastly, warsaw])

    def test_stock_config_retains_its_sources_and_signature_policy(self):
        fastly, yandex, _, _, geo = migrate.ARCH_MIRRORS
        config = migrate.arch_mirror_config(STOCK_CONFIG, [yandex, fastly], [geo])
        self.assertIn(f"[core]\nServer = {yandex}\nServer = {fastly}\n"
                      f"Include = /etc/pacman.d/mirrorlist\nServer = {geo}\n", config)
        self.assertIn(f"[extra]\nServer = {yandex}\nServer = {fastly}\n"
                      f"SigLevel = PackageRequired\nServer = {geo}\n", config)

    def test_saved_config_keeps_fallbacks_after_migration(self):
        server = "Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n"
        custom = "[custom]\n" + server
        result = migrate.persist_arch_fallbacks("[core]\n" + server + custom)
        self.assertTrue(result.endswith(custom))
        self.assertEqual(result.count("Server = "), len(migrate.ARCH_MIRRORS) + 1)
        self.assertEqual(migrate.persist_arch_fallbacks(result), result)

    def test_legacy_config_keeps_all_candidates_when_probes_fail(self):
        with patch.object(mirrors, "probe", return_value=None):
            self.assertEqual(mirrors.rank_mirrors(migrate.ARCH_MIRRORS), [])
        config = migrate.legacy_arch_config(STOCK_CONFIG + "[multilib]\n")
        servers = "".join(f"Server = {server}\n" for server in migrate.ARCH_MIRRORS)
        for repo in ("core", "extra", "multilib"):
            self.assertIn(f"[{repo}]\n{servers}", config)
        self.assertNotIn("[multilib]", migrate.legacy_arch_config(STOCK_CONFIG))


class ArchPackageTransferTests(unittest.TestCase):
    signature = "mesa-1:26.3.2-1-x86_64.pkg.tar.zst.sig"
    failure = (f"error: failed retrieving file '{signature}' from mirror.yandex.ru : "
               "The requested URL returned error: 404")
    summary = "error: failed to commit transaction (failed to retrieve some files)"

    def test_only_download_stage_converts_split_pacman_diagnostics_to_a_retry(self):
        stream = io.StringIO()
        logger = logging.Logger("test")
        logger.addHandler(logging.StreamHandler(stream))
        chunks = [self.failure[:40].encode(), self.failure[40:].encode(), b"\r\n", self.summary.encode()]
        with (patch.object(migrate, "LOG", logger), patch.object(migrate, "GUIDED", True),
              patch.object(migrate, "output_chunks", return_value=chunks),
              patch.object(migrate.subprocess, "Popen") as popen):
            popen.return_value.__enter__.return_value.wait.return_value = 1
            with self.assertRaises(migrate.PackageDownloadError) as raised:
                migrate.run("env", "LC_ALL=C", "pacman", "-Suu", "--downloadonly", capture=False)
            self.assertEqual(raised.exception.filename, self.signature)
            self.assertEqual(raised.exception.hosts, {"mirror.yandex.ru"})
            self.assertIn(self.failure, stream.getvalue())
            with self.assertRaises(migrate.MigrationError) as apply_error:
                migrate.run("env", "LC_ALL=C", "pacman", "-Syyuu", capture=False)
            self.assertNotIsInstance(apply_error.exception, migrate.PackageDownloadError)

    def test_missing_signature_retries_the_approved_versions_with_another_mirror(self):
        fastly, yandex, berlin = migrate.ARCH_MIRRORS[:3]
        servers = [yandex, fastly, berlin]
        approved = migrate.arch_mirror_config(STOCK_CONFIG, servers, []) + migrate.repo_block("file:///checked")
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "plan.conf"
            config.write_text(approved, encoding="utf-8")
            commands = []

            def download(*args, capture):
                self.assertFalse(capture)
                self.assertEqual(args[:4], ("env", "LC_ALL=C", "pacman", "--config"))
                self.assertIn("--downloadonly", args)
                self.assertIn("-Su", args)
                self.assertNotIn("-Sy", args)
                text = Path(args[4]).read_text(encoding="utf-8")
                commands.append(args[5:])
                if len(commands) == 1:
                    self.assertEqual(text, approved)
                    migrate.check_download_errors([self.failure, self.summary])
                self.assertNotIn(yandex, text)
                self.assertEqual(text.count(f"Server = {fastly}"), 2)
                self.assertLess(text.index(fastly), text.index(berlin))
                self.assertIn("SigLevel = PackageRequired", text)
                self.assertIn("Include = /etc/pacman.d/mirrorlist", text)
                self.assertTrue(text.endswith(migrate.repo_block("file:///checked")))

            with patch.object(migrate, "run", side_effect=download):
                migrate.cache_transaction(config, Path("db"), Path("keys"), "-Su", ["mesa"], servers)
            self.assertEqual(len(commands), 2)
            self.assertEqual(commands[0], commands[1])
            self.assertEqual(config.read_text(encoding="utf-8"), approved)

    def test_signature_or_database_error_is_not_a_transport_retry(self):
        for error in ("error: invalid or corrupted package (PGP signature)",
                      "error: failed to commit transaction (invalid or corrupted package)",
                      "error: failed to init transaction (unable to lock database)",
                      "error: failed retrieving file 'extra.db' from mirror.yandex.ru : 404"):
            migrate.check_download_errors([self.failure, error])
        with patch.object(migrate, "run", side_effect=migrate.MigrationError("bad signature")) as run:
            with self.assertRaisesRegex(migrate.MigrationError, "bad signature"):
                migrate.cache_transaction(Path("plan"), Path("db"), Path("keys"), "-Suu", ["mesa"])
            run.assert_called_once()

    def test_bounded_retries_preserve_explanation_when_all_copies_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory) / "plan.conf"
            config.write_text(STOCK_CONFIG, encoding="utf-8")
            with (patch.object(migrate, "run", side_effect=migrate.PackageDownloadError(
                    self.signature, {"redirect.example"})) as run,
                  self.assertRaisesRegex(migrate.MigrationError, "mesa-1:26.3.2-1")):
                migrate.cache_transaction(config, Path("db"), Path("keys"), "-Suu", ["mesa"],
                                          migrate.ARCH_MIRRORS[:2])
            self.assertEqual(run.call_count, 3)

    def test_pacman_prompt_on_same_line_as_integrity_error_prevents_retry(self):
        logger = logging.Logger("test")
        logger.addHandler(logging.StreamHandler(io.StringIO()))
        for kind, reason in (("PGP signature", "подпись"), ("checksum", "контрольную сумму")):
            chunks = [(self.failure + "\n").encode(), b"Do you want to delete it? [Y/n] er",
                      f"ror: failed to commit transaction (invalid or corrupted package ({kind}))\n".encode()]
            with (self.subTest(kind=kind), patch.object(migrate, "LOG", logger),
                  patch.object(migrate, "GUIDED", True), patch.object(migrate, "output_chunks", return_value=chunks),
                  patch.object(migrate.subprocess, "Popen") as popen):
                popen.return_value.__enter__.return_value.wait.return_value = 1
                with self.assertRaisesRegex(migrate.MigrationError, reason) as raised:
                    migrate.run("env", "LC_ALL=C", "pacman", "-Suu", "--downloadonly", capture=False)
                self.assertNotIsInstance(raised.exception, migrate.PackageDownloadError)
                popen.assert_called_once()

    def test_parallel_package_failures_exclude_all_reporting_hosts(self):
        with self.assertRaises(migrate.PackageDownloadError) as raised:
            migrate.check_download_errors([
                self.failure,
                "error: failed retrieving file 'linux-7.3.9.arch1-1-x86_64.pkg.tar.zst' "
                "from geo.mirror.pkgbuild.com : Operation too slow",
                self.summary,
            ])
        self.assertEqual(raised.exception.hosts, {"mirror.yandex.ru", "geo.mirror.pkgbuild.com"})


class MigrationOutputTests(unittest.TestCase):
    def test_hooks_and_dkms_have_visible_status_after_the_last_package(self):
        log = io.StringIO()
        logger = logging.Logger("test")
        logger.addHandler(logging.StreamHandler(log))
        chunks = [b"installing linux...\n:: Running post-", b"transaction hooks...\n( 3/12) Install DK",
                  b"MS modules\n"]
        with (patch.object(migrate, "LOG", logger), patch.object(migrate, "GUIDED", True),
              patch.object(migrate, "output_chunks", return_value=chunks) as reader,
              patch.object(migrate.subprocess, "Popen") as popen, patch("sys.stdout", new_callable=io.StringIO) as out):
            child = popen.return_value.__enter__.return_value
            child.wait.return_value = 0
            migrate.apply_packages("plan.conf", "-Su", "linux", total=1)
            reader.assert_called_once_with(child.stdout, True, action="Установка и настройка пакетов")
        self.assertEqual(out.getvalue().count("Завершаю настройку"), 1)
        self.assertEqual(out.getvalue().count("Сборка модулей DKMS"), 1)
        self.assertNotIn("100%", out.getvalue())
        self.assertIn(b"".join(chunks).decode(), log.getvalue())

    def test_command_output_can_contain_an_old_locale(self):
        output = migrate.run(sys.executable, "-c", "import sys; sys.stdout.buffer.write(b'uid: \\xdf')")
        self.assertEqual(output, "uid: �")

    def test_revoked_key_search_reads_fingerprint_records(self):
        with patch.object(migrate, "run", return_value=f"uid:::::::::{migrate.REVOKED}:\n"):
            self.assertFalse(migrate.has_system_key(migrate.REVOKED))
        with patch.object(migrate, "run", return_value=f"fpr:::::::::{migrate.REVOKED}:\n"):
            self.assertTrue(migrate.has_system_key(migrate.REVOKED))


if __name__ == "__main__":
    unittest.main()
