# Release-only adjustments to the temporary Archiso profile and builder.
# shellcheck shell=bash

furros_live_profile() {
    local air=$1 hooks=$2 conf
    conf=$air/etc/mkinitcpio.conf.d/archiso.conf
    # Leave the distribution's microcode hook intact for installed systems.
    grep -Eq '^HOOKS=\(base udev microcode ' "$conf" || {
        echo 'Unexpected Live HOOKS. Check the Archiso profile.' >&2
        return 1
    }
    install -Dm755 "$hooks/furros-live-microcode" "$air/etc/initcpio/install/furros-live-microcode" || return 1
    sed -i 's/^HOOKS=(base udev microcode /HOOKS=(base udev plymouth furros-live-microcode /' "$conf" || return 1
    grep -q '^HOOKS=(base udev plymouth furros-live-microcode ' "$conf"
}

furros_hdt_modalias() {
    # BIOS HDT has one index. Select the default Live kernel by pkgbase,
    # independent of package installation order and filesystem enumeration.
    local root=$1 pkg alias=''
    for pkg in "$root"/*/pkgbase; do
        [[ -f $pkg && $(<"$pkg") == linux ]] || continue
        if [[ -n $alias ]]; then
            echo 'Ambiguous Live linux module trees' >&2
            return 1
        fi
        alias=${pkg%/*}/modules.alias
    done
    if [[ -z $alias || ! -f $alias || ! -s $alias ]]; then
        echo 'Missing modules.alias for the Live linux kernel' >&2
        return 1
    fi
    gzip -cn9 -- "$alias"
}

furros_prepare_mkarchiso() {
    local source=$1 target=$2
    # Archiso 92 uses find -print ... -quit. That adds a temporary path
    # before the gzip stream and randomly selects linux or linux-lts.
    {
        declare -f furros_hdt_modalias
        sed -e "/-name 'modules[.]alias' .*gzip /s|find .* -quit|furros_hdt_modalias \"\${pacstrap_dir}/usr/lib/modules\"|" \
            -e "/^[[:space:]]*xorriso .* -as mkisofs /s| -as mkisofs | -as mkisofs --set_all_file_dates \"=\${SOURCE_DATE_EPOCH}\" |" \
            "$source"
    } > "$target" || return 1
    [[ $(grep -cF 'furros_hdt_modalias "${pacstrap_dir}/usr/lib/modules"' "$target") == 1 ]] || {
        echo 'Archiso HDT implementation changed, check module selection' >&2
        return 1
    }
    bash -O extglob -n "$target"
}
