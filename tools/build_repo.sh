#!/usr/bin/env bash
# Build FurrOS packages from the staged image using an explicitly provisioned signing key.
# Usage: build_repo.sh <airootfs> <new-output-dir> [public-certificate-for-unsigned-build]
set -euo pipefail
AIR=$(realpath "$1")
OUT=$(realpath -m "$2")
KEY=${FURROS_REPO_SIGNER^^}
public_certificate=${3:-}
keyring_revoked=$AIR/usr/share/furros/revoked-signers
[[ $KEY =~ ^[A-F0-9]{40}$ && -s $keyring_revoked ]] || { echo 'Missing or invalid signing fingerprint' >&2; exit 1; }
if grep -Fxiq -- "$KEY" "$keyring_revoked"; then
    echo 'The selected repository signing key is retired' >&2
    exit 1
fi
if [[ -z $public_certificate ]]; then
    : "${FURROS_REPO_SIGNING_HOME:?Set the repository signing GnuPG home}"
    export GNUPGHOME="$FURROS_REPO_SIGNING_HOME"
    gpg --batch --list-secret-keys "$KEY" >/dev/null
fi
VER=1.0.r$(date -u -d "@${SOURCE_DATE_EPOCH:?Set the build epoch}" +%Y%m%d%H%M)
# makepkg records its working directory in .BUILDINFO, so keep it stable between builds.
B=/var/tmp/furros-packages
exec {build_lock}>/run/furros-package-build.lock
flock "$build_lock"
mkdir -m 0711 -- "$B"
trap 'rm -rf -- "$B"' EXIT
mkdir -- "$OUT"
builder=${FURROS_BUILD_USER:-builder}
[[ $(id -u "$builder") != 0 ]] || exit 1

# ---------------------------------------------------------------- what goes where
# every path the installer used to copy (build.sh writes usr/share/furros/files.list)
mapfile -t ALL < <(sed 's|^/||' "$AIR/usr/share/furros/files.list")
DRIVERS=(usr/lib/furros/drivers usr/local/bin/furros-drivers)
# names of the Pack (Boosty supporters) for «About FurrOS»: tiny, so it can be rebuilt on its own
STAYA=(usr/share/furros-staya)
ACADEMY=(usr/lib/furros/academy usr/local/bin/furros-academy usr/share/applications/furros-academy.desktop
         usr/local/bin/furros-welcome usr/share/applications/furros-welcome.desktop
         usr/local/bin/furros-ssh-setup usr/lib/furros/ssh-setup usr/share/applications/furros-ssh-setup.desktop
         usr/share/polkit-1/actions/xyz.furros.ssh-setup.policy
         usr/local/bin/furros-about usr/local/bin/furros-lapa usr/share/applications/furros-about.desktop
         etc/xdg/autostart/furros-lapa.desktop)
# the «FurrOS Wallpapers» picker ships with the wallpapers it shows
WALLS=(usr/share/backgrounds/furros usr/lib/furros/wallpapers usr/local/bin/furros-set-wallpaper usr/local/bin/furros-wallpapers-app
       usr/local/bin/furros-customization usr/share/applications/furros-customization.desktop)
BRANDING=()
for p in "${ALL[@]}"; do
    case "$p" in
        usr/lib/furros/drivers*|usr/local/bin/furros-drivers|usr/lib/furros/academy*|usr/local/bin/furros-academy|\
        usr/local/bin/furros-welcome|usr/share/applications/furros-academy.desktop|usr/share/applications/furros-welcome.desktop|usr/share/backgrounds/furros*|\
        usr/local/bin/furros-ssh-setup|usr/lib/furros/ssh-setup|usr/share/applications/furros-ssh-setup.desktop|usr/share/polkit-1/actions/xyz.furros.ssh-setup.policy|\
        usr/local/bin/furros-about|usr/local/bin/furros-lapa|usr/share/applications/furros-about.desktop|etc/xdg/autostart/furros-lapa.desktop|usr/share/furros-staya*|\
        usr/lib/furros/wallpapers*|usr/local/bin/furros-set-wallpaper|usr/local/bin/furros-wallpapers-app|usr/local/bin/furros-customization|usr/share/applications/furros-customization.desktop) ;;
        usr/share/wallpapers/FurrOS*) WALLS+=("$p") ;;
        *) BRANDING+=("$p") ;;
    esac
done

