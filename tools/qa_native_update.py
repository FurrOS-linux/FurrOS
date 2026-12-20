"""Install a released Arch ISO, run its own updater twice, then cold-boot without the test feed."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import publish_preview
import qemu_smoke as qemu
import update_feeds as feeds

# SHA-256 of the signed Offline media. R4b's installed version omits the revision suffix.
RELEASES = {
    "4.3": "d54bed13932c855e2da6aacb853b0d6732ee785845ae22619de4e343295eb1ea",
    "4.3.2": "f1b9cafae4b4c9e1853fdc898431885306925e15c68fc4f2f5e304d21dc4d930",
    "4.3.2.1": "e317c3ecc1117bbcdd4782b70897b13bded7d6b46936ce5e3659ed2c877751bc",
    "4.5": "e904bd463c8b4fc1103bddbf00d9ab0414375e4f50cc20c24344288db07cb102",
}
GUEST = Path(__file__).resolve().with_name("test-native-update.sh")
DISK = """
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(blockdev --getsize64 /dev/vda)" = 42949672960
test -z "$(ip route show default)"
test ! -e /sys/firmware/qemu_fw_cfg/by_name/opt/furros/migrate
"""
BEFORE = """
test -x /usr/local/bin/furros-update
test "$(pacman -Qoq /usr/local/bin/furros-update)" = furros-branding
test -d /home/furqa
test ! -e /home/furqa/.upgrade-test
runuser -u furqa -- sh -ec 'head -c 8192 /dev/urandom > /home/furqa/.upgrade-test'
sha256sum /home/furqa/.upgrade-test >/root/proof.sha256
stat -c '%u:%g:%a' /home/furqa/.upgrade-test >/root/proof.stat
pacman-conf --repo furros Server
echo ARCH_PRE_OK
"""
AFTER = """
test ! -e /dev/vdb
test -x /usr/local/bin/furros-control-center
test "$(pacman -Qoq /usr/local/bin/furros-control-center)" = furros-branding
test "$(stat -c '%u:%g:%a' /home/furqa/.upgrade-test)" = "$(cat /root/proof.stat)"
test "$(stat -c %U /home/furqa/.upgrade-test)" = furqa
sha256sum -c /root/proof.sha256
pacman -Dk
pacman -Qk furros-branding furros-academy
pacman-conf --repo furros Server
echo ARCH_POST_OK
"""


def require_sha(path, expected):
    if not path.is_file() or path.is_symlink():
        raise ValueError(f"Expected a regular file: {path}")
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"Unexpected SHA-256: {path.name}")


def install(version):
    if version not in RELEASES:
        raise ValueError("No matching installation profile")
    if version in ("4.3", "4.3.2"):
        # Before the native backend, these media read the same JSON plan via stdin.
        return DISK + """
test -d /run/archiso
test "$(lsblk -nr -o NAME /dev/vda)" = vda
test -z "$(wipefs -n /dev/vda)"
test -f /usr/lib/furros/installer/backend.py
python /usr/lib/furros/installer/backend.py <<'QA_PLAN'
""" + json.dumps(qemu.base_plan(True)) + "\nQA_PLAN\n"
    return qemu.install(True)


def installed(version):
    return DISK + qemu.SYSTEM_CHECK + qemu.GREETER + f"""
test "$(cat /usr/share/furros/build-version)" = "{version}"
echo "Booted {version}"
"""


INDEX42 = {
    "furros.db": "c8b357c6a9ded65388d5aa855c1087d8318f0fc4792392b7ab00215b2897cc34",
    "furros.db.sig": "3d38bf785f487c1bb81382d5fac4bf4e0dd50f4f22fb02bbcb98cc0e2f1596f7",
}


def verified_launcher(launcher):
    signature = Path(str(launcher) + ".sig")
    if any(not entry.is_file() or entry.is_symlink() for entry in (launcher, signature)):
        raise ValueError("Expected the migration script and its detached signature as regular files")
    if not 0 < launcher.stat().st_size <= 1024**2 or not 0 < signature.stat().st_size <= 8192:
        raise ValueError("Invalid launcher or signature length")
    payload = launcher.read_bytes()
    publish_preview.verify(payload, signature.read_bytes())
    return payload


def upgrade_dialog(manager):
    prompt = {"pacman": "Proceed with installation?", "apt": "Do you want to continue?"}[manager]
    return r"""# Respond only to the two expected prompts. Python can buffer piped
# replies, and package managers can discard typeahead before reading from a TTY.
timeout 600 python3 - <<'DIALOG'
import errno
import os
import pty

prompts = [(b'4.6: ', b'4.6\n'), (b'@PROMPT@', b'y\n')]
child, terminal = pty.fork()
if not child:
    os.environ["LC_ALL"] = "C.UTF-8"
    os.execlp("bash", "bash", "upgrade.sh")
buffer = b""
while True:
    try:
        chunk = os.read(terminal, 4096)
    except OSError as exc:
        if exc.errno != errno.EIO:
            raise
        break
    if not chunk:
        break
    os.write(1, chunk)
    buffer = (buffer + chunk)[-8192:]
    if prompts and prompts[0][0] in buffer:
        os.write(terminal, prompts.pop(0)[1])
        buffer = b""
