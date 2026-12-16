# Сборка FurrOS из исходников

[Отдельная сборка установщика, загрузчика для Windows и пакетов](docs/component-releases.md)

На Arch Linux x86‑64 понадобятся `archiso`, `python`, `gettext` и `git`. Запускайте сборку из доверенного checkout в отдельной сборочной среде. Каталог для ISO должен быть пустым.

```bash
sudo pacman -Syu --needed archiso python gettext git rust python-fonttools
sudo bash tools/build.sh "$PWD" "$PWD/out"
```

По умолчанию собирается облегчённый ISO. Для образа с пакетами Xfce и Firefox, который устанавливается без интернета, запустите `sudo env FURROS_ISO_EDITION=offline bash tools/build.sh "$PWD" "$PWD/out-offline"`. В имени этого ISO будет префикс `furros-offline-`.

### Экспериментальный установщик 4.3.2.1

В Live устанавливаются два бинарника Rust в `/usr/lib/furros/installer`. Интерфейс `furros-installer` использует eframe и X11. Исполнитель `furros-installer-backend` проверяет план и пакеты, готовит диски, запускает pacstrap и настраивает систему. Для запуска установщика Python не требуется. Готовые ресурсы лежат в `src/installer/ui/resources`. Интерфейс и бэкенд читают один файл `src/installer/ui/resources/catalog.json` при компиляции. Переводы редактируйте в нём. Статические шрифты лежат рядом. Условия в каталоге и в `profile/airootfs/usr/share/furros/TERMS.md` проверяются командой `cargo test --locked --manifest-path src/installer/ui/Cargo.toml --test resources`. Входная точка `/usr/local/bin/furros-installer` использует тот же бинарник Rust, что и графический мастер.

Для совместимого тестового образа 4.3.2.1 со старыми подписанными пакетами задайте `FURROS_REPOSITORY_VERSION=1.0-beta.4.3.2` вместе с `FURROS_SIGNED_REPO_DIR` и передайте обе переменные через `sudo --preserve-env`. Тестовый Live будет показывать 4.3.2.1, а версия установленной системы и зеркало будут взяты из набора 4.3.2. Для нового подписанного набора оставьте `FURROS_REPOSITORY_VERSION` пустой. Версия репозитория тогда совпадёт с версией ISO.

Для проверки в Linux выполните из корня проекта в окружении с PySide6 и Python 3.11 или новее.

~~~bash
cargo test --locked --manifest-path src/installer/ui/Cargo.toml
cargo test --locked --manifest-path src/installer/rust/Cargo.toml
cargo build --locked --manifest-path src/installer/rust/Cargo.toml
QT_QPA_PLATFORM=offscreen python3 -m unittest discover -s tools
python3 -m unittest discover -s tools/migration
python3 -m unittest discover -s src/downloader/tests
~~~

Для единого EXE под Windows подготовьте в Live R4 шаблон загрузчика командой `python3 tools/build_live_efi.py live.efi`. Перенесите файл в корень рабочей копии на Windows. В PowerShell с Python 3.13 x64 выполните

```powershell
python -m pip install --only-binary=:all: -r src/downloader/requirements-build.txt
./tools/build-preview.ps1 -Output ../preview-dist -LiveEfiTemplate ./live.efi
```

Сборка проверит SHA-256 шаблона и создаст EXE и файл контрольной суммы. [Порядок проверки запуска без флешки](docs/windows-live-qa.md).

Тестовый EXE читает `VERSION` из ветки `main`. Для 1.0-beta.4.3.2.1 используется тег `v1.0-beta.4.3.2.1-r4`. По умолчанию выбран Offline. Чтобы скачать Lite, снимите галочку Offline. Мастер использует только файлы R4a этого тега. Он проверяет размер образа, число частей и встроенную контрольную сумму SHA-256. Для последующих версий 1.0-beta.4.3.2.N загрузчик ожидает обе редакции в предварительном выпуске `v<версия>`. Если выпуск недоступен, загрузчик сообщает об ошибке. У тестовой сборки отдельные настройки и история загрузок.

