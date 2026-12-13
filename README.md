<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta 4.3.2

**Русский** · [English](README.en.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

Дистрибутив на базе Arch Linux со штатным ядром Arch. Live-образ запускается с Xfce, а рабочий стол установленной системы выбирается в установщике.

**Пререлиз · x86_64 · UEFI и Legacy BIOS**

## Выберите образ

| ISO | Интернет при установке | Что установится |
| --- | --- | --- |
| [**Lite ISO**](https://furros.xyz/downloads/releases/v1.0-beta.4.3.2/furros-1.0-beta.4.3.2-x86_64.iso?rev=432-keys) · [SHA-256](https://furros.xyz/downloads/releases/v1.0-beta.4.3.2/furros-1.0-beta.4.3.2-x86_64.iso.sha256?rev=432-keys) | Нужен | Пакеты загружаются с зеркал Arch Linux. Рабочий стол выбираете вы. |
| [**Offline ISO**](https://furros.xyz/downloads/releases/v1.0-beta.4.3.2/furros-offline-1.0-beta.4.3.2-x86_64.iso?rev=432-keys) · [SHA-256](https://furros.xyz/downloads/releases/v1.0-beta.4.3.2/furros-offline-1.0-beta.4.3.2-x86_64.iso.sha256?rev=432-keys) | Необязателен | Xfce, Firefox и стандартное ядро Arch уже на флешке. |

[Windows-загрузчик (.exe)](https://furros.xyz/downloads/releases/v1.0-beta.4.3.2/FurrOS-Downloader-1.0-beta.4.3.2.exe) · [Все файлы, подписи и инструкция по переходу](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2)

## Что нового в 4.3.2

- **Программы из Live.** Если интернет есть, выберите офис, мессенджеры и другие приложения на шаге «Программы». Установщик поставит их до перезагрузки. Без сети выберите Offline и оставьте дополнения пустыми.
- **Zapret2 и TG WS Proxy** доступны по выбору. Для сборки из AUR нужна сеть. Zapret2 запускается при загрузке, TG WS Proxy открывается из меню приложений.
- **FurrBoot** ищет Windows Boot Manager на UEFI-разделах всех доступных дисков. Если загрузчик один, Windows запускается сразу. Если их несколько, можно выбрать диск.
- **Школа Лапы** и страница художников открываются с флешки без интернета.

Идею и первую реализацию установки Zapret2 и TG WS Proxy предложил [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

## Обновление с предыдущих версий

Для FurrOS 4.2 и более ранних версий начните с проверки совместимости в [инструкции мигратора](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2). При переходе со старого FurrBoot может потребоваться перезагрузка через UEFI.

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Художники FurrOS](https://furros.ru/artists.html?lang=ru) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
