<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta

**Русский** · [English](README.en.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS — дистрибутив Linux для x86_64. Рабочий стол установленной системы выбирается в установщике.

## Скачать FurrOS

| Канал | Образы | Установка без сети |
| --- | --- | --- |
| [Стабильный · 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Linux Lite и Offline | Arch Offline устанавливает Xfce и Firefox из образа. Для Lite требуется интернет. |
| [Preview · 4.5](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.5) | Ubuntu 26.04 LTS, Arch Lite и Arch Offline | Ubuntu и Arch Offline устанавливают Xfce из образа. Для Arch Lite и дополнительных сетевых пакетов требуется интернет. |

В 4.5 обе основы используют общий установщик на Rust. В Ubuntu доступны COSMIC и Niri. Deepin DDE доступен в редакции Arch.

[Состояние зеркал](https://status.furros.ru/) обновляется каждые пять минут. Если сервер отдаёт только полный образ, для докачки выберите другое зеркало или используйте Windows-загрузчик.

## Установка из Windows

Скачайте [Windows-загрузчик (.exe)](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.3.2.1-r4/FurrOS-Downloader-4.3.2.1-4.5.exe) и выберите стабильный канал или Preview. В Preview по умолчанию предлагается Ubuntu LTS. Загрузчик собирает выбранный ISO из частей и проверяет SHA-256. После загрузки можно записать флешку или на совместимом ПК запустить Live с внутреннего диска. Для запуска с диска требуется UEFI, и этот режим пока экспериментальный.

EXE 4.5 подписан тестовым сертификатом SignPath. Windows может предупредить о недоверенном издателе. SHA-256 и подписи опубликованы в описании выпуска.

Перед изменением разделов сохраните важные файлы отдельно. Установку рядом с Windows проверяли на виртуальных дисках с тестовым NTFS. Действующая Windows, BitLocker и возврат в Windows в эти проверки не входили.

### Что меняется в исходниках 4.5

В режиме установки рядом с Windows выберите свободную область и задайте размер FurrOS числом или перетаскиванием границы. Сравните схемы до и после установки. Если запись на диск прервалась, проверьте разделы перед новой попыткой. Завершить установку без повторной записи можно только после успешной проверки системы и размонтирования.

В центре управления можно установить другое окружение. Сохраните работу, выйдите из сеанса и выберите новое окружение на экране входа. Для установки дополнительных пакетов нужен интернет.

Версию доступных для скачивания образов смотрите в описании выпуска. [Порядок проверки и публикации Preview](docs/preview-release.md).

## Обновление установленной системы

С FurrOS 4.3 и 4.3.2 можно [обновить семь базовых пакетов Arch до R4b](tools/migration/R4.md). На 4.2 команда `furros-update` использует закреплённый репозиторий. Для 4.2 и более ранних установок сначала [проверьте совместимость и завершите переход на 4.3](tools/migration/README.md), затем перезагрузитесь и запустите мигратор R4b. Переход на Ubuntu 26.04 LTS выполняется установкой из образа 4.5.

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Художники FurrOS](https://furros.ru/artists.html?lang=ru) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