Для каждого ISO используйте части `<имя>.iso.preview.part1`, `<имя>.iso.preview.part2` и далее. Контрольная сумма и подпись сохраняют имена `<имя>.iso.sha256` и `<имя>.iso.sig`. Не включайте в такой выпуск обычные `.iso` и `.iso.partN`, иначе старый загрузчик может предложить тестовую сборку. Проверить локальный каталог можно командой `python3 tools/release_downloads.py out/preview --preview --keyring ./furros-iso-signing.gpg`. Проверка не публикует файлы.

### Подготовка выпуска

Перед релизом обновите `VERSION`. Сборщик записывает этот номер в образ, и установщик показывает его в боковой панели. Для отдельной сборки номер можно переопределить переменной `FURROS_BUILD_VERSION`.

Подготовка подписанного архива миграции описана в [инструкции мигратора](tools/migration/README.md).

Базовый образ использует зеркала Arch, ресурсы из checkout, systemd‑boot для live UEFI и GRUB для установленной системы. Ключ выпуска и недоступные внешние видео, курсоры и бинарные пакеты для этой сборки не требуются. Кастомное ядро, проприетарный драйвер для старых NVIDIA, FurrBoot и видеообои из прежних сборок требуют отдельных входов. Установщик сообщает о недоступных опциях.

Для видеообоев задайте сборщику `FURROS_WALLPAPERS_DIR` с разрешёнными для распространения парами `anim-*.mp4` и `anim-*.png`. В ISO попадут кадры и манифест с размером и SHA‑256 каждого видео. Для выпуска положите те же MP4 с исходными именами в GitHub Release `v<версия>` и в каталог `/downloads/wallpapers/v<версия>` на зеркалах `furros.xyz`, `furros.online` и `furros.ru`. Другой набор базовых HTTPS-адресов можно задать в `FURROS_WALLPAPER_MIRRORS` через пробел. Установщик скачивает выбранный ролик и при ошибке сохраняет кадр.

Для установки проигрывателей с ISO укажите `FURROS_WALLPAPER_PLAYERS_DIR` при сборке со встроенным подписанным репозиторием. В этом каталоге должны лежать заново собранные пакеты `mpvpaper`, `xwinwrap-git` и `plasma6-wallpapers-smart-video-wallpaper-reborn`. При подготовке пакетов и финального ISO передайте один комплект обоев и один список зеркал.

Комплект NVIDIA 580xx можно собрать на Arch x86_64 обычным пользователем с установленными `base-devel` и `git`:

```bash
bash tools/build_nvidia_580.sh "$PWD/out-nvidia-580"
export FURROS_NVIDIA_580_DIR="$PWD/out-nvidia-580"
```

Скрипт собирает `nvidia-580xx-dkms`, `nvidia-580xx-utils` и `lib32-nvidia-580xx-utils` из закреплённых ревизий AUR. Передайте `FURROS_NVIDIA_580_DIR` при подготовке пакетов и подпишите архивы ключом репозитория. В подписанный набор для Offline включите все три пакета. Для Lite создайте отдельный подписанный индекс без них, а полный набор опубликуйте на зеркалах пакетов. Lite скачивает драйвер с зеркала, а Offline использует встроенные пакеты и зависимости DKMS. Перед публикацией проверьте сборку модуля и загрузку на поддерживаемой карте.

Workflow `Build FurrOS ISO` использует образ Arch по digest и датированный снимок пакетов. Он публикует артефакт проверки с ISO, SHA‑256, списком входных файлов и версиями инструментов. Опция `compare_rebuild` запускает две сборки с одного исходного коммита и сравнивает хеши. Локально дату зеркала можно задать через `FURROS_ARCH_SNAPSHOT=YYYY/MM/DD`. `SOURCE_DATE_EPOCH` берётся из Git или задаётся явно для распакованного архива исходников. Побитовую воспроизводимость подтверждает совпадение двух независимо собранных образов.

