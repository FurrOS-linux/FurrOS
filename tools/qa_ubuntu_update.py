"""Install the public Ubuntu 4.5 image and test the signed 4.6 channel switch in KVM."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

import qa_native_update as native
import qemu_smoke as qemu
import update_feeds as feeds

HERE = Path(__file__).resolve().parent
IMAGE = "9ca5ddeb2900c64fd2bc1d7827f460f45d53985c4b64b74451c709f76ae002fe"
QML = "python3-pyside6.qtqml_6.10.2-6ubuntu1_amd64.deb"
# The Ubuntu base suite is immutable. No network resolver or unverified
# fallback packages are available to the guest.
UNIVERSE = {
    "dists/resolute/InRelease": "45f95ce276cdba3e41870516a130e03c58b8b7a79e9546b0efe9e526d255740c",
    "dists/resolute/universe/binary-amd64/Packages":
        "9c009342905706a05822f6e751f5b1ac34b687f054bfca9a0a652178445fc44c",
    "pool/universe/p/pyside6/" + QML: "5a6e3f66fc882344d91489d2cd8d5162a37c4c04344cd1913b3dd5a8cadcab98",
}
# The install step already checked the target serial, Windows fixture and
# original ESP/MSR. Attach a boot observer without editing NVRAM or GRUB.
OBSERVER = r"""
udevadm settle
root=$(lsblk -blnpo NAME,FSTYPE,SIZE /dev/vda | awk '$2=="ext4" && $3>4294967296{print $1}')
case "$root" in /dev/vda4|/dev/vda5) ;; *) exit 2 ;; esac
mkdir -p /run/qa-data
mount "$root" /run/qa-data
test -x /run/qa-data/usr/local/bin/furros-update
test -d /run/qa-data/home/furqa
units=/run/qa-data/etc/systemd/system
test ! -e "$units/furqa.service"
cat > "$units/furqa.service" <<'UNIT'
[Unit]
After=local-fs.target
[Service]
Type=oneshot
TimeoutStartSec=1100
ExecStart=/bin/bash -ec 'modprobe qemu_fw_cfg; cat /sys/firmware/qemu_fw_cfg/by_name/opt/furros/stage/raw > /run/qa-stage; exec /bin/bash /run/qa-stage'
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyS0
UNIT
mkdir -p "$units/multi-user.target.wants"
ln -s ../furqa.service "$units/multi-user.target.wants/furqa.service"
sync
unmount_fixture
"""


def prepare(apt, universe, launcher, target):
    tag = feeds.channel.preview_tag()
    manifest = json.loads(feeds.MANIFEST.read_bytes())
    feeds.pins(manifest, tag)
    expected = manifest["ubuntu"]
    for name, digest in expected.items():
        native.require_sha(apt / name, digest)
    feeds.verify_ubuntu(apt)
    for path, digest in UNIVERSE.items():
        native.require_sha(universe / Path(path).name, digest)
    script = native.verified_launcher(launcher)
    with tarfile.open(target, "x") as tar:
        for name in sorted(expected):
            tar.add(apt / name, "web/repo/" + feeds.channel.TARGET + "/apt/amd64/" + name, recursive=False)
        for path in UNIVERSE:
            tar.add(universe / Path(path).name, "web/ubuntu/" + path, recursive=False)
        info = tarfile.TarInfo("upgrade.sh")
        info.size = len(script)
        tar.addfile(info, io.BytesIO(script))
    deb = next(name for name in expected if name.startswith("furros-academy_"))
    return {"FEED_SHA": feeds.digest(target), "LAUNCHER_SHA": hashlib.sha256(script).hexdigest(),
            "VERSION": feeds.channel.TARGET, "DEB_VERSION": deb.split("_")[1], "TAG": tag}


def guest(phase, values):
    if phase not in ("before", "migrate", "verify"):
        raise ValueError("Invalid migration step")
    body = (HERE / "test-ubuntu-upgrade.sh").read_text(encoding="utf-8")
    params = dict(values, PHASE=phase, GREETER=qemu.GREETER, DIALOG=native.upgrade_dialog("apt"),
                  LOOPBACK=(HERE / "qa_loopback.sh").read_text(encoding="utf-8"))
    for name, text in params.items():
        body = body.replace("@" + name + "@", text)
    if re.search(r"@[A-Z_]+@", body):
        raise ValueError("Incomplete migration test")
    return body


def check(args, work, output):
    import pexpect
    sys.path.insert(0, str(HERE.parent / "ubuntu"))
    import qa_guest

    native.require_sha(args.image, IMAGE)
    data = work / "packages.tar"
    values = prepare(args.apt, args.universe, args.migrator, data)
    subprocess.run(["xorriso", "-osirrox", "on", "-indev", args.image,
                    "-extract", "/casper/vmlinuz", work / "vmlinuz",
                    "-extract", "/casper/initrd", work / "initrd"], check=True, stdout=output, stderr=output)
    boot = qa_guest.machine(work, output)
    install = work / "install.sh"
    install.write_text("set -eu\ntest -d /sys/firmware/efi\nudevadm settle\n" +
                       qemu.install(True, alongside="free", ubuntu=True, casper45=True) + OBSERVER)
    qa_guest.install(boot, args.image, work, install)
    for phase in ("before", "migrate", "verify"):
        stage = work / "stage"
        stage.write_text(guest(phase, values), encoding="utf-8")
        extra = ["-fw_cfg", f"name=opt/furros/stage,file={stage}"]
        if phase == "migrate":
            extra.extend(["-drive", f"if=none,id=feed,file={data},format=raw,readonly=on",
                          "-device", "virtio-blk-pci,drive=feed,serial=FURROSFEED"])
        with boot(extra) as vm:
            if vm.expect(["QA_UBUNTU_TEST_OK", r"QA_FAILED[^\r\n]*[\r\n]"]):
                raise RuntimeError(f"Ubuntu migration check failed at {phase}: {vm.after.strip()}")
            vm.expect(pexpect.EOF, timeout=180)
        print(f"Ubuntu {phase}: PASS", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path, help="Original Ubuntu 4.5 ISO")
    parser.add_argument("apt", type=Path, help="Directory with the signed Ubuntu 4.6 repository")
    parser.add_argument("universe", type=Path, help="InRelease, Packages and PySide6 QML from Resolute")
    parser.add_argument("migrator", type=Path, help="Signed launcher and adjacent .sig")
    args = parser.parse_args()
    output = Path.cwd()
    if os.geteuid() == 0 or any(output.iterdir()) or any((p / ".git").exists() for p in (output, *output.parents)):
        parser.error("Use an unprivileged user in an empty directory outside Git")
    if "," in str(output) or "," in str(args.image):
        parser.error("Unexpected comma in QEMU file argument")
    with tempfile.TemporaryDirectory(dir=output) as temp, (output / "upgrade.log").open("x", encoding="utf-8") as log:
        check(args, Path(temp), log)


if __name__ == "__main__":
    main()
