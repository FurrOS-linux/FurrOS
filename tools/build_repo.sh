#!/usr/bin/env bash
# Build FurrOS packages from a staged image.
# Usage: build_repo.sh [--package NAME] <airootfs> <new-output-dir> [public-certificate]
set -euo pipefail
only=
if [[ ${1:-} == --package ]]; then
    only=${2:?Set a package name}
    [[ $only == furrboot || $only =~ ^furros-[a-z0-9][a-z0-9-]*$ ]] || {
        echo "Invalid staged package name: $only" >&2
        exit 1
    }
    shift 2
fi
[[ $# -ge 2 && $# -le 3 ]] || { sed -n '3p' "$0" >&2; exit 2; }
tool_dir=$(dirname "$(realpath "$0")")
AIR=$(realpath "$1")
OUT=$(realpath -m "$2")
public_certificate=${3:-}
wallpaper_players=()
if [[ -z $only ]]; then
    : "${FURROS_WALLPAPER_PLAYERS_DIR:?Set the directory with the three rebuilt wallpaper player packages}"
    for player in plasma6-wallpapers-smart-video-wallpaper-reborn mpvpaper xwinwrap-git; do
        archives=("$FURROS_WALLPAPER_PLAYERS_DIR"/"$player"-[0-9r]*.pkg.tar.zst)
        if [[ ${#archives[@]} -ne 1 || ! -f ${archives[0]} ]]; then
            echo "Expected one rebuilt package for $player" >&2
            exit 1
        fi
        [[ $(pacman -Qqp -- "${archives[0]}") == "$player" ]] || exit 1
        wallpaper_players+=("${archives[0]}")
    done
fi
keyring_revoked=$AIR/usr/share/furros/revoked-signers
: "${SOURCE_DATE_EPOCH:?Set the build epoch}"
[[ $SOURCE_DATE_EPOCH =~ ^[0-9]+$ ]] || { echo 'Invalid SOURCE_DATE_EPOCH' >&2; exit 1; }
if (( EUID == 0 )); then
    # Keep the working directory in .BUILDINFO stable for repository builds.
    B=/var/tmp/furros-packages
    exec {build_lock}>/run/furros-package-build.lock
    flock "$build_lock"
    mkdir -m 0711 -- "$B"
else
    [[ -n $only ]] || { echo 'Building the full repository requires root.' >&2; exit 1; }
    scratch=$(realpath -e -- "${TMPDIR:-/tmp}")
    B=$(mktemp -d "$scratch/furros-packages.XXXXXXXX")
    [[ $(realpath -e -- "$B") == "$scratch"/furros-packages.* ]] || exit 1
fi
trap 'rm -rf -- "$B"' EXIT
builder=${FURROS_BUILD_USER:-builder}
if (( EUID == 0 )); then
    [[ $(id -u "$builder") != 0 ]] || exit 1
fi
cargo build --manifest-path "$tool_dir/rust-tools/Cargo.toml" --locked \
    --target-dir "$B/tools" --bin staged_packages --bin cachyos_packages
"$B/tools/debug/staged_packages" --prepare "$AIR" "$B/plan"
if [[ -n $only && $only != furrboot ]] && ! grep -Fxq -- "$only" "$B/plan/packages"; then
    echo "Unknown staged package: $only" >&2
    exit 1
fi
if [[ $only == furrboot && -z ${FURROS_FURRBOOT_EFI:-} ]]; then
    echo 'Set FURROS_FURRBOOT_EFI to build the FurrBoot package.' >&2
    exit 1
fi
if [[ $only == furros-keyring && -z $public_certificate ]]; then
    echo 'Supply the package-signing public certificate and FURROS_REPO_SIGNER for furros-keyring.' >&2
    exit 1
fi
mkdir -- "$OUT"

# Package scripts are generated from the same manifest for full and single builds.
mkpkg() {
    local name=$1 d=$B/$1
    mkdir -- "$d"
    ln -s "$AIR" "$d/input"
    cp -- "$B/plan/$name/paths" "$d/paths"
    generated_metadata "$name" > "$d/PKGBUILD"
    cat >> "$d/PKGBUILD" <<'EOF'
options=(!strip !debug)
package() {
    while IFS= read -r p; do
        mkdir -p "$pkgdir/$(dirname "$p")"
        # makepkg supplies root ownership, including in single-UID build containers.
        cp -a --no-preserve=ownership "$startdir/input/$p" "$pkgdir/$p"
    done < "$startdir/paths"
    # Executables can lose their mode in a Windows checkout.
    find "$pkgdir" \( -path '*/usr/local/bin/*' -o -path '*/usr/lib/furros/ssh-setup' \
        -o -path '*/usr/lib/furros/snapshot-before-upgrade' \
        -o -path '*/usr/lib/systemd/user-environment-generators/*' \
        -o -path '*/etc/grub.d/11_furros_safe_graphics' -o -path '*/etc/grub.d/45_furros_power' \) -type f -exec chmod 755 {} +
    find "$pkgdir" -name '*.py' -type f -exec sh -c 'head -c2 "$1" | grep -q "#!" && chmod 755 "$1"' _ {} \;
    find "$pkgdir" -name __pycache__ -prune -exec rm -rf {} +
    rm -f "$pkgdir/usr/share/backgrounds/furros/current.png"
    rm -rf "$pkgdir/usr/share/furros/pkgs" "$pkgdir/usr/share/furros/repo" "$pkgdir/usr/share/furros/files.list"
}
EOF
}

package_arch() {
    # Packages with native executables cannot be installed on other architectures.
    case $1 in
        furros-branding|furros-control-center|furros-drivers|furros-core|furros-report|furros-update|furros-wallpapers|furros-academy) echo x86_64 ;;
        *) echo any ;;
    esac
}

generated_metadata() {
    local name=$1 dep
    local -a info
    mapfile -t info < "$B/plan/$name/metadata"
    printf 'pkgname=%s\npkgver=%s\npkgrel=%s\npkgdesc=%q\n' \
        "$name" "${info[0]}" "${info[1]}" "${info[2]}"
    printf 'arch=(%s)\nurl="https://furros.xyz"\nlicense=(GPL-3.0-or-later)\n' "$(package_arch "$name")"
    printf 'depends=('
    for dep in "${info[@]:3}"; do printf ' %q' "$dep"; done
    printf ')\n'
}

if [[ -z $only || $only == furros-keyring ]]; then
    KEY=${FURROS_REPO_SIGNER:-}
    KEY=${KEY^^}
    [[ $KEY =~ ^[A-F0-9]{40}$ && -s $keyring_revoked ]] || { echo 'Missing or invalid signing fingerprint' >&2; exit 1; }
    if grep -Fxiq -- "$KEY" "$keyring_revoked"; then
        echo 'The selected repository signing key is retired' >&2
        exit 1
    fi
    KR=$B/keyring-files
    mkdir -- "$KR"
    if [[ -n $public_certificate ]]; then
        bash "$tool_dir/repository.sh" export "$public_certificate" "$KEY" "$keyring_revoked" > "$KR/furros.gpg"
    else
        : "${FURROS_REPO_SIGNING_HOME:?Set the repository signing GnuPG home}"
        export GNUPGHOME="$FURROS_REPO_SIGNING_HOME"
        gpg --batch --list-secret-keys "$KEY" >/dev/null
        gpg --batch --export "$KEY" > "$KR/furros.gpg"
    fi
    [[ -s $KR/furros.gpg ]]
    if [[ -z $only ]]; then
        printf '%s\n' "$KEY" > "$OUT/furros.fingerprint"
        cp "$KR/furros.gpg" "$OUT/furros.gpg"
    fi
    printf '%s:4:\n' "$KEY" > "$KR/furros-trusted"
    cp "$keyring_revoked" "$KR/furros-revoked"
    mkdir -- "$B/furros-keyring"
    ln -s ../keyring-files "$B/furros-keyring/input"
    cat > "$B/furros-keyring/furros-keyring.install" <<'EOF'
check_furros_keys() {
    local home work active file ring='' state before
    home=$(usr/bin/pacman-conf GPGDir) || return 1
    home=${home%/}
    [ -n "$home" ] && [ -d "$home" ] || return 1
    work=$1
    active=$(cat usr/share/pacman/keyrings/furros-trusted) || return 1
    [ "${active%:4:}:4:" = "$active" ] || return 1
    active=${active%:4:}
    # Match the read-only CLI check. The pacman directory is shared for
    # public lookups. Do not copy secret material or maintain its trustdb.
    for file in pubring.gpg pubring.kbx; do
        if [ -e "$home/$file" ]; then
            [ -z "$ring" ] || return 1
            ring=$file
        fi
    done
    [ -n "$ring" ] || return 1
    for file in "$home" "$home/$ring" "$home/trustdb.gpg"; do
        [ -O "$file" ] && [ ! -L "$file" ] || return 1
        case $(stat -c '%A' -- "$file") in
            ?????w*|????????w*|'') return 1 ;;
        esac
    done
    before=$(stat -c '%d:%i:%s:%y:%z' -- "$home/$ring" "$home/trustdb.gpg") || return 1
    for file in "$ring" trustdb.gpg; do
        [ -f "$home/$file" ] && [ -s "$home/$file" ] || return 1
        cp -- "$home/$file" "$work/" || return 1
    done
    state=$(usr/bin/gpg --no-options --homedir "$work" --batch --no-autostart \
        --no-auto-check-trustdb --with-colons --list-keys) || return 1
    [ "$(stat -c '%d:%i:%s:%y:%z' -- "$home/$ring" "$home/trustdb.gpg")" = "$before" ] || return 1
    printf '%s\n' "$state" | awk -F: -v active="$active" '
        function valid(s) { return length(s) == 40 && s ~ /^[0-9A-Fa-f]+$/ }
        BEGIN { if (!valid(active)) invalid = 1 }
        FILENAME != "-" {
            if (!valid($0) || toupper($0) == toupper(active)) invalid = 1
            retired[toupper($0)] = 1
            total++
            next
        }
        $1 == "pub" { primary = 1; validity = $2; flags = $12; next }
        $1 == "sub" { primary = 0 }
        primary && $1 == "fpr" {
            primary = 0
            key = toupper($10)
            if (key in retired) {
                if (flags !~ /D/ && validity != "r") invalid = 1
                delete retired[key]
            }
            if (key == toupper(active) && validity ~ /^[fu]$/ && flags !~ /D/ && flags ~ /S/) ok = 1
        }
        END {
            if (!ok || !total || invalid) exit 1
            for (key in retired) print key
        }
    ' usr/share/pacman/keyrings/furros-revoked -
}

post_install() (
    local work missing
    if ! usr/bin/pacman-key -l >/dev/null 2>&1; then
        printf '%s\n' 'FurrOS: pacman keyring has not been initialized. Run pacman-key --populate furros after initialization.' >&2
        return 1
    fi
    work=$(mktemp -d /tmp/furros-key-check.XXXXXXXX) || return 1
    trap 'rm -rf -- "$work"' EXIT
    # Always submit the full revocation policy. On any failure keep the
    # original diagnostics, including missing public keys.
    if ! LC_ALL=C LANGUAGE=C usr/bin/pacman-key --populate furros >"$work/populate.log" 2>&1 ||
            ! missing=$(check_furros_keys "$work"); then
        cat "$work/populate.log" >&2
        printf '%s\n' 'FurrOS: check package signing keys before updating again.' >&2
        return 1
    fi
    # pacman-key also looks up retired keys that were never installed.
    # Only annotate its exact, independently confirmed single-key case.
    awk -v absent="$missing" '
        { lines[NR] = $0 }
        $0 == "gpg: error reading key: No public key" { missing++; at = NR }
        END {
            known = missing == 1 && length(absent) == 40 && absent ~ /^[0-9A-F]+$/ &&
                lines[at-1] == "==> Appending keys from furros.gpg..." &&
                lines[at+1] == "==> Disabling revoked keys in keyring..."
            for (n = 1; n <= NR; n++) {
                if (known && n == at)
                    printf "FurrOS: pacman-key reported \"No public key\". Retired signer %s is absent.\n", absent
                else print lines[n]
            }
        }
    ' "$work/populate.log" || return 1
    printf '%s\n' 'FurrOS: verified the trusted package signer. Retired keys are absent, revoked or disabled.'
)
post_upgrade() { post_install; }
EOF
    generated_metadata furros-keyring > "$B/furros-keyring/PKGBUILD"
    cat >> "$B/furros-keyring/PKGBUILD" <<'EOF'
install=furros-keyring.install
package() {
    install -Dm644 "$startdir/input/furros.gpg" "$pkgdir/usr/share/pacman/keyrings/furros.gpg"
    install -Dm644 "$startdir/input/furros-trusted" "$pkgdir/usr/share/pacman/keyrings/furros-trusted"
    install -Dm644 "$startdir/input/furros-revoked" "$pkgdir/usr/share/pacman/keyrings/furros-revoked"
}
EOF
fi

if [[ -z $only || $only == furros-mirrorlist ]]; then
    case ${FURROS_REPO_OFFLINE:-0} in
        1) printf '# Packages were installed from the signed ISO repository.\n' > "$B/mirrorlist.txt" ;;
        0)
            : "${FURROS_REPO_URL:?Set the primary HTTPS repository URL or FURROS_REPO_OFFLINE=1}"
            read -r -a mirrors <<< "${FURROS_REPO_MIRRORS:-}"
            "$B/tools/debug/staged_packages" --mirrorlist \
                "$FURROS_REPO_URL" "${mirrors[@]}" > "$B/mirrorlist.txt"
            ;;
        *) echo 'FURROS_REPO_OFFLINE must be 0 or 1.' >&2; exit 1 ;;
    esac
    mkdir -- "$B/furros-mirrorlist"
    ln -s ../mirrorlist.txt "$B/furros-mirrorlist/input"
    generated_metadata furros-mirrorlist > "$B/furros-mirrorlist/PKGBUILD"
    cat >> "$B/furros-mirrorlist/PKGBUILD" <<'EOF'
