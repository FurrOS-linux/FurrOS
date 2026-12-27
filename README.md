<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta 4.6

**Русский** · [English](README.en.md) · [Deutsch](README.de.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS — дистрибутив Linux для ПК x86_64. Запустите систему в режиме Live, проверьте оборудование и выберите рабочий стол в установщике.

**Актуальное издание — FurrOS 1.0 Beta 4.6.** Число 4.6 обозначает номер выпуска в бета-ветке FurrOS 1.0, а не отдельная основная версия «FurrOS 4.6». Сборки RC4 приняты в стабильный канал этой бета-ветки и опубликованы как Latest. Это не означает выпуск финальной FurrOS 1.0: проект продолжает бета-тестирование. Если RC4 уже установлена, не переустанавливайте систему.

**[Что нового в FurrOS 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4)** · [Результаты тестов](docs/4.6-checks.md)

## Скачать FurrOS

| Канал | Что выбрать | Когда нужен интернет |
| --- | --- | --- |
| [Актуальный · 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4) | Ubuntu 26.04 LTS для первого знакомства или Arch Linux для тех, кому нужны свежие пакеты | Ubuntu и Arch Offline устанавливают Xfce без сети. Для Lite и дополнительных сетевых пакетов нужен интернет |
| [Предыдущий · 1.0 Beta 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Offline для установки с флешки или Arch Lite для небольшой загрузки | Offline устанавливает Xfce и Firefox из образа. Lite скачивает системные пакеты |

[Состояние зеркал](https://status.furros.ru/) · [Сборка из исходников](BUILD.md)

## Установка из Windows

1. Скачайте [FurrOS Downloader для Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.6-rc4/FurrOS-Downloader-4.3.2.1-4.6.exe). Выберите актуальный выпуск 1.0 Beta 4.6, основу системы (Ubuntu или Arch) и папку для ISO.
2. Дождитесь проверки SHA-256. Запишите образ на флешку или на совместимом ПК с UEFI запустите Live с внутреннего диска. Запуск без флешки пока экспериментальный.
3. Сохраните важные файлы отдельно. В Live выберите диск и сравните разметку до и после установки. Для установки рядом с Windows выберите свободную область или допустимое сжатие NTFS. Стирать весь диск для этого не нужно.

Указанный EXE для FurrOS 1.0 Beta 4.6 подписан тестовым сертификатом SignPath. Windows может предупредить о недоверенном издателе. Контрольные суммы и подписи доступны на странице выпуска. Установку рядом с Windows проверяли на [виртуальном диске с NTFS](docs/windows-live-qa.md). Работающая Windows, BitLocker и возврат в Windows требуют отдельной проверки. [Политика подписи кода](https://furros.xyz/code-signing.html).

## Что нового в FurrOS 1.0 Beta 4.6

- Обе основы загружаются в Xfce и запускают один установщик на Rust. Подсказки объясняют, когда можно продолжить без сети и почему раздел недоступен. Добавлен немецкий язык.
- В центре управления можно обновить систему, проверить драйверы и установить другой рабочий стол. Сохраните работу, выйдите из сеанса и выберите новое окружение на экране входа. Для дополнительных пакетов нужен интернет. COSMIC и Niri на Ubuntu подключаются по выбору пользователя. Deepin DDE доступен в редакции Arch.
- При запуске Live с внутреннего диска перед разметкой проверяется, что раздел с ISO освобождён. Если предыдущая установка прервалась, проверьте состояние разделов перед повторной попыткой.

## Обновление установленной системы

Если у вас установлена RC4, переустановка не требуется: запустите `furros-update` для обычного обновления. Для перехода со старых бета-выпусков воспользуйтесь инструкцией миграции. Закреплённый репозиторий может оставить текущую версию. Переход на другой выпуск зависит от версии и настроек источников.

[Переход на 1.0 Beta 4.6](docs/4.6.md#обновление) · [Старые версии и восстановление](tools/migration/README.md) · [Переход на R4b](tools/migration/R4.md)

Для смены основы между Arch и Ubuntu используйте новую установку из ISO.

Установку Zapret2 и TG WS Proxy добавил [@lastzwein](https://github.com/lastzwein) в [PR №46](https://github.com/FurrOS-linux/FurrOS/pull/46).

Для [локальной сборки linux-cachyos](kernel/linux-cachyos/) мы используем ядро, конфигурацию и PKGBUILD проекта [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Художники FurrOS](https://furros.ru/artists.html?lang=ru) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
