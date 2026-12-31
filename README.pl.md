<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0-beta5

[Русский](README.md) · [English](README.en.md) · [Deutsch](README.de.md) · **Polski** · [Español](README.es.md)

</div>

FurrOS to dystrybucja Linuksa dla komputerów x86_64. Uruchom sesję Live, sprawdź sprzęt i wybierz środowisko graficzne w instalatorze.

**OTWARTE TESTY BETA** · [Zmiany i testowanie instalacji (po rosyjsku)](docs/1.0-beta5.md)

W tej gałęzi przygotowujemy 1.0-beta5. Poniższe odnośniki prowadzą do opublikowanej wersji 4.7.

**Stabilne wydanie z serii beta FurrOS 1.0** · [Nowości w 4.7](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) · [Instalacja i weryfikacja podpisu](INSTALL.md)

## Pobierz FurrOS 1.0 Beta 4.7

[furros.xyz](https://furros.xyz/download.html?lang=pl) · [furros.ru](https://furros.ru/download.html?lang=pl) · [furros.online](https://furros.online/download.html?lang=pl) · [status.furros.ru](https://status.furros.ru/)

- **[Arch Lite](https://furros.xyz/download.html?lang=pl)** — wybierz środowisko i aplikacje podczas instalacji przez internet. Przygotuj pendrive o pojemności co najmniej 4 GB.
- **[Arch Offline](https://furros.xyz/download.html?lang=pl)** — zainstaluj Xfce i Firefoksa bez dostępu do internetu. Przygotuj pendrive o pojemności co najmniej 8 GB.

Nowa instalacja zawiera jądra Linux, Zen, LTS i CachyOS. Podczas instalacji wybierz domyślne jądro. Pozostałe będą dostępne w menu rozruchowym.

### [FurrOS Downloader · Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe)

Wybierz obraz i katalog docelowy. Po sprawdzeniu sumy SHA-256 zapisz obraz ISO na pendrivie. Na zgodnych komputerach z UEFI możesz też wypróbować rozruch Live z dysku wewnętrznego.

[SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sig) · [SignPath](https://furros.xyz/code-signing.html)

Plik EXE ma certyfikat testowy SignPath. Windows może wyświetlić ostrzeżenie o niezaufanym wydawcy. Przed uruchomieniem sprawdź sumę kontrolną oraz podpis OpenPGP.

## Aktualizacja zainstalowanego systemu FurrOS Arch

Wykonaj kopię zapasową, uruchom system w zwykłym trybie i [sprawdź podpis skryptu](INSTALL.md). Migracja jest przeznaczona wyłącznie dla systemów opartych na Arch.

[FurrOS-Migrate-to-4.7.sh](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh) · [SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sig)

~~~bash
sudo bash ./FurrOS-Migrate-to-4.7.sh --check
~~~

Po pomyślnej weryfikacji powtórz polecenie bez `--check`. Zainstalowane jądra pozostaną dostępne. Do bieżących aktualizacji w wersji 4.7 używaj `furros-update`.

---

Pierwszą wersję instalacji Zapret2 i TG WS Proxy przygotował [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

W [lokalnej kompilacji linux-cachyos](kernel/linux-cachyos/) używamy jądra, konfiguracji i pliku PKGBUILD projektu [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Artyści FurrOS](https://furros.ru/artists.html?lang=pl) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
