<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta 4.6

[Русский](README.md) · [English](README.en.md) · [Deutsch](README.de.md) · **Polski** · [Español](README.es.md)

</div>

FurrOS to dystrybucja Linuksa dla komputerów x86_64. Uruchom sesję Live, sprawdź sprzęt i wybierz środowisko graficzne w instalatorze.

**Aktualne wydanie: FurrOS 1.0 Beta 4.6.** Numer 4.6 oznacza wydanie w serii beta FurrOS 1.0, a nie osobną główną wersję o nazwie FurrOS 4.6. RC4 trafiło do stabilnego kanału beta i zostało oznaczone jako Latest. FurrOS 1.0 pozostaje w fazie beta. Jeśli korzystasz już z RC4, nie musisz ponownie instalować systemu.

**[Nowości w FurrOS 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4)** · [Wyniki testów](docs/4.6-checks.md)

## Pobieranie

| Kanał | Warianty | Dostęp do internetu |
| --- | --- | --- |
| [Aktualne · 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4) | Ubuntu 26.04 LTS na początek lub Arch Linux dla osób, które wolą aktualizacje ciągłe | Ubuntu i Arch Offline pozwalają zainstalować Xfce bez sieci. Arch Lite i dodatkowe pakiety z sieci wymagają internetu |
| [Poprzednie · 1.0 Beta 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Offline lub mniejszy Arch Lite | Offline zawiera Xfce i Firefoksa. Lite pobiera pakiety podczas instalacji |

[Stan serwerów](https://status.furros.ru/) · [Budowanie ze źródeł](BUILD.md)

## Instalacja z poziomu Windows

1. Pobierz [FurrOS Downloader dla Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.6-rc4/FurrOS-Downloader-4.3.2.1-4.6.exe). Wybierz aktualne wydanie 1.0 Beta 4.6, podstawę Ubuntu lub Arch i katalog docelowy.
2. Poczekaj na sprawdzenie sumy SHA-256. Zapisz obraz na pamięci USB albo uruchom sesję Live z dysku wewnętrznego na zgodnym komputerze z UEFI. Ta druga opcja jest eksperymentalna.
3. Przed zmianą partycji wykonaj kopię zapasową. Aby zachować Windows, wybierz nieprzydzielone miejsce albo zmniejsz obsługiwaną partycję NTFS. Przed zatwierdzeniem sprawdź nowy układ dysku.

Podany plik EXE dla FurrOS 1.0 Beta 4.6 jest podpisany certyfikatem testowym SignPath. Windows może wyświetlić ostrzeżenie o wydawcy. Sumy kontrolne i podpisy znajdziesz na stronie wydania. Do [testów instalacji obok Windows](docs/windows-live-qa.md) użyto wirtualnych dysków NTFS. Osobnego sprawdzenia wymagają komputer z zainstalowanym Windows, BitLocker i ponowne uruchomienie Windows. [Zasady podpisywania kodu](https://furros.xyz/code-signing.html).

## Nowości w FurrOS 1.0 Beta 4.6

Obie wersje Live uruchamiają Xfce i ten sam instalator napisany w języku Rust. Dodano obsługę języka niemieckiego. W centrum sterowania możesz zaktualizować system, sprawdzić sterowniki i zainstalować inne środowisko graficzne. Zapisz pracę, wyloguj się i wybierz nową sesję na ekranie logowania. Ubuntu pozwala doinstalować COSMIC i Niri. Deepin DDE jest dostępne w wydaniu Arch.

## Aktualizacja

Polecenie `furros-update` korzysta ze skonfigurowanych repozytoriów. Jeśli są przypisane do konkretnego wydania, wersja systemu może się nie zmienić. Zobacz instrukcje [przejścia na 1.0 Beta 4.6](docs/4.6.md#обновление), [starszych wersji](tools/migration/README.md) i [migracji do R4b](tools/migration/R4.md). Zmiana podstawy systemu między Arch i Ubuntu wymaga nowej instalacji z obrazu ISO.

Pierwszą wersję instalacji Zapret2 i TG WS Proxy przygotował [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

W [lokalnej kompilacji linux-cachyos](kernel/linux-cachyos/) używamy jądra, konfiguracji i pliku PKGBUILD projektu [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Artyści FurrOS](https://furros.ru/artists.html?lang=pl) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
