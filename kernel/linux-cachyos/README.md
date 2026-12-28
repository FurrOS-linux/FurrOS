# linux-cachyos

This is a local build of the [CachyOS kernel](https://github.com/CachyOS/linux)
for Arch Linux. The PKGBUILD and kernel configuration come from
[CachyOS/linux-cachyos at 099f92d](https://github.com/CachyOS/linux-cachyos/tree/099f92d8c38de495015370490290213d72becf1a/linux-cachyos).
The original maintainers and contributors are listed in the PKGBUILD.
The [packaging repository](https://github.com/CachyOS/linux-cachyos/blob/099f92d8c38de495015370490290213d72becf1a/LICENSE.md)
uses GPLv3. The kernel package declares GPL-2.0-only.

We build [cachyos-7.3.10-1](https://github.com/CachyOS/linux/releases/tag/cachyos-7.3.10-1)
with GCC, no LTO and no compiler suffix. The recipe uses pkgrel 3 and
keeps sched_ext kfunc metadata in BTF with GCC and pahole 1.32. The CPU
target is generic x86-64, level 1, independent of the build machine.

Run `bash tools/build_cachyos.sh --verify-source` from the repository root
on Arch to verify the source archive, signature, configuration and patch.
Build as an ordinary user with `bash tools/build_cachyos.sh ../cachy-pair`.
The output directory must be new. Set `FURROS_CACHYOS_SOURCES` to an
existing directory to reuse the downloaded tarball and its detached signature.
The script imports the upstream signer's public key into a temporary keyring.
The fingerprint for this source release is
`FA8F4EED8E0A3C02E087A18E886DC30D41BCA90F`.

Both packages must be built from this checkout's PKGBUILD. Use the same
pair for Arch Lite and Offline. The FurrOS repository build checks the
package metadata and recipe digest before signing. See [BUILD.md](../../BUILD.md).

The resulting packages share the names `linux-cachyos` and `linux-cachyos-headers`
with upstream. These local builds are unofficial. Keep them separate from
upstream binaries. FurrBoot still recognizes older installations under
the historical package name `linux-furros`.
