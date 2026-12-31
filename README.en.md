<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0-beta5

[Русский](README.md) · **English** · [Deutsch](README.de.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS is a Linux distribution for x86_64 PCs. Boot the Live session to try the system, check your hardware and choose a desktop in the installer.

**OPEN BETA TEST** · [Changes and installation checks (Russian)](docs/1.0-beta5.md)

This branch prepares 1.0-beta5. The download links below point to the published 4.7 release.

**Stable release of the FurrOS 1.0 beta series** · [What's new in 4.7](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) · [Installation and signature verification](INSTALL.md)

## Download FurrOS 1.0 Beta 4.7

[furros.xyz](https://furros.xyz/download.html?lang=en) · [furros.ru](https://furros.ru/download.html?lang=en) · [furros.online](https://furros.online/download.html?lang=en) · [status.furros.ru](https://status.furros.ru/)

- **[Arch Lite](https://furros.xyz/download.html?lang=en)** — choose a desktop and apps during an online install. Use a USB drive of at least 4 GB.
- **[Arch Offline](https://furros.xyz/download.html?lang=en)** — install Xfce and Firefox without an internet connection. Use a USB drive of at least 8 GB.

New installations include Linux, Zen, LTS and CachyOS. Choose the default during installation. The others remain available in the boot menu.

### [FurrOS Downloader · Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe)

Choose an image and a destination. Wait for the SHA-256 check before writing the ISO to a USB drive. Compatible UEFI systems also support experimental Live boot from an internal drive.

[SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sig) · [SignPath](https://furros.xyz/code-signing.html)

This EXE uses a SignPath test certificate. Windows may flag the publisher as untrusted. Check the digest and the OpenPGP signature before running it.

## Upgrading an existing FurrOS Arch system

Back up your files, boot the regular system and [verify the script](INSTALL.md) before running the check. This migration is for Arch only.

[FurrOS-Migrate-to-4.7.sh](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh) · [SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sig)

~~~bash
sudo bash ./FurrOS-Migrate-to-4.7.sh --check
~~~

If the check succeeds, repeat the command without `--check`. Existing installations keep their kernels. Use `furros-update` for routine updates on 4.7.

---

Original Zapret2 and TG WS Proxy installer contribution by [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Our [local linux-cachyos build](kernel/linux-cachyos/) uses the kernel, configuration and PKGBUILD from [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[FurrOS artists](https://furros.ru/artists.html?lang=en) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
