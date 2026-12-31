<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0-beta5

[Русский](README.md) · [English](README.en.md) · **Deutsch** · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS ist eine Linux-Distribution für x86_64-PCs. In der Live-Sitzung kannst du deine Hardware testen und im Installationsprogramm die gewünschte Desktop-Umgebung auswählen.

**OFFENER BETATEST** · [Änderungen und Installationstests (Russisch)](docs/1.0-beta5.md)

In diesem Zweig bereiten wir 1.0-beta5 vor. Die folgenden Downloads führen zur veröffentlichten Version 4.7.

**Stabile Ausgabe der Betareihe FurrOS 1.0** · [Neuerungen in 4.7](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) · [Installation und Signaturprüfung](INSTALL.md)

## FurrOS 1.0 Beta 4.7 herunterladen

[furros.xyz](https://furros.xyz/download.html?lang=de) · [furros.ru](https://furros.ru/download.html?lang=de) · [furros.online](https://furros.online/download.html?lang=de) · [status.furros.ru](https://status.furros.ru/)

- **[Arch Lite](https://furros.xyz/download.html?lang=de)** — wähle bei der Online-Installation Desktop und Anwendungen aus. Du brauchst einen USB-Stick mit mindestens 4 GB.
- **[Arch Offline](https://furros.xyz/download.html?lang=de)** — installiere Xfce und Firefox ohne Internetverbindung. Du brauchst einen USB-Stick mit mindestens 8 GB.

Eine Neuinstallation enthält Linux, Zen, LTS und CachyOS. Wähle bei der Installation den Standardkernel. Die anderen bleiben über das Bootmenü erreichbar.

### [FurrOS Downloader · Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe)

Wähle ein Abbild und einen Zielordner. Warte die SHA-256-Prüfung ab und schreibe das ISO auf den USB-Stick. Auf kompatiblen UEFI-Systemen kannst du den experimentellen Live-Start vom internen Laufwerk testen.

[SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sig) · [SignPath](https://furros.xyz/code-signing.html)

Die EXE hat ein Testzertifikat von SignPath. Windows kann eine Warnung zum Herausgeber anzeigen. Prüfe vor dem Start die Prüfsumme und die OpenPGP-Signatur.

## Eine bestehende FurrOS-Arch-Installation aktualisieren

Sichere deine Daten, starte das reguläre System und [prüfe die Signatur](INSTALL.md). Das Skript ist nur für Arch geeignet.

[FurrOS-Migrate-to-4.7.sh](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh) · [SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sig)

~~~bash
sudo bash ./FurrOS-Migrate-to-4.7.sh --check
~~~

Wenn die Prüfung erfolgreich ist, wiederhole den Befehl ohne `--check`. Bereits installierte Kernel bleiben erhalten. Für reguläre Updates unter 4.7 verwende `furros-update`.

---

Die ursprüngliche Installationsoption für Zapret2 und TG WS Proxy stammt von [@lastzwein](https://github.com/lastzwein) ([PR Nr. 46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Für unseren [lokalen Build von linux-cachyos](kernel/linux-cachyos/) verwenden wir den Kernel, die Konfiguration und das PKGBUILD von [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Illustrationen von FurrOS](https://furros.ru/artists.html?lang=en) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
