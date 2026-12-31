"""Small offline draft for the paired-repository tests. No network or user keyring."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
import stage_arch_47 as stage
import verify_arch_draft as draft


def make(root, signer):
    assert os.environ["GNUPGHOME"] == str(root / "signing")
    assert signer != draft.preview.SIGNER and draft.candidate.PRERELEASE
    src = root / "isos"
    src.mkdir()

    def signed_file(path, data):
        path.write_bytes(data)
        value = hashlib.sha256(data).hexdigest()
        path.with_name(path.name + ".sha256").write_text(f"{value}  {path.name}\n")
        subprocess.run(["gpg", "--batch", "--local-user", signer, "--detach-sign", path], check=True)

    for i, name in enumerate(draft.candidate.IMAGES):
        signed_file(src / name, bytes(range(256)) * (512 + 8 * i))

    stage.bundle.PART = 65536
    stage.bundle.MIN_LENGTH = 131072
    draft.preview.SIGNER = signer
    draft.preview.PUBLIC_KEY = (root / "qa.gpg").read_bytes()
    stage.candidate.check_keys = lambda: {"iso": draft.preview.PUBLIC_KEY}
    original = root / "original"
    stage.prepare(src, original)
    assets = root / "assets"
    shutil.copytree(original / "assets", assets)
    signed_file(assets / draft.candidate.plan()["downloader_name"], b"MZ offline test fixture")
    for edition in draft.arch.EDITIONS:
        archive = root / "native" / draft.arch.archive_name(edition)
        shutil.copyfile(archive, assets / archive.name)
    files = {f.name: "sha256:" + hashlib.sha256(f.read_bytes()).hexdigest() for f in assets.iterdir()}
    api = dict(id=765, url="https://api.github.com/repos/FurrOS-linux/FurrOS/releases/765",
               target_commitish="a"*40, name=draft.candidate.plan()["title"], body="Проверка двух образов\nСборка для испытаний",
               draft=True, prerelease=True, tag_name=draft.arch.TAG,
               assets=[dict(name=f.name, state="uploaded", size=f.stat().st_size, digest=files[f.name])
                       for f in sorted(assets.iterdir())])
    (root / "draft.json").write_text(json.dumps(api))
    data = draft.seal(assets, api, api["target_commitish"], files, draft.inventory(assets))
    (root / "reference.json").write_bytes(data)


if __name__ == "__main__":
    make(Path(sys.argv[1]), sys.argv[2])
