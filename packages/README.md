# Пакеты FurrOS из staged airootfs

У семи пакетов проекта свои `pkgver` и `pkgrel` в `packages/staged/<имя>.json`. Начальная версия каждого пакета `1.0.r202612150306-2` следует за пакетами `1.0.r202612150306-1` из RC2. Изменение одного пакета требует поднять версию только в его файле. `SOURCE_DATE_EPOCH` задаёт время сборки и не меняет номер пакета.

| Пакет | Содержимое |
| --- | --- |
| `furros-branding` | Оформление системы, обновлятор, переводы, службы и другие общие файлы. |
| `furros-academy` | Школа Лапы, приветствие, помощник SSH и сведения о системе. |
| `furros-drivers` | Обнаружение и установка драйверов. |
| `furros-staya` | Сведения о тех, кто поддерживает FurrOS. |
| `furros-wallpapers` | Обои и приложение для настройки оформления. |
| `furros-keyring` | Открытый сертификат подписи пакетов и списки доверия. |
| `furros-mirrorlist` | Адреса репозитория. |

FurrBoot сохраняет версию в `bootloader/furros/PKGBUILD`. Архивы NVIDIA, проигрыватели обоев и Deepin KWin собираются собственными процедурами. Список `python3 tools/staged_packages.py --list` выводит версии семи пакетов staged airootfs.

## Подготовка airootfs

В Arch с установленными `archiso`, `base-devel`, `gettext`, `python` и `git` подготовьте входы тем же способом, что для ISO. Передайте те же обои, зеркала видеоматериалов и версию Live, если они заданы для выпуска. Сборка пакетов зависит от этих ресурсов.

~~~bash
export FURROS_STAGE_PACKAGES=1
export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
sudo --preserve-env=FURROS_STAGE_PACKAGES,SOURCE_DATE_EPOCH,FURROS_ISO_EDITION,FURROS_ARCH_SNAPSHOT,FURROS_WALLPAPERS_DIR,FURROS_WALLPAPER_MIRRORS,FURROS_BUILD_VERSION \
  bash tools/build.sh "$PWD" "$PWD/out-package-stage"
python3 tools/staged_packages.py --validate out-package-stage/airootfs
~~~

Результат находится в `out-package-stage/airootfs`. Этот режим выполняет подготовку профиля, компилирует переводы и записывает `usr/share/furros/files.list`. Режим не запускает сборку Rust-установщика, `mkarchiso` или подпись. Перед обычной сборкой ISO уберите `FURROS_STAGE_PACKAGES` из окружения.

## Один пакет

Запускайте от обычного пользователя, которому доступны чтение staged airootfs и запись в родительский каталог результата.

~~~bash
bash tools/build_repo.sh --package furros-branding out-package-stage/airootfs out-branding
~~~

Сборщик проверит весь `files.list`, в том числе повторяющиеся и вложенные корни копирования. Затем он соберёт только выбранный пакет. `out-branding` должен быть новым каталогом. Архив остаётся неподписанным, индексы репозитория не создаются.

Для `furros-mirrorlist` задайте `FURROS_REPO_URL` и при необходимости `FURROS_REPO_MIRRORS`. Локальный вариант без зеркал требует явного `FURROS_REPO_OFFLINE=1`. Для `furros-keyring` передайте путь к открытому сертификату последним аргументом и задайте `FURROS_REPO_SIGNER` с независимо сверенным отпечатком. Для `furrboot` передайте `FURROS_FURRBOOT_EFI` с путём к проверенному EFI-файлу. Остальные пакеты из таблицы собираются без сертификатов, зеркал или EFI.

## Выпуск обновлённого пакета

Перед подписью сравните новую подборку с последним опубликованным репозиторием. Можно проверить каталог с одним новым архивом или полный набор.

~~~bash
python3 tools/staged_packages.py --verify-revisions /path/to/previous-repo out-branding
~~~

Проверка использует `pacman -Qp` и `vercmp`. Понижение версии завершится ошибкой. Пакет той же версии можно перенести из старого репозитория байт в байт. Если для той же версии собран архив с другими байтами, увеличьте `pkgrel` или `pkgver`. Для автоматической проверки при сборке передайте `FURROS_PREVIOUS_REPO_DIR` через окружение. При передаче под `sudo` добавьте переменную в `--preserve-env`.

Полную подписанную сборку запускайте по [инструкции выпуска](../BUILD.md#подписи-выпуска). При переносе неизменившихся архивов храните и их исходные подписи. Новый архив и пересозданные индексы подписываются штатным ключом пакетов.
