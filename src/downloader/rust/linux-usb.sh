#!/usr/bin/env bash
# The caller supplies a verified ISO through stdin and the chosen drive as $1.
set -euo pipefail
export LC_ALL=C
disk=$1
bytes=$2
identity=$3
sequence=$4
match_disk() {
    [[ -b $disk && $(lsblk -brdno TYPE,TRAN,MAJ:MIN,SIZE,LOG-SEC,RO -- "$disk") == "disk usb $identity 512 0" ]] || return 1
    [[ -z $sequence || $(cat "/sys/class/block/${disk##*/}/diskseq") == "$sequence" ]]
}
match_disk
parts=$(lsblk --noheadings --paths --raw --output PATH,TYPE -- "$disk")
swaps=$(swapon --show=NAME --noheadings --raw)
# Check all children before unmounting any volume. Never unmount the running
# system, swap, or a stack with other users (LVM, RAID, encrypted devices).
declare -a volumes=()
while read -r part kind; do
    [[ -b $part && ( $kind == disk || $kind == part ) ]] || exit 1
    if grep -Fqx -- "$part" <<< "$swaps"; then exit 1; fi
    if targets=$(findmnt -rn --source "$part" --output TARGET); then
        while IFS= read -r target; do
            case "$target" in
                /media/*|/run/media/*|/mnt/*) ;;
                *) exit 1 ;;
            esac
        done <<< "$targets"
        volumes+=("$part")
    fi
done <<< "$parts"
match_disk
for part in "${volumes[@]}"; do
    umount --all-targets -- "$part"
done
exec 3<> "$disk"
match_disk
[[ $disk -ef /proc/self/fd/3 ]]
mounted=$(lsblk --noheadings --raw --output MOUNTPOINTS -- "$disk")
[[ -z $mounted ]]
dd bs=4M count="$bytes" iflag=fullblock,count_bytes conv=fsync status=progress 2>&1 >&3
sum=$(head -c "$bytes" /proc/self/fd/3 | sha256sum)
printf "SUM %s\n" "$sum"
