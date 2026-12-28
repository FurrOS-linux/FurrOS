#!/usr/bin/env python3
"""Describe, validate and version the FurrOS packages staged in an airootfs."""

import argparse
from dataclasses import dataclass
import fnmatch
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

MANIFEST_DIR = Path(__file__).resolve().parents[1] / "packages/staged"
FILE_LIST = "usr/share/furros/files.list"
GENERATED = {"furros-keyring", "furros-mirrorlist"}
METAPACKAGES = {"furros-desktop"}
BRANDING = "furros-branding"
REQUIRED = GENERATED | METAPACKAGES | {
    "furros-core", "furros-update", "furros-control-center", "furros-report",
    BRANDING, "furros-academy", "furros-drivers", "furros-staya", "furros-wallpapers",
}
REPO_INPUTS = ("usr/share/furros/pkgs", "usr/share/furros/repo", FILE_LIST)


@dataclass(frozen=True)
class Package:
    name: str
    pkgver: str
    pkgrel: int
    description: str
    dependencies: tuple[str, ...]
    paths: tuple[str, ...]

    @property
    def version(self):
        return f"{self.pkgver}-{self.pkgrel}"


def relative_path(value):
    if (not isinstance(value, str) or not value or value.startswith("/")
            or any(part in {"", ".", ".."} for part in value.split("/"))
            or any(ord(char) < 32 for char in value) or "\\" in value):
        raise ValueError(f"Invalid staged package path {value!r}")
    return PurePosixPath(value)


def manifests(folder=MANIFEST_DIR):
    result = {}
    for path in sorted(folder.glob("*.json")):
        name = path.stem
        metadata = json.loads(path.read_text(encoding="utf-8"))
        keys = {"pkgver", "pkgrel", "description", "dependencies", "paths"}
        if not re.fullmatch(r"furros-[a-z0-9][a-z0-9-]*", name) or not isinstance(metadata, dict) or set(metadata) != keys:
            raise ValueError(f"Invalid staged package manifest {path.name}")
        version, release = metadata["pkgver"], metadata["pkgrel"]
        if (not isinstance(version, str) or not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._+]*", version)
                or type(release) is not int or release < 1):
            raise ValueError(f"Invalid pkgver or pkgrel in {path.name}")
        description = metadata["description"]
        if not isinstance(description, str) or not description or any(ord(char) < 32 for char in description):
            raise ValueError(f"Invalid description in {path.name}")
        depends, selectors = metadata["dependencies"], metadata["paths"]
        if not isinstance(depends, list) or not all(
                isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._+:-]*(?:[<>=]+[a-zA-Z0-9._+:-]+)?", value)
                for value in depends):
            raise ValueError(f"Invalid dependencies in {path.name}")
        if not isinstance(selectors, list) or any(not isinstance(value, str) for value in selectors):
            raise ValueError(f"Invalid paths in {path.name}")
        for value in selectors:
            relative_path(value)
            if any(char in value for char in "?[]") or ("*" in value and (value.count("*") != 1 or not value.endswith("*"))):
                raise ValueError(f"Unsupported staged path pattern {value!r}")
        if len(set(selectors)) != len(selectors) or (bool(selectors) == (name in GENERATED | METAPACKAGES)):
            raise ValueError(f"Unexpected staged paths in {path.name}")
        result[name] = Package(name, version, release, description, tuple(depends), tuple(selectors))
    if missing := REQUIRED - result.keys():
        raise ValueError("Missing staged package manifests: " + ", ".join(sorted(missing)))
    check_dependencies(result)
    return result


def check_dependencies(definitions):
    """Ensure both the desktop set and a minimal terminal update have a closed graph."""
    checked = set()
    visiting = set()

    def visit(name):
        if name in visiting:
            raise ValueError(f"Circular staged dependency through {name}")
        if name in checked:
            return
        visiting.add(name)
        for spec in definitions[name].dependencies:
            dep = re.split("[<>=]", spec)[0]
            if dep.startswith("furros-"):
                if dep not in definitions or dep in METAPACKAGES:
                    raise ValueError(f"Invalid staged dependency {name} -> {dep}")
                visit(dep)
        checked.add(name)
        visiting.remove(name)

    visit("furros-update")
    if checked != {"furros-core", "furros-update", *GENERATED}:
        raise ValueError("The terminal updater must depend only on the FurrOS base packages")
    for name in definitions:
        visit(name)


def owners_for(path, definitions):
    return [(pkg.name, selector) for pkg in definitions.values() for selector in pkg.paths
            if fnmatch.fnmatchcase(path, selector)]


