<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta

[Русский](README.md) · **English** · [Deutsch](README.de.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS is a Linux distribution for x86_64 PCs. Boot the Live session to try the system, check your hardware and choose a desktop in the installer.

**[What’s new in 4.6 RC2](docs/4.6.md)** · [Test results](docs/4.6-checks.md)

## Downloads

| Channel | Editions | Internet access |
| --- | --- | --- |
| [Stable · 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Offline or the smaller Arch Lite | Offline includes Xfce and Firefox. Lite downloads packages during installation |
| [Preview · 4.6 RC2](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc2) | Ubuntu 26.04 LTS for a first install, or Arch Linux for users who prefer rolling updates | Ubuntu and Arch Offline can install Xfce offline. Arch Lite and additional online packages need a connection |

[Mirror status](https://status.furros.ru/) · [Build guide](BUILD.md)

## Install from Windows

1. Download [FurrOS Downloader for Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.6-rc2/FurrOS-Downloader-4.3.2.1-4.6.exe). Choose a channel and save location. Preview defaults to Ubuntu.
2. Wait for SHA-256 verification. Write a USB drive or try the experimental Live boot from an internal drive on compatible UEFI computers.
3. Back up your files before partitioning. To keep Windows, choose free space or a supported NTFS shrink and review the proposed layout before confirming.

The linked 4.6 RC2 EXE uses a SignPath test certificate. Windows may show an untrusted publisher warning. Checksums and signatures are on the release page. [Dual boot checks](docs/windows-live-qa.md) use virtual NTFS volumes. A running Windows installation, BitLocker and booting back into Windows still need separate testing. [Code signing policy](https://furros.xyz/code-signing.html).

## What changes in 4.6

Both Live editions start Xfce and the same Rust installer, now available in German as well. FurrOS Control Center brings together system updates, drivers and desktop selection. After adding a desktop, save your work, sign out and select the new session at login. COSMIC and Niri are optional on Ubuntu. Deepin DDE is available on Arch.

## Updates

Run `furros-update` to update from your configured repositories. A pinned channel can keep you on an older version. See the [4.6 upgrade guide](docs/4.6.md#обновление), [legacy recovery](tools/migration/README.md) or [R4b migration instructions](tools/migration/R4.md). Switching between Ubuntu and Arch requires an installation from ISO.

Original Zapret2 and TG WS Proxy installer contribution by [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Our [local linux-cachyos build](kernel/linux-cachyos/) uses the kernel, configuration and PKGBUILD from [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[FurrOS artists](https://furros.ru/artists.html?lang=en) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