### Проверка содержимого ISO

Для проверки потребуются `xorriso`, `squashfs-tools`, `libarchive` с `bsdtar` и `gettext`. Команда сверяет SHA-512 SquashFS и читает файлы внутри образа. Она сравнивает обновлятор, переводы, файлы оформления и службы с checkout. При наличии встроенного подписанного репозитория она проверяет ссылки на выбранные архивы в обоих индексах, сравнивает установленную версию и содержимое пакета оформления с Live. Для FurrBoot проверяются версия пакета, скрипты, хуки и EFI из проверенной сборки, если передан его путь. Рабочий каталог для распаковки задаётся через `TMPDIR`.

```bash
python3 tools/verify_release_payload.py --iso out/furros.iso --version "$(cat VERSION)" \
  --repository signed --against-checkout --require-furrboot \
  --furrboot-efi /path/to/tested/furrboot.efi
```

Для образа из исходников используйте `--repository source` без аргументов FurrBoot. Для тестового ISO со старыми пакетами передайте `--repository-version 1.0-beta.4.3.2`. Отчёт перечислит различия осознанно переиспользованного пакета и Live. Проверка содержимого дополняет проверку подписей репозитория на стадии сборки и проверку отдельной подписи ISO перед выпуском.

Перед публикацией загрузите подписанные пакеты и оба индекса в новый каталог зеркала, например `/repo/1.0-beta.4.3.2.1/x86_64`. Каталог 4.3.2 продолжает обслуживать прежние установки. Повторите команду для нового ISO с `--check-published`. Она проверит совпадение `furros.db` и его подписи на всех настроенных HTTPS-зеркалах с копиями в ISO. Если каталог недоступен, индекс отличается или образ использует старый набор для QA, проверка выпуска завершится ошибкой.

После разделения и подписи ISO сложите части, файлы `.sha256` и `.sig` обеих редакций в отдельный каталог. Запустите `python3 tools/release_downloads.py out/release --keyring ./furros-iso-signing.gpg` с независимо проверенным ключом ISO. Скрипт проверит нумерацию частей, SHA-256 и подпись потока данных каждой редакции, затем выведет таблицу ссылок для описания выпуска. Используется версия из `VERSION`. Перед открытием выпуска сверьте имена и хеши загруженных файлов с локальными.

При отправке тега `v*` workflow автоматически сравнивает две сборки каждой редакции и запускает установку в QEMU. До создания тега запустите тот же workflow для коммита кандидата с параметрами `compare_rebuild` и `smoke`. Дождитесь успеха всех заданий перед публикацией. Отдельно сверьте хеши выпускаемых образов. GitHub Actions проверяет сборки из исходников, которые могут отличаться от файлов со всеми подписанными пакетами.

Lite проверяется с Xfce и KDE, для KDE требуется запуск Plasma в сессии тестового пользователя. Offline устанавливается без сети в UEFI и Legacy BIOS. Два дополнительных прогона Offline используют синтетический диск с EFI и NTFS, со свободным местом и с уменьшением NTFS. Проверяются размер, идентификатор раздела, содержимое двух контрольных файлов и загрузка Linux. Реальную Windows и BitLocker нужно проверять отдельно.

Для испытания миграции из пустого каталога запустите `python3 /path/to/tools/qemu_smoke.py migration /path/to/old.qcow2 --code /path/to/OVMF_CODE.fd --vars /path/to/old-vars.fd --migrator /path/to/verified.sh`. Нужны согласованные диск и NVRAM старой установки FurrBoot до миграции. Запись идёт в отдельный слой qcow2 и копию NVRAM. Сохраните исходный диск до окончания проверки.