# ---------------------------------------------------------------- keyring + mirrorlist files
KR=$B/keyring-files
mkdir -p "$KR"
if [[ -n $public_certificate ]]; then
    bash "$(dirname "$0")/repository.sh" export "$public_certificate" "$KEY" "$keyring_revoked" > "$KR/furros.gpg"
else
    gpg --batch --export "$KEY" > "$KR/furros.gpg"
fi
[[ -s $KR/furros.gpg ]]
printf '%s\n' "$KEY" > "$OUT/furros.fingerprint"
cp "$KR/furros.gpg" "$OUT/furros.gpg"
echo "$KEY:4:" > "$KR/furros-trusted"
cp "$keyring_revoked" "$KR/furros-revoked"
case ${FURROS_REPO_OFFLINE:-0} in
    1) printf '# Packages were installed from the signed ISO repository.\n' > "$B/mirrorlist.txt" ;;
    0)
        : "${FURROS_REPO_URL:?Set the primary HTTPS repository URL or FURROS_REPO_OFFLINE=1}"
        read -r -a mirrors <<< "${FURROS_REPO_MIRRORS:-}"
        PYTHONPATH="$(dirname "$0")/../src/installer" python3 -c \
            'import sys; from repo_urls import mirrorlist_text; sys.stdout.write(mirrorlist_text(sys.argv[1:]))' \
            "$FURROS_REPO_URL" "${mirrors[@]}" > "$B/mirrorlist.txt"
        ;;
    *) echo 'FURROS_REPO_OFFLINE must be 0 or 1.' >&2; exit 1 ;;
esac

