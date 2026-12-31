<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0-beta5

**Русский** · [English](README.en.md) · [Deutsch](README.de.md) · [Polski](README.pl.md) · [Español](README.es.md)

</div>

FurrOS — дистрибутив Linux для ПК x86_64. Запустите систему в режиме Live, проверьте оборудование и выберите рабочий стол в установщике.

**ОТКРЫТЫЙ БЕТА-ТЕСТ** · [Что изменилось и как проверить установку](docs/1.0-beta5.md)

В этой ветке готовим 1.0-beta5. Ссылки ниже ведут к опубликованной 4.7.

**Стабильный выпуск бета-ветки FurrOS 1.0** · [Изменения в 4.7](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) · [Установка и проверка подписи](INSTALL.md)

## Скачать FurrOS 1.0 Beta 4.7

[furros.xyz](https://furros.xyz/download.html?lang=ru) · [furros.ru](https://furros.ru/download.html?lang=ru) · [furros.online](https://furros.online/download.html?lang=ru) · [status.furros.ru](https://status.furros.ru/)

- **[Arch Lite](https://furros.xyz/download.html?lang=ru)** — установка по сети с выбором рабочего стола и приложений. Нужна флешка от 4 ГБ.
- **[Arch Offline](https://furros.xyz/download.html?lang=ru)** — установка Xfce и Firefox без подключения к сети. Нужна флешка от 8 ГБ.

При новой установке доступны четыре ядра. Выберите Linux, Zen, LTS или CachyOS для обычной загрузки. Остальные можно запустить из меню загрузчика.

### [FurrOS Downloader · Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe)

Выберите образ и папку для сохранения. Дождитесь проверки SHA-256, затем запишите ISO на флешку. На совместимых компьютерах с UEFI можно попробовать экспериментальный запуск Live с внутреннего диска.

[SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sig) · [SignPath](https://furros.xyz/code-signing.html)

У EXE тестовый сертификат SignPath. Windows может предупредить о недоверенном издателе. Перед запуском сверьте сумму и подпись OpenPGP.

## Если FurrOS Arch уже установлена

Сохраните резервную копию. Загрузитесь в обычную систему и проверьте подпись скрипта по [инструкции](docs/4.7.md). Для Ubuntu этот переход не подходит.

[FurrOS-Migrate-to-4.7.sh](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh) · [SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sig)

~~~bash
sudo bash ./FurrOS-Migrate-to-4.7.sh --check
~~~

Если проверка прошла, повторите команду без `--check`. Обновление сохраняет установленные ядра. В 4.7 штатные обновления выполняет `furros-update`.

---

Установку Zapret2 и TG WS Proxy добавил [@lastzwein](https://github.com/lastzwein) в [PR №46](https://github.com/FurrOS-linux/FurrOS/pull/46).

Для [локальной сборки linux-cachyos](kernel/linux-cachyos/) мы используем ядро, конфигурацию и PKGBUILD проекта [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Художники FurrOS](https://furros.ru/artists.html?lang=ru) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)