Перед подписью релиза соберите Lite и Offline по два раза в чистых сборочных средах. Для всех четырёх сборок используйте один коммит, один digest образа Arch, одну дату снимка пакетов и один `SOURCE_DATE_EPOCH`. Для двух сборок каждой редакции используйте один подписанный набор пакетов и одинаковые дополнительные обои. Lite использует XZ для меньшего размера, Offline использует Zstandard. Сверьте сами ISO и манифесты:

```bash
bash tools/verify-release-builds.sh out/lite out/lite-rebuild out/offline out/offline-rebuild
```

Подписывайте и публикуйте проверенные ISO только после успешной сверки. Вместе с ними публикуйте точный коммит, digest образа Arch, дату снимка и манифесты сборки. Публикуйте контрольные суммы дополнительных входных файлов и указывайте, где их получить для независимой пересборки. Сравнение ISO выполняется до подписи, так как отдельная подпись содержит время её создания.

Проверка разрешения зависимостей наборов установщика запускается на Arch командой `sudo bash tools/check-packages.sh`. Проверка UEFI, BIOS, установки рядом с Windows и полного сценария на медленной сети требует отдельной виртуальной машины. Патчи Deepin из Arch соответствуют тегу `6.0.8-12`, коммиту `04fe41ee406e6b193948c0e8eda6f39d45ec6ffa`. `PKGBUILD` проверяет SHA‑512 всех патчей.

Проверка ABI Deepin принимает путь к собранному пакету. Запуск в сборочной среде Arch выглядит так: `sudo bash tools/check-kwin-abi.sh /path/to/furros-deepin-kwin.pkg.tar.zst`.

## Упаковка загрузчика ISO

Arch-пакет собирается из текущего checkout через `bash tools/build_downloader_pkg.sh`. Артефакты записываются в `build-dl/out`, либо в каталог из `FURROS_DOWNLOADER_OUTPUT`. При запуске от root скрипт передаёт сборку пользователю `FURROS_BUILD_USER` (по умолчанию `builder`).

Для AppImage задайте `FURROS_APPIMAGE_CHROOT` с путём к подготовленному Ubuntu 22.04 chroot, `APPIMAGETOOL_PATH` и независимо проверенный `APPIMAGETOOL_SHA256`. Загрузчик и его виртуальное окружение внутри chroot ожидаются в `/root/dl` и `/root/venv`.

## Подписи выпуска

Версии пакетов, подготовка airootfs без ISO и пересборка одного пакета описаны в [инструкции по пакетам](packages/README.md). Для проверки нового набора относительно предыдущего используйте `FURROS_PREVIOUS_REPO_DIR` или `tools/staged_packages.py --verify-revisions`.

### Сборка с ключами на Windows

Arch собирает пакеты, индексы и ISO. Windows подписывает готовые файлы GnuPG. Для варианта ниже на Arch нужен только открытый сертификат подписи пакетов. Оба отпечатка изначально сверяются по доверенному каналу.

1. Подготовьте пакеты на Arch из проверенного checkout. Укажите полный отпечаток ключа пакетов в `FURROS_REPO_SIGNER`, путь к его открытому сертификату в `FURROS_REPO_PUBLIC_KEY` и опубликованный HTTPS-адрес будущего репозитория в `FURROS_REPO_URL`. Сохраните параметры снимка Arch и ресурсы, чтобы использовать их при сборке ISO.

   ```bash
   sudo --preserve-env=FURROS_REPO_SIGNER,FURROS_REPO_PUBLIC_KEY,FURROS_REPO_URL,FURROS_BUILD_USER,FURROS_ARCH_SNAPSHOT,SOURCE_DATE_EPOCH,FURROS_WALLPAPERS_DIR,FURROS_WALLPAPER_PLAYERS_DIR,FURROS_NVIDIA_580_DIR \
     bash tools/build.sh "$PWD" "$PWD/out-repo"
   ```

   Чтобы включить FurrBoot, соберите EFI из того же checkout. Для сборки нужны Rust и установленный target `x86_64-unknown-uefi`.

   ```bash
   cargo build --locked --release --target x86_64-unknown-uefi \
     --manifest-path bootloader/furrboot/Cargo.toml --target-dir "$PWD/work/furrboot-build"
   export FURROS_FURRBOOT_EFI="$PWD/work/furrboot-build/x86_64-unknown-uefi/release/furrboot.efi"
   ```

   Если EFI собирался на другой машине, перенесите файл на Arch и укажите его абсолютный путь. Добавьте `FURROS_FURRBOOT_EFI` в `--preserve-env` команды первого шага. Сборщик положит неподписанный пакет `furrboot` рядом с остальными пакетами. Для данной версии задайте в `FURROS_REPO_URL` полный HTTPS-адрес её будущего каталога пакетов. После подписи и создания индексов уберите `FURROS_FURRBOOT_EFI` из окружения и выполните пятый шаг. Сборщик ISO возьмёт подписанный пакет из `FURROS_SIGNED_REPO_DIR`.