backup=(etc/pacman.d/furros-mirrorlist)
package() {
    install -Dm644 "$startdir/input" "$pkgdir/etc/pacman.d/furros-mirrorlist"
}
EOF
fi

while IFS= read -r name; do
    case "$name" in furros-keyring|furros-mirrorlist) continue ;; esac
    [[ -z $only || $name == "$only" ]] || continue
    mkpkg "$name"
done < "$B/plan/packages"

# ---------------------------------------------------------------- build, sign, index
build_package() {
    local d=$1
    local packager=${PACKAGER:-'FurrOS <community-build@furros.invalid>'}
    if (( EUID == 0 )); then
        chown -R "$builder": "$d"
        (cd "$d" && runuser -u "$builder" -- env -u GNUPGHOME PKGDEST="$d" PACKAGER="$packager" \
            makepkg --nosign --nodeps --noconfirm >/dev/null)
    else
        (cd "$d" && env -u GNUPGHOME PKGDEST="$d" PACKAGER="$packager" \
            makepkg --nosign --nodeps --noconfirm >/dev/null)
    fi
}

stage_furrboot() {
    local source=$2 d=$3 efi description archive file
    efi=$(realpath -e -- "$1") && [[ -f $efi ]] || {
        echo 'FURROS_FURRBOOT_EFI must point to the built EFI file.' >&2
        return 1
    }
    description=$(LC_ALL=C file -b -- "$efi")
    if [[ $description != PE32+* || $description != *x86-64* ||
          ( $description != *'EFI (application)'* && $description != *'EFI application'* ) ]]; then
        echo 'FURROS_FURRBOOT_EFI must be an x86-64 UEFI application.' >&2
        return 1
    fi
    mkdir -- "$d"
    for file in PKGBUILD README.md furrboot.install furrboot-update furrboot-install furrboot-theme \
        95-furrboot.hook 96-furrboot-limine.hook 50-furrboot.snapper-plugin furrboot-update.service \
        btrfs_x64.efi efifs-LICENSE limine-furros.png; do
        install -m 0644 -- "$source/$file" "$d/$file"
    done
    install -m 0644 -- "$efi" "$d/furrboot.efi"
    build_package "$d"
    local archives=("$d"/furrboot-[0-9]*-x86_64.pkg.tar.zst)
    [[ ${#archives[@]} -eq 1 && -f ${archives[0]} && ! -L ${archives[0]} ]] || {
        echo 'Expected exactly one newly built x86-64 FurrBoot package.' >&2
        return 1
    }
    archive=${archives[0]}
    [[ $(pacman -Qqp -- "$archive") == furrboot ]] || {
        echo 'The generated package metadata does not identify FurrBoot.' >&2
        return 1
    }
    bsdtar -xOf "$archive" usr/lib/furrboot/furrboot.efi | cmp -s -- "$efi" - || {
        echo 'The FurrBoot package does not contain the requested EFI binary.' >&2
        return 1
    }
    install -m 0644 -- "$archive" "$OUT/"
    printf 'Prepared optional FurrBoot package %s\n' "${archive##*/}"
}

if [[ -n ${FURROS_FURRBOOT_EFI:-} && ( -z $only || $only == furrboot ) ]]; then
    stage_furrboot "$FURROS_FURRBOOT_EFI" "$tool_dir/../bootloader/furros" "$B/furrboot"
fi
while IFS= read -r name; do
    d=$B/$name
    [[ -f $d/PKGBUILD ]] || continue
    build_package "$d"
    mapfile -t details < "$B/plan/$name/metadata"
    expected_version=${details[0]}-${details[1]}
    archive=$d/$name-$expected_version-$(package_arch "$name").pkg.tar.zst
    if [[ ! -f $archive || -L $archive || $(pacman -Qp -- "$archive") != "$name $expected_version" ]]; then
        echo "Expected newly built archive for $name $expected_version" >&2
        exit 1
    fi
    install -m 0644 -- "$archive" "$OUT/"
done < "$B/plan/packages"

verify_revisions() {
    if [[ -n ${FURROS_PREVIOUS_REPO_DIR:-} ]]; then
        "$B/tools/debug/staged_packages" --verify-revisions "$FURROS_PREVIOUS_REPO_DIR" "$OUT"
    fi
}
if [[ -n $only ]]; then
    verify_revisions
    printf 'Unsigned %s package ready at %s\n' "$only" "$OUT"
    exit 0
fi
"$B/tools/debug/cachyos_packages" "${FURROS_CACHYOS_DIR:-$tool_dir/../kernel/linux-cachyos}" --stage "$OUT"
if [[ -n ${FURROS_NVIDIA_580_DIR:-} ]]; then
    nvidia_version=
    for name in nvidia-580xx-utils nvidia-580xx-dkms lib32-nvidia-580xx-utils; do
        archives=("$FURROS_NVIDIA_580_DIR"/"$name"-[0-9]*.pkg.tar.zst)
        if [[ ${#archives[@]} -ne 1 || ! -f ${archives[0]} || -L ${archives[0]} ]]; then
            echo "Expected exactly one NVIDIA package archive for $name" >&2
            exit 1
        fi
        metadata=$(bsdtar -xOf "${archives[0]}" .PKGINFO)
        read -r actual version <<< "$(LC_ALL=C pacman -Qp -- "${archives[0]}")"
        if [[ $actual != "$name" || $version != 580.* ]] || ! grep -Fxq 'arch = x86_64' <<< "$metadata"; then
            echo "Unexpected name, version or architecture for $name: $actual $version" >&2
            exit 1
        fi
        if [[ -n $nvidia_version && $nvidia_version != "${version%-*}" ]]; then
            echo "NVIDIA driver and utilities must have the same upstream version." >&2
            exit 1
        fi
        nvidia_version=${version%-*}
        install -m 0644 "${archives[0]}" "$OUT/"
    done
fi
install -m 0644 -- "${wallpaper_players[@]}" "$OUT/"
verify_revisions
if [[ -n $public_certificate ]]; then
    printf 'Unsigned packages ready at %s\n' "$OUT"
    exit 0
fi
cd "$OUT"
for f in *.pkg.tar.zst; do
    gpg --batch --yes --detach-sign --no-armor -u "$KEY" "$f"
    gpg --batch --assert-signer "$KEY" --verify "$f.sig" "$f"
done
repo-add -q --include-sigs furros.db.tar.zst ./*.pkg.tar.zst
for n in furros.db furros.files; do
    archive="$n.tar.zst"
    gpg --batch --yes --detach-sign --no-armor -u "$KEY" "$archive"
    # Publish regular files under the names pacman requests.
    cp --remove-destination -- "$archive" "$n"
    cp --remove-destination -- "$archive.sig" "$n.sig"
    gpg --batch --assert-signer "$KEY" --verify "$n.sig" "$n"
done
ls -la "$OUT"