os.close(terminal)
if os.waitpid(child, 0)[1] or prompts:
    raise SystemExit("Channel switch or upgrade confirmation failed")
DIALOG
""".replace("@PROMPT@", prompt)


def pinned_source(database, launcher):
    # The released 4.3 image has GitHub 4.2 at the top of the mirror list.
    # A working primary with an old signed database prevents fallback.
    folder = "web/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.2"
    source = [f"mkdir -p {folder}"]

    def inject(filename, payload):
        encoded = base64.b64encode(payload).decode("ascii")
        source.append(f"base64 -d >{filename} <<'PAYLOAD'\n{encoded}\nPAYLOAD")

    for name, digest in INDEX42.items():
        path = database / name
        require_sha(path, digest)
        inject(folder + "/" + name, path.read_bytes())
    payload = verified_launcher(launcher)
    inject("upgrade.sh", payload)
    return "\n".join(source), r"""
pacman-conf --repo furros Server | head -n1 | grep -Fx 'https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.2'
printf 'y\ny\ny\ny\n' | furros-update
test "$(cat /usr/share/furros/build-version)" = '1.0-beta.4.3'
grep -q 'GET /FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.2/furros.db HTTP/1.[01]" 200' requests.log
echo OLD_PRIMARY_STILL_PINNED
bash upgrade.sh --check
""" + upgrade_dialog("pacman") + """echo CHANNEL_SWITCH_OK
"""


def update_script(version, digest, tag, database=None, launcher=None):
    if (database is None) != (launcher is None) or (database is not None and version != "4.3"):
        raise ValueError("The GitHub-first test requires 4.3, the old index and the signed launcher")
    if database is None:
        source, update = "", r"""
printf 'y\ny\ny\ny\n' | furros-update
echo PURE_FURROS_UPDATE_OK
"""
    else:
        source, update = pinned_source(database, launcher)
    values = {"TARGET": feeds.channel.TARGET, "PREVIOUS": "1.0-beta." + version, "SHA256": digest,
              "TAG": tag, "SIGNER": feeds.channel.SIGNER, "OLD_SOURCE": source, "FIRST_UPDATE": update}
    values["LOOPBACK"] = GUEST.with_name("qa_loopback.sh").read_text(encoding="utf-8")
    script = GUEST.read_text(encoding="utf-8")
    for key, value in values.items():
        script = script.replace("@" + key + "@", value)
    return script


def check(args):
    tag = feeds.channel.preview_tag()
    archive = "arch-lite-" + tag.removeprefix("v1.0-beta.") + ".tar"
    digest = feeds.arch_archives(tag)[archive]
    require_sha(args.image, RELEASES[args.version])
    require_sha(args.repository, digest)
    old = "1.0-beta." + args.version
    target = feeds.channel.TARGET
    script = update_script(args.version, digest, tag, args.index42, args.migrator)
    shutil.copyfile(args.vars, "vars.fd")
    subprocess.run(["qemu-img", "create", "-f", "qcow2", "disk.qcow2", "40G"], check=True)
    qemu.boot(args, "install", install(args.version), args.image)
    qemu.boot(args, "before", installed(old) + BEFORE)
    qemu.boot(args, "update", DISK + qemu.SYSTEM_CHECK + script, repository=args.repository)
    qemu.boot(args, "after", installed(target) + AFTER)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", choices=RELEASES)
    parser.add_argument("image", type=Path, help="Signed original Arch Offline ISO")
    parser.add_argument("repository", type=Path, help="Pinned arch-lite input tar with signed 4.6 packages")
    parser.add_argument("--code", required=True, type=Path, help="OVMF code")
    parser.add_argument("--vars", required=True, type=Path, help="Matching blank OVMF variables")
    parser.add_argument("--index42", type=Path, help="4.3 only, directory with the original 4.2 furros.db and signature")
    parser.add_argument("--migrator", type=Path, help="Signed standalone 4.6 launcher for --index42")
    parser.add_argument("--accel", choices=("kvm", "tcg"), default="kvm")
    parser.add_argument("--timeout", type=int, default=5400, help="Seconds per boot")
    parser.set_defaults(mode="offline", test_aur=False)
    args = parser.parse_args()
    if args.index42 is not None:
        args.index42 = args.index42.absolute()
    if args.migrator is not None:
        args.migrator = args.migrator.absolute()
    output = Path.cwd()
    if os.geteuid() == 0 or any(output.iterdir()) or any((p / ".git").exists() for p in (output, *output.parents)):
        parser.error("Use an unprivileged user in an empty directory outside Git")
    for option in ("image", "repository", "code", "vars"):
        path = getattr(args, option)
        if not path.is_file() or path.is_symlink() or "," in str(path.absolute()):
            parser.error(f"Invalid {option} path")
        setattr(args, option, path.absolute())
    # Logs survive failures. The VM disk lives only for the duration of this run.
    with tempfile.TemporaryDirectory(dir=output) as scratch:
        os.chdir(scratch)
        try:
            check(args)
        finally:
            os.chdir(output)
            for log in Path(scratch).glob("*.log"):
                if not log.is_symlink() and log.is_file():
                    log.rename(output / log.name)
    route = "channel switch + furros-update" if args.index42 else "furros-update"
    print(f"{args.version} to {feeds.channel.TARGET} via {route}: PASS")


if __name__ == "__main__":
    main()