def split_files(root, definitions):
    root = root.resolve(strict=True)
    file_list = root / FILE_LIST
    if not file_list.resolve(strict=True).is_relative_to(root):
        raise ValueError("The package file list is outside the staged root")
    allocated = {name: [] for name in definitions}
    matches = set()
    seen = {}
    for row in file_list.read_text(encoding="utf-8").splitlines():
        if not row.startswith("/"):
            raise ValueError(f"Expected an absolute path in files.list, got {row!r}")
        path = relative_path(row[1:])
        if path in seen:
            raise ValueError(f"Duplicate staged package path {path}")
        if any(path == PurePosixPath(name) or PurePosixPath(name) in path.parents for name in REPO_INPUTS):
            raise ValueError(f"Repository inputs cannot be packaged from files.list: {path}")
        source = root.joinpath(*path.parts)
        if not source.parent.resolve().is_relative_to(root):
            raise ValueError(f"Staged package path is outside airootfs: {path}")
        if not (source.exists() or source.is_symlink()):
            raise ValueError(f"Missing staged package path {path}")
        owners = owners_for(path.as_posix(), definitions)
        if len(owners) > 1:
            raise ValueError(f"Multiple staged package rules claim {path}: {owners!r}")
        owner = owners[0][0] if owners else None
        matches.update(owners)
        seen[path] = owner
        if owner is not None:
            allocated[owner].append(path.as_posix())
    for path, owner in seen.items():
        for parent in path.parents:
            if parent in seen:
                raise ValueError(f"Overlapping staged paths {parent} ({seen[parent]}) and {path} ({owner})")
    if missing := [str(path) for path, owner in seen.items() if not owner]:
        raise ValueError("Unowned staged paths: " + ", ".join(sorted(missing)))
    for pkg in definitions.values():
        for selector in pkg.paths:
            if (pkg.name, selector) not in matches and not selector.endswith("*"):
                raise ValueError(f"{pkg.name} requires {selector}: files.list must include it")
    if not allocated[BRANDING]:
        raise ValueError("The staged input has no furros-branding payload")
    for component in ("furros-control-center", "furros-update"):
        name = f"usr/local/bin/{component}"
        if name not in allocated[component]:
            raise ValueError(f"{component} must include {name}")
        source = root / name
        marker = b"--center-system)" if component == "furros-update" else b"--center-system"
        if source.is_symlink() or not source.is_file() or marker not in source.read_bytes():
            raise ValueError(f"Incompatible {component}: expected --center-system support")
    return allocated


def prepare(root, output, definitions):
    allocated = split_files(root, definitions)
    output.mkdir()
    (output / "packages").write_text("".join(name + "\n" for name in definitions), encoding="utf-8", newline="\n")
    for name, pkg in definitions.items():
        target = output / name
        target.mkdir()
        (target / "metadata").write_text(f"{pkg.pkgver}\n{pkg.pkgrel}\n{pkg.description}\n"
                                         + "".join(dep + "\n" for dep in pkg.dependencies),
                                         encoding="utf-8", newline="\n")
        (target / "paths").write_text("".join(path + "\n" for path in allocated[name]),
                                       encoding="utf-8", newline="\n")


def archives(folder):
    folder = folder.resolve(strict=True)
    result = {}
    for path in sorted(folder.glob("*.pkg.tar.zst")):
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"Invalid package archive {path.name}")
        metadata = subprocess.check_output(["pacman", "-Qp", "--", str(path)], encoding="utf-8").split()
        if len(metadata) != 2 or not all(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.+:-]*", value) for value in metadata):
            raise ValueError(f"Cannot identify package archive {path.name}")
        name, version = metadata
        if name in result:
            raise ValueError(f"Multiple archives for package {name} in {folder}")
        result[name] = (version, path)
    if not result:
        raise ValueError(f"No package archives in {folder}")
    return result


def same_archive(a, b):
    with a.open("rb") as left, b.open("rb") as right:
        return hashlib.file_digest(left, "sha256").digest() == hashlib.file_digest(right, "sha256").digest()


def verify_revisions(previous, candidate):
    old = archives(previous)
    for name, (version, path) in archives(candidate).items():
        if name not in old:
            continue
        old_version, old_path = old[name]
        result = int(subprocess.check_output(["vercmp", version, old_version], encoding="utf-8").strip())
        if result < 0:
            raise ValueError(f"{name} would downgrade from {old_version} to {version}")
        if result == 0 and not same_archive(path, old_path):
            raise ValueError(f"{name} reuses {old_version} for different archive bytes. Bump pkgver or pkgrel.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--list", action="store_true", help="print package name and version as TSV")
    mode.add_argument("--validate", type=Path, metavar="AIROOTFS")
    mode.add_argument("--prepare", type=Path, nargs=2, metavar=("AIROOTFS", "PLAN_DIR"))
    mode.add_argument("--verify-revisions", type=Path, nargs=2, metavar=("PREVIOUS_REPO", "NEW_REPO"))
    args = parser.parse_args()
    try:
        if args.verify_revisions:
            verify_revisions(*args.verify_revisions)
            return
        definitions = manifests()
        if args.list:
            for package in definitions.values():
                print(f"{package.name}\t{package.version}")
        elif args.validate:
            allocated = split_files(args.validate, definitions)
            for name, paths in allocated.items():
                print(f"{name}\t{len(paths)}")
        else:
            prepare(*args.prepare, definitions)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"Invalid staged packages: {error}")


if __name__ == "__main__":
    main()
