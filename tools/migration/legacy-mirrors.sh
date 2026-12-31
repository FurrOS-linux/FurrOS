# shellcheck shell=bash
# Used only when rebuilding the portable 4.7 migration launcher.
    /usr/bin/python3 -I - "${arch_config:?}" "$1" <<'PY'
import os, re, sys, tempfile
from pathlib import Path
path = Path(sys.argv[1])
raw = path.read_bytes()
sections = re.split(rb"(?m)(^[ \t]*\[[^\]\r\n]+\][ \t]*(?:#[^\r\n]*)?\r?\n)", raw)
names = [s.partition(b"#")[0].strip() for s in sections[1::2]]
for i, name in enumerate(names):
    if name not in (b"[core]", b"[extra]", b"[multilib]") or names.count(name) != 1:
        continue
    lines = sections[2*i+2].splitlines(keepends=True)
    sources = [(j, line.partition(b"#")[0].strip()) for j, line in enumerate(lines)
               if re.match(rb"\s*(?:Include|Server|CacheServer)\s*=", line)]
    if len(sources) != 1 or not re.fullmatch(rb"Server\s*=\s*https://geo\.mirror\.pkgbuild\.com/\$repo/os/\$arch", sources[0][1]):
        continue
    j = sources[0][0]
    lines[j] = (b"Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n"
                + lines[j].rstrip(b"\r\n") + b"\nServer = https://mirrors.edge.kernel.org/archlinux/$repo/os/$arch\n")
    sections[2*i+2] = b"".join(lines)
new = b"".join(sections)
if sys.argv[2] == "print":
    sys.stdout.buffer.write(new)
elif new != raw:
    if os.getuid() != 0 or path.is_symlink() or not path.is_file():
        sys.exit(1)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        staged = Path(tmp)/"pacman.conf"
        staged.write_bytes(new)
        staged.chmod(path.stat().st_mode & 0o777)
        if path.is_symlink() or path.read_bytes() != raw:
            sys.exit("pacman.conf changed during mirror repair")
        os.replace(staged, path)
PY
