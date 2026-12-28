# Пакеты FurrOS из staged airootfs

В 4.7 для Arch сборщик распределяет файлы по двенадцати пакетам. Каждый путь из `files.list` должен иметь ровно одного владельца. Список владельцев, зависимостей и версий задают файлы `packages/staged/<имя>.json`. Номер пакета меняют через `pkgver` или `pkgrel`. Переменная `SOURCE_DATE_EPOCH` задаёт только время сборки.

| Пакет | Содержимое |
| --- | --- |
| `furros-core` | Версия системы, общие настройки и служебные файлы. |
| `furros-update` | Консольное обновление, проверка ключей и загрузки, журнал. Графический сеанс не нужен. |
| `furros-control-center` | Центр управления, Лапа, FurrFX, ярлыки и запуск трея. |
| `furros-desktop` | Метапакет стандартного рабочего стола без собственных файлов. |
| `furros-branding` | Оформление системы и зависимости для перехода с 4.6. |
| `furros-academy` | Школа Лапы, приветствие и помощник SSH. |
| `furros-drivers` | Установка драйверов и проверка модулей ядра. |
| `furros-report` | Сбор диагностических отчётов. |
| `furros-staya` | Сведения о тех, кто поддерживает FurrOS. |
| `furros-wallpapers` | Обои, превью и управление воспроизведением в сеансе. |
| `furros-keyring` | Открытый сертификат подписи пакетов и списки доверия. |
| `furros-mirrorlist` | Адреса репозитория. |

В Arch пакет `furros-core` устанавливает настройки журнала и контроля памяти из `packages/core/usr/lib/systemd/`. При чистой установке и обновлении действуют одни и те же файлы. Локальные настройки хранятся в `/etc/systemd/`. Файлы с более поздним номером, включая старые `80-furros*.conf`, могут изменять значения по умолчанию. Проверьте результат после перезагрузки.

```sh
systemd-analyze cat-config systemd/journald.conf
systemctl show "user@$(id -u).service" -p ManagedOOMMemoryPressure -p ManagedOOMMemoryPressureLimit
systemctl --user show app.slice -p ManagedOOMMemoryPressure -p ManagedOOMMemoryPressureLimit
systemctl --user show session.slice -p ManagedOOMPreference
oomctl --no-pager
```

Оба менеджера задают одинаковый порог давления памяти для корневой группы пользователя из-за [systemd #43174](https://github.com/systemd/systemd/issues/43174). Приложения дополнительно наблюдаются через `app.slice`. Значение `avoid` [снижает приоритет группы при выборе жертвы](https://www.freedesktop.org/software/systemd/man/latest/systemd.resource-control.html) и не наследуется дочерними группами. [Лимиты журнала](https://www.freedesktop.org/software/systemd/man/latest/journald.conf.html) ограничивают дальнейшее использование места без обещания немедленно освободить диск.

Проверьте версии командой `python3 tools/staged_packages.py --list`. При переходе с 4.6 обновляйте все пакеты одной транзакцией. Старая версия `furros-branding` владеет файлами, которые в 4.7 переходят другим пакетам. Не применяйте глобальный `--overwrite`. Перед откатом убедитесь, что вместе с корнем будут восстановлены база pacman, ядра, initramfs и меню загрузки. Отдельно сохраните пользовательские данные и содержимое ESP.

Версия FurrBoot задаётся в `bootloader/furros/PKGBUILD`. Архивы NVIDIA, проигрыватели обоев и Deepin KWin собираются отдельно.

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