# ---------------------------------------------------------------- PKGBUILDs
# copy <paths...> from the airootfs into $pkgdir, keeping directories, links and modes
mkpkg() {  # name desc depends... -- paths...
    local name=$1 desc=$2; shift 2
    local deps=() paths=()
    while [[ $# -gt 0 && $1 != -- ]]; do deps+=("'$1'"); shift; done
    [[ ${1:-} == -- ]] && shift
    paths=("$@")
    local d=$B/$name
    mkdir -p "$d"
    ln -s "$AIR" "$d/input"
    printf '%s\n' "${paths[@]}" > "$d/paths"
    cat > "$d/PKGBUILD" <<EOF
pkgname=$name
pkgver=$VER
pkgrel=1
pkgdesc="$desc"
arch=(any)
url="https://furros.xyz"
license=(GPL-3.0-or-later)
depends=(${deps[*]})
options=(!strip !debug)
package() {
    while read -r p; do
        [[ -z \$p ]] && continue
        mkdir -p "\$pkgdir/\$(dirname "\$p")"
        cp -a "\$startdir/input/\$p" "\$pkgdir/\$p"
    done < "\$startdir/paths"
    # executables (Windows checkouts lose the x bit)
    find "\$pkgdir" \( -path '*/usr/local/bin/*' -o -path '*/usr/lib/furros/ssh-setup' \
        -o -path '*/usr/lib/systemd/user-environment-generators/*' \
        -o -path '*/etc/grub.d/11_furros_safe_graphics' -o -path '*/etc/grub.d/45_furros_power' \) -type f -exec chmod 755 {} +
    find "\$pkgdir" -name '*.py' -type f -exec sh -c 'head -c2 "\$1" | grep -q "#!" && chmod 755 "\$1"' _ {} \;
    find "\$pkgdir" -name __pycache__ -prune -exec rm -rf {} +
    rm -f "\$pkgdir/usr/share/backgrounds/furros/current.png"   # the installer points it at the chosen wallpaper
    rm -rf "\$pkgdir/usr/share/furros/pkgs" "\$pkgdir/usr/share/furros/repo" "\$pkgdir/usr/share/furros/files.list"
}
EOF
}

# keyring (its own PKGBUILD: files come from $KR, populated after install)
mkdir -p "$B/furros-keyring"
ln -s ../keyring-files "$B/furros-keyring/input"
cat > "$B/furros-keyring/furros-keyring.install" <<'EOF'
post_install() {
    if usr/bin/pacman-key -l >/dev/null 2>&1; then
        usr/bin/pacman-key --populate furros
    fi
}
post_upgrade() { post_install; }
EOF
cat > "$B/furros-keyring/PKGBUILD" <<EOF
pkgname=furros-keyring
pkgver=$VER
pkgrel=1
pkgdesc="FurrOS package signing key"
arch=(any)
url="https://furros.xyz"
license=(GPL-3.0-or-later)
install=furros-keyring.install
package() {
    install -Dm644 "\$startdir/input/furros.gpg" "\$pkgdir/usr/share/pacman/keyrings/furros.gpg"
    install -Dm644 "\$startdir/input/furros-trusted" "\$pkgdir/usr/share/pacman/keyrings/furros-trusted"
    install -Dm644 "\$startdir/input/furros-revoked" "\$pkgdir/usr/share/pacman/keyrings/furros-revoked"
}
EOF
mkdir -p "$B/furros-mirrorlist"
ln -s ../mirrorlist.txt "$B/furros-mirrorlist/input"
cat > "$B/furros-mirrorlist/PKGBUILD" <<EOF
pkgname=furros-mirrorlist
pkgver=$VER
pkgrel=1
pkgdesc="Where pacman downloads FurrOS packages from"
arch=(any)
url="https://furros.xyz"
license=(GPL-3.0-or-later)
backup=(etc/pacman.d/furros-mirrorlist)
package() {
    install -Dm644 "\$startdir/input" "\$pkgdir/etc/pacman.d/furros-mirrorlist"
}
EOF
mkpkg furros-drivers "FurrOS: detect and install graphics drivers (furros-drivers)" python pciutils -- "${DRIVERS[@]}"
mkpkg furros-staya "The FurrOS Pack: names of the supporters shown in About FurrOS" --  "${STAYA[@]}"
mkpkg furros-academy "Lapa's School: the FurrOS built-in Linux textbook" python pyside6 qt6-webengine furros-staya openssh polkit ufw -- "${ACADEMY[@]}"
mkpkg furros-wallpapers "FurrOS wallpapers and desktop customization" python pyside6 polkit furros-branding -- "${WALLS[@]}"
# noto-fonts-cjk: existing installs get Japanese/Chinese/Korean fonts with the next update (tester report 22.11)
mkpkg furros-branding "FurrOS look: themes, boot splash, login screen, fonts, settings" bash gettext noto-fonts-cjk pyside6 qt6-webengine -- "${BRANDING[@]}"

# ---------------------------------------------------------------- build, sign, index
build_package() {
    local d=$1
    chown -R "$builder": "$d"
    (cd "$d" && runuser -u "$builder" -- env -u GNUPGHOME PKGDEST="$d" \
        makepkg --nosign --nodeps --noconfirm >/dev/null)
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

if [[ -n ${FURROS_FURRBOOT_EFI:-} ]]; then
    stage_furrboot "$FURROS_FURRBOOT_EFI" "$(dirname "$0")/../bootloader/furros" "$B/furrboot"
fi
for d in "$B"/furros-*/; do
    [[ -f $d/PKGBUILD ]] || continue
    build_package "$d"
    cp "$d"/*.pkg.tar.zst "$OUT/"
done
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
if [[ -n ${FURROS_WALLPAPER_PLAYERS_DIR:-} ]]; then
    for player in plasma6-wallpapers-smart-video-wallpaper-reborn mpvpaper xwinwrap-git; do
        archives=("$FURROS_WALLPAPER_PLAYERS_DIR"/"$player"-[0-9r]*.pkg.tar.zst)
        if [[ ${#archives[@]} -ne 1 || ! -f ${archives[0]} ]]; then
            echo "Expected one rebuilt package for $player" >&2
            exit 1
        fi
        [[ $(pacman -Qqp -- "${archives[0]}") == "$player" ]] || exit 1
        install -m 0644 "${archives[0]}" "$OUT/"
    done
fi
if [[ -n $public_certificate ]]; then
    printf 'Unsigned packages ready at %s\n' "$OUT"
    exit 0
fi
cd "$OUT"
for f in *.pkg.tar.zst; do
    gpg --batch --yes --detach-sign --no-armor -u "$KEY" "$f"
    gpg --batch --assert-signer "$KEY" --verify "$f.sig" "$f"
done
repo-add -q --include-sigs furros.db.tar.zst *.pkg.tar.zst
for n in furros.db furros.files; do
    archive="$n.tar.zst"
    gpg --batch --yes --detach-sign --no-armor -u "$KEY" "$archive"
    # Publish regular files under the names pacman requests.
    cp --remove-destination -- "$archive" "$n"
    cp --remove-destination -- "$archive.sig" "$n.sig"
    gpg --batch --assert-signer "$KEY" --verify "$n.sig" "$n"
done
ls -la "$OUT"