2. На Windows подпишите ключом пакетов каждый `*.pkg.tar.zst` из `out-repo/repo`. Если локально настроен скрипт `Sign-FurrOSArtifacts.ps1`, запустите команды из PowerShell 7 (`pwsh`). Запишите полный путь к скрипту в `$signer`, а путь к перенесённому каталогу пакетов в `$repoDir`.

   ```powershell
   & $signer -Role repo -Path (Get-ChildItem -File "$repoDir/*.pkg.tar.zst").FullName
   ```

3. Перенесите пакеты и их `.sig` обратно вместе с `furros.gpg` и `furros.fingerprint`. Проверьте и создайте индексы на Arch.

   ```bash
   bash tools/repository.sh index "$PWD/out-repo/repo" "$FURROS_REPO_SIGNER" \
     "$PWD/profile/airootfs/usr/share/furros/revoked-signers"
   ```

4. Подпишите оба созданных индекса ключом пакетов на Windows. Отдельные `.sig` должны лежать рядом с `furros.db` и `furros.files`.

   ```powershell
   & $signer -Role repo -Path @("$repoDir/furros.db", "$repoDir/furros.files")
   ```

5. Верните подписанные индексы на Arch. Задайте `FURROS_SIGNED_REPO_DIR` абсолютным путём к каталогу репозитория и уберите из окружения `FURROS_REPO_PUBLIC_KEY` и `FURROS_ISO_SIGNER`. Используйте те же исходники и ресурсы, что на первом шаге. Сборщик проверит пакеты и оба индекса и встроит их в ISO.

   ```bash
   sudo --preserve-env=FURROS_SIGNED_REPO_DIR,FURROS_REPO_SIGNER,FURROS_ARCH_SNAPSHOT,SOURCE_DATE_EPOCH,FURROS_WALLPAPERS_DIR \
     bash tools/build.sh "$PWD" "$PWD/out"
   ```

6. Подпишите полученный ISO ключом ISO на Windows. Для проверки итоговых файлов используйте опубликованные открытые сертификаты.

Если пакет `furrboot` входит в репозиторий ISO, установщик проверит его подпись перед разметкой и установит в целевую систему. На UEFI FurrBoot используется в совместимых раскладках, а GRUB сохраняется как запасной вариант. На BIOS используется Limine с оформлением FurrOS. Старые или исходные ISO без пакета устанавливают GRUB. Загрузчик самого Live-образа от присутствия пакета не зависит.

### Создание новых ключей

Создайте отдельный ключ подписи ISO и отдельный ключ подписи пакетов. Ниже приведены команды для варианта, когда и сборка, и подпись выполняются на Arch. В этом варианте сборщик запускает GnuPG от root, и каталоги ключей доступны только ему.

