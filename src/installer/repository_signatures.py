"""Verify signed FurrOS archives using the release key pinned in the ISO."""

import re
import subprocess


class RepositorySignatureError(ValueError):
    """The release key or a signature could not be verified."""


class RepositoryVerifier:
    def __init__(self, embedded, revoked, gpg_home):
        self.fingerprint = (embedded / "furros.fingerprint").read_text(
            encoding="ascii",
        ).strip().upper()
        self.revoked = {line.strip().upper() for line in revoked.read_text(encoding="ascii").splitlines()}
        if not re.fullmatch("[0-9A-F]{40}", self.fingerprint) or self.fingerprint in self.revoked:
            raise RepositorySignatureError("Invalid FurrOS repository signing key")
        self.command = [
            "gpg", "--no-options", "--homedir", str(gpg_home), "--batch",
            "--no-autostart", "--no-auto-key-retrieve",
        ]
        certificate = str(embedded / "furros.gpg")
        records = self._run("--with-colons", "--show-keys", "--", certificate)
        primary = []
        public = False
        for record in records.splitlines():
            fields = record.split(":")
            if fields[0] in {"pub", "sub"}:
                public = fields[0] == "pub"
            elif fields[0] == "fpr" and public:
                primary.append(fields[9])
                public = False
        if primary != [self.fingerprint]:
            raise RepositorySignatureError("The FurrOS repository certificate does not match the pinned key")
        self._run("--import", "--", certificate)

    def _run(self, *args):
        return subprocess.check_output(
            [*self.command, *args], text=True, encoding="utf-8",
            stderr=subprocess.DEVNULL, timeout=20,
        )

    def verify(self, artifact, signature):
        status = self._run("--assert-signer", self.fingerprint, "--status-fd", "1",
                           "--verify", str(signature), str(artifact))
        valid = [line.split() for line in status.splitlines() if line.startswith("[GNUPG:] VALIDSIG ")]
        if (not valid or any(len(fields) < 4 or fields[-1] != self.fingerprint or fields[2] in self.revoked
                             for fields in valid)
                or re.search(r"(?m)^\[GNUPG:\] (?:EXPSIG|EXPKEYSIG|REVKEYSIG) ", status)):
            raise RepositorySignatureError("Invalid, expired or revoked FurrOS repository signature")
