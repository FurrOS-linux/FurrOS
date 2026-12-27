<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta 4.6

[Русский](README.md) · [English](README.en.md) · **Deutsch** · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS ist eine Linux-Distribution für x86_64-PCs. In der Live-Sitzung kannst du deine Hardware testen und im Installationsprogramm die gewünschte Desktop-Umgebung auswählen.

**Aktuelle Version: FurrOS 1.0 Beta 4.6.** Die Zahl 4.6 bezeichnet eine Ausgabe innerhalb der Betareihe von FurrOS 1.0, keine eigenständige Hauptversion namens FurrOS 4.6. RC4 wurde in den stabilen Beta-Kanal übernommen und als Latest veröffentlicht. FurrOS 1.0 befindet sich weiterhin in der Betaphase. Wer RC4 bereits nutzt, muss nicht neu installieren.

**[Neu in FurrOS 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4)** · [Testergebnisse](docs/4.6-checks.md)

## Downloads

| Kanal | Varianten | Internetzugang |
| --- | --- | --- |
| [Aktuell · 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4) | Ubuntu 26.04 LTS für den Einstieg oder Arch Linux für alle, die laufend neue Paketversionen möchten | Mit Ubuntu und Arch Offline lässt sich Xfce ohne Netzwerk installieren. Arch Lite und zusätzliche Onlinepakete benötigen Internet |
| [Vorherige Version · 1.0 Beta 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Offline oder das kleinere Arch Lite | Offline enthält Xfce und Firefox. Lite lädt die Pakete während der Installation herunter |

[Status der Spiegelserver](https://status.furros.ru/) · [Aus dem Quellcode bauen](BUILD.md)

## Installation unter Windows

1. Lade den [FurrOS Downloader für Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.6-rc4/FurrOS-Downloader-4.3.2.1-4.6.exe) herunter und wähle die aktuelle Version 1.0 Beta 4.6, die Basis Ubuntu oder Arch und den Speicherort aus.
2. Warte, bis die SHA-256-Prüfung abgeschlossen ist. Schreibe das Abbild auf einen USB-Stick oder starte die Live-Sitzung auf einem kompatiblen UEFI-PC direkt vom internen Laufwerk. Diese Funktion ist noch experimentell.
3. Sichere deine Daten vor der Partitionierung. Wenn du Windows behalten möchtest, nutze nicht zugeordneten Speicherplatz oder verkleinere eine geeignete NTFS-Partition. Prüfe die geplante Aufteilung, bevor du sie bestätigst.

Die verlinkte EXE für FurrOS 1.0 Beta 4.6 ist mit einem Testzertifikat von SignPath signiert. Windows kann eine Warnung zum Herausgeber anzeigen. Prüfsummen und Signaturen findest du auf der Release-Seite. Für die [Installation neben Windows](docs/windows-live-qa.md) wurden virtuelle NTFS-Datenträger verwendet. Die Tests mit installiertem Windows, BitLocker und dem erneuten Start von Windows stehen noch aus. [Richtlinie zur Codesignatur](https://furros.xyz/code-signing.html).

## Neu in FurrOS 1.0 Beta 4.6

Beide Live-Systeme starten Xfce und dasselbe in Rust geschriebene Installationsprogramm, jetzt auch auf Deutsch. Im FurrOS-Kontrollzentrum kannst du das System aktualisieren, Treiber prüfen und weitere Desktop-Umgebungen installieren. Speichere deine Arbeit, melde dich ab und wähle die neue Sitzung auf dem Anmeldebildschirm. Unter Ubuntu stehen COSMIC und Niri zur Auswahl, unter Arch auch Deepin DDE.

## Aktualisierungen

Mit `furros-update` aktualisierst du das System über die eingerichteten Paketquellen. Versionsgebundene Quellen können einen Versionswechsel verhindern. Hinweise findest du unter [Umstieg auf 1.0 Beta 4.6](docs/4.6.md#обновление), [ältere Versionen](tools/migration/README.md) und [Umstieg auf R4b](tools/migration/R4.md). Der Wechsel zwischen Arch und Ubuntu erfordert eine Neuinstallation vom ISO-Abbild.

Die ursprüngliche Installationsoption für Zapret2 und TG WS Proxy stammt von [@lastzwein](https://github.com/lastzwein) ([PR Nr. 46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Für unseren [lokalen Build von linux-cachyos](kernel/linux-cachyos/) verwenden wir den Kernel, die Konfiguration und das PKGBUILD von [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Illustrationen von FurrOS](https://furros.ru/artists.html?lang=en) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