```bash
sudo pacman -Syu --needed gnupg pinentry
export GPG_TTY="$(tty)"
sudo install -d -m 0700 /var/lib/furros-signing/{iso,repo}
sudo --preserve-env=GPG_TTY gpg --homedir /var/lib/furros-signing/iso \
  --quick-generate-key "FurrOS ISO Signing" ed25519 sign 1y
sudo --preserve-env=GPG_TTY gpg --homedir /var/lib/furros-signing/repo \
  --quick-generate-key "FurrOS Package Signing" ed25519 sign 1y
sudo gpg --homedir /var/lib/furros-signing/iso --list-keys --with-fingerprint
sudo gpg --homedir /var/lib/furros-signing/repo --list-keys --with-fingerprint
```

Парольные фразы вводятся через pinentry. Закрытые ключи, парольные фразы и сертификаты отзыва храните за пределами checkout. Сделайте зашифрованную резервную копию ключей и сертификатов отзыва с отдельным доступом. Для проверяющих публикуйте только открытые сертификаты и их отпечатки.

### Сборка с подписью

Скопируйте `.env.example` в `.env` и заполните полные отпечатки из вывода GnuPG. Для подписи только ISO достаточно заполнить `FURROS_ISO_SIGNER`. Для встроенного репозитория укажите также `FURROS_REPO_SIGNER` и фактический HTTPS-адрес, где будут опубликованы его пакеты и база. Сборка пакетов требует `base-devel` и непривилегированного пользователя `FURROS_BUILD_USER`.

```bash
cp .env.example .env
# Заполните .env своим редактором, затем загрузите настройки:
set -a
. ./.env
set +a
export GPG_TTY="$(tty)"
sudo --preserve-env=FURROS_ISO_SIGNER,FURROS_ISO_SIGNING_HOME,FURROS_REPO_SIGNER,FURROS_REPO_SIGNING_HOME,FURROS_REPO_URL,FURROS_BUILD_USER,FURROS_NVIDIA_580_DIR,GPG_TTY \
  bash tools/build.sh "$PWD" "$PWD/out-signed"
```

Экспортируйте открытый ключ из каталога подписи ISO и сверяйте его отпечаток через независимый канал. Команды запускайте в каталоге результата после загрузки `.env`.

```bash
cd out-signed
sudo gpg --homedir "$FURROS_ISO_SIGNING_HOME" --export "$FURROS_ISO_SIGNER" \
  > furros-iso-signing.gpg
for image in *.iso; do
  gpgv --keyring "$PWD/furros-iso-signing.gpg" "$image.sig" "$image"
done
```

### Замена доверия на выпущенных системах

- Добавьте публичный отпечаток каждого выведенного из обращения ключа в `profile/airootfs/usr/share/furros/revoked-signers`. При доступности прежнего сертификата отзыва опубликуйте его через доверенный канал.
- Для подписи ISO укажите `FURROS_ISO_SIGNER` и `FURROS_ISO_SIGNING_HOME`. Для встроенного подписанного репозитория укажите `FURROS_REPO_SIGNER`, `FURROS_REPO_SIGNING_HOME`, `FURROS_REPO_URL` и при необходимости `FURROS_BUILD_USER`. Подпись ISO и подпись пакетов используют разные ключи. Каталоги GnuPG должны находиться вне checkout и каталога результатов.
- Установщик подписанного выпуска получает открытый сертификат с установочного носителя и требует подписи для локальных пакетов FurrOS и базы удалённого репозитория. Пользователь должен проверять происхождение самого носителя.
- Получите открытый сертификат ISO или его SHA‑256 по независимому доверенному каналу. CLI и GUI загрузчика принимают ожидаемый хеш через `--sha256` или `FURROS_ISO_SHA256`. Хеш рядом с образом в релизе служит для проверки целостности скачивания.
- Для старых установок владельцу выпуска нужно распространить обновление доверия через независимый канал. Отключите старый `[furros]`, удалите прежний сертификат из активного keyring pacman и замените файлы доверия keyring-пакета до включения нового репозитория. При подозрении, что система уже исполняла подменённый пакет, начните восстановление с независимо проверенного носителя.
