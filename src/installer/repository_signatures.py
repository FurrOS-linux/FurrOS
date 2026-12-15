"""Verify signed FurrOS archives using the release key pinned in the ISO."""

import subprocess

import planner


class RepositorySignatureError(ValueError):
    """The release key or a signature could not be verified."""


class RepositoryVerifier:
    def __init__(self, embedded, revoked, gpg_home):
        self.fingerprint = (embedded / "furros.fingerprint").read_text(
            encoding="ascii",
        ).strip().upper()
        self.revoked = {line.strip().upper() for line in revoked.read_text(encoding="ascii").splitlines()}
        self.command = [
            "gpg", "--no-options", "--homedir", str(gpg_home), "--batch",
            "--no-autostart", "--no-auto-key-retrieve",
        ]
        certificate = str(embedded / "furros.gpg")
        records = self._run("--with-colons", "--show-keys", "--", certificate)
        self._check("--repo-certificate", records=records)
        self._run("--import", "--", certificate)

    def _check(self, operation, **fields):
        try:
            planner.call(operation, dict(fingerprint=self.fingerprint, revoked=sorted(self.revoked), **fields))
        except planner.PlanningError as error:
            raise RepositorySignatureError(str(error)) from error

    def _run(self, *args):
        return subprocess.check_output(
            [*self.command, *args], text=True, encoding="utf-8",
            stderr=subprocess.DEVNULL, timeout=20,
        )

    def verify(self, artifact, signature):
        status = self._run("--assert-signer", self.fingerprint, "--status-fd", "1",
                           "--verify", str(signature), str(artifact))
        self._check("--repo-signature", status=status)
