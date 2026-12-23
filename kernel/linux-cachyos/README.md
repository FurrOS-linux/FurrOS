# linux-cachyos

This is a local build of the [CachyOS kernel](https://github.com/CachyOS/linux)
for Arch Linux. The PKGBUILD and kernel configuration come from
[CachyOS/linux-cachyos at 099f92d](https://github.com/CachyOS/linux-cachyos/tree/099f92d8c38de495015370490290213d72becf1a/linux-cachyos).
The original maintainers and contributors are listed in the PKGBUILD.
The [packaging repository](https://github.com/CachyOS/linux-cachyos/blob/099f92d8c38de495015370490290213d72becf1a/LICENSE.md)
uses GPLv3. The kernel package declares GPL-2.0-only.

This recipe uses the [cachyos-7.3.1-1 source release](https://github.com/CachyOS/linux/releases/tag/cachyos-7.3.1-1)
and the original configuration. Local changes include GCC without LTO by default,
no GCC package suffix, pkgrel 3 and a patch to keep sched_ext kfunc metadata
in BTF when building with GCC and pahole 1.32.

The resulting packages share the names `linux-cachyos` and `linux-cachyos-headers`
with upstream. These local builds are unofficial. Keep them separate from
upstream binaries. FurrBoot still recognizes older installations under
the historical package name `linux-furros`.
