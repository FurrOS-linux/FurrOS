# Сборка FurrOS из исходников

[Отдельная сборка установщика, загрузчика для Windows и пакетов](docs/component-releases.md)

Запускайте сборку на Arch Linux x86‑64 из проверенной копии исходников в отдельной сборочной среде. Каталог для ISO должен быть пустым. Для локальной сборки не загружайте настройки выпуска из `.env`.

```bash
sudo pacman -Syu --needed archiso mkinitcpio grub base-devel gnupg python gettext git rust python-fonttools libisoburn squashfs-tools \
  curl bc binutils cpio glibc libelf libgcc openssl pahole perl rust-bindgen rust-src tar xxhash xz zlib zstd \
  libx11 libxext libglvnd libxcursor libxxf86vm libxft libxinerama libxi \
  libxmu libxrandr libxtst libxrender libxpresent libxss libxt qt6-base qt6-declarative qt6-webengine qt6-webchannel
export FURROS_CACHYOS_DIR="$PWD/../cachy-pair"
bash tools/build_cachyos.sh "$FURROS_CACHYOS_DIR"
sudo --preserve-env=FURROS_CACHYOS_DIR bash tools/build.sh "$PWD" "$PWD/../out"
```

Для Offline с подписью пакетного репозитория FurrOS установите в сборочной среде `xorg-server` и `bubblewrap`. До упаковки образа сборщик проверит вместе сервер из кэша Offline и модуль NVIDIA 580xx из подписанного репозитория. Результат останется в `xorg-pair.txt` рядом с ISO. Порядок ручной проверки есть в [инструкции для Xorg и NVIDIA](docs/1.0-beta5.md#xorg-и-nvidia-580xx).

Установите библиотеки X11 и на сервере без графического окружения. При сборке Control Center библиотека `x11-dl` записывает пути из `pkg-config` в исполняемый файл. Для совпадения с подписанным пакетом все пути должны указывать на `/usr/lib`. Сборка проверяет их до запуска Cargo.

Для новых установок Arch нужны Linux, Zen, LTS и [CachyOS](kernel/linux-cachyos/). Первые три ядра поступают из одного снимка Arch. Ядро CachyOS и его заголовки соберите один раз от обычного пользователя в новый каталог на диске с местом под распаковку и компиляцию исходников. Запуск `bash tools/build_cachyos.sh --verify-source` отдельно проверяет исходники и подпись. Каталог кэша можно задать через `FURROS_CACHYOS_SOURCES`.

Передайте тот же `FURROS_CACHYOS_DIR` для Lite и Offline. При повторном использовании готовой пары проверьте её через `python3 -I tools/cachyos_packages.py "$FURROS_CACHYOS_DIR"`. Для сборки из уже подписанного `FURROS_SIGNED_REPO_DIR` отдельный каталог ядра не нужен.

По умолчанию собирается облегчённый ISO. Для образа с пакетами Xfce и Firefox, который устанавливается без интернета, запустите `sudo env FURROS_CACHYOS_DIR="$FURROS_CACHYOS_DIR" FURROS_ISO_EDITION=offline bash tools/build.sh "$PWD" "$PWD/../out-offline"`. В имени этого ISO будет префикс `furros-offline-`.

Для локальной установки сборщик создаёт отдельный ключ GnuPG, подписывает пакеты FurrOS и оба индекса, затем удаляет закрытый ключ. В ISO остаются открытый ключ, его отпечаток и подписанный репозиторий. После упаковки сборщик сверяет их с проверенными файлами.

Для `makepkg` используется пользователь `builder`, при его отсутствии пользователь, запустивший `sudo`. При запуске напрямую от root без `builder` сборщик использует `nobody` в отдельном пространстве имён IPC. Можно явно выбрать непривилегированную учётную запись через `FURROS_BUILD_USER`.

Локальный образ предназначен для тестов. Обновления из репозитория FurrOS отключены, пакеты Arch в Lite загружаются из сети. Для выпуска используйте ключи проекта и инструкции ниже.

Если старая самосборка останавливается с `missing pinned fingerprint`, пересоберите ISO и заново запишите носитель. На этапе подготовки установщик читает `/usr/share/furros/repo/furros.fingerprint`. Отпечаток должен соответствовать сертификату и подписям именно этой сборки. Проверить комплект в Live без обращения к дискам можно командой

```bash
/usr/lib/furros/installer/furros-installer-backend --verify-repository /usr/share/furros/repo
```

### Установщик и Центр управления

Обе Live-системы запускают общий интерфейс на Rust и отдельный исполнитель установки. Код находится в `src/installer/ui` и `src/installer/rust`. Центр управления собирается из того же Cargo-проекта, что и интерфейс, и поставляется в пакете `furros-branding`. Проверьте владельца файла `/usr/local/bin/furros-control-center` в установленной системе с помощью `pacman -Qo` или `dpkg -S`.

Для сборки Ubuntu нужен отдельный стенд Ubuntu 26.04. Подготовка окружения, пакеты и параметры сборки описаны в [.github/workflows/ubuntu.yml](.github/workflows/ubuntu.yml). Работающий пример запускается из корня проекта в одноразовой ВМ. Задайте `FURROS_WORK` вне checkout и `SOURCE_DATE_EPOCH` в секундах UTC.

~~~bash
sudo env FURROS_WORK="$FURROS_WORK" SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" bash ubuntu/build.sh
~~~

Для тёмной темы Xfce скрипт [stage-xfce-theme.sh](ubuntu/stage-xfce-theme.sh) получает `adw-gtk3v6.5.tar.xz` и проверяет SHA-256 архива и файла `gtk.css`. Чтобы взять тему из локального кэша, передайте через `sudo env` переменную `FURROS_XFCE_THEME_ARCHIVE` с абсолютным путём к этому архиву. Проверки сохраняются. В образе вместе с темой остаются лицензия и ссылка на исходники.

Проверки исходников на Linux требуют Rust, Python 3.11 или новее с зависимостями тестов и Node.js.

~~~bash
cargo test --locked --manifest-path src/installer/ui/Cargo.toml
cargo test --locked --manifest-path src/installer/rust/Cargo.toml
cargo build --locked --manifest-path src/installer/rust/Cargo.toml
QT_QPA_PLATFORM=offscreen python3 -m unittest discover -s tools
PYTHONPATH=tools/furros_data python3 -m unittest discover -s tools/migration
QT_QPA_PLATFORM=offscreen python3 -m unittest discover -s src/downloader/tests
QT_QPA_PLATFORM=offscreen python3 -m unittest discover -s src/update-center
node tools/test_academy.js
~~~

### Загрузчик для Windows

Для теста на Windows x64 соберите [два комплекта Rust и Qt](src/downloader/rust/README.md#локальные-комплекты-lite-и-offline-для-windows-x64). Укажите проверенный образ, его независимо полученную сумму, каталог библиотек MinGW и новый каталог результата для каждой команды.

~~~powershell
./tools/build-qt-downloader.ps1 -LiteIso $lite -IsoSha256 $liteHash -RuntimeDir $runtime -Destination $liteOut
./tools/build-qt-downloader.ps1 -OfflineIso $offline -IsoSha256 $offlineHash -RuntimeDir $runtime -Destination $offlineOut
~~~

Проверьте EXE рядом с соответствующим ISO. Убедитесь, что мастер отклоняет другую редакцию, сообщает об ошибке при повреждении файла и закрывается после отмены. Локальные EXE не подписаны Authenticode.

Для [запуска Live без флешки](src/downloader/rust/README.md#full-для-локального-запуска-live) соберите Full. Нужны оба образа и их файлы `.sha256` в каталоге `$images`, утверждённая опись именно этой сборки и проверенный `arch.efi`.

~~~powershell
./tools/build-qt-downloader.ps1 -FullKit -Images $images -LocalManifest $manifest -LiveTemplate $efi -RuntimeDir $runtime -Destination $fullOut
~~~

Проверьте выбор каждого ISO из другой папки и запуск мастера рядом с образом. Дождитесь сверки SHA-256 и проверки совместимости. Подготовку Live и однократную перезагрузку подтверждайте отдельно на тестовом компьютере.

Для сетевой версии отдельно утвердите манифест обеих редакций и проверенный шаблон `arch.efi`. Перед публикацией проверьте подписи, суммы каждого ISO и его частей, возобновление скачивания, отказ зеркала и [запуск Live без флешки](docs/windows-live-qa.md).

Переносимая сетевая сборка читает утверждённые хеши из `tools/images-1.0-beta5.json`. Она принимает локальный файл без подключения к сети. Проверка публикации выполняется перед началом скачивания.

~~~powershell
./tools/build-qt-downloader.ps1 -Portable -Images $images -LiveTemplate $efi -RuntimeDir $runtime -Destination $portableOut
~~~

На выходе будет один неподписанный EXE с версией из `src/downloader/VERSION.combined`. После подписи издателя повторите обе проверки `--check-iso` и рассчитайте контрольную сумму подписанного EXE. Для публичной сборки используйте только утверждённые ISO с подписями проекта.

### Подготовка выпуска

Перед релизом обновите `VERSION`. Сборщик записывает этот номер в образ, и установщик показывает его в боковой панели. Для отдельной сборки номер можно переопределить переменной `FURROS_BUILD_VERSION`.

Для открытой беты проверяйте чистую установку. [Архивный мигратор](tools/migration/README.md) предназначен для сопровождения прежних установок.

Базовый образ использует зеркала Arch, ресурсы из checkout, systemd‑boot для live UEFI и GRUB для установленной системы. Ключ выпуска и недоступные внешние видео, курсоры и бинарные пакеты для этой сборки не требуются. [Ядро linux-cachyos](kernel/linux-cachyos/), проприетарный драйвер для старых NVIDIA, FurrBoot и видеообои из прежних сборок требуют отдельных входов. Установщик сообщает о недоступных опциях.

Для видеообоев задайте сборщику `FURROS_WALLPAPERS_DIR` с разрешёнными для распространения парами `anim-*.mp4` и `anim-*.png`. В ISO попадут кадры и манифест с размером и SHA‑256 каждого видео. Для выпуска положите те же MP4 с исходными именами в GitHub Release `v<версия>` и в каталог `/downloads/wallpapers/v<версия>` на зеркалах `furros.xyz`, `furros.online` и `furros.ru`. Другой набор базовых HTTPS-адресов можно задать в `FURROS_WALLPAPER_MIRRORS` через пробел. Установщик скачивает выбранный ролик и при ошибке сохраняет кадр.

Для сборки полного подписанного репозитория Arch задайте `FURROS_WALLPAPER_PLAYERS_DIR` абсолютным путём к каталогу проигрывателей живых обоев. В этом каталоге должны лежать заново собранные пакеты `mpvpaper`, `xwinwrap-git` и `plasma6-wallpapers-smart-video-wallpaper-reborn`. При подготовке пакетов и финального ISO передайте один комплект обоев и один список зеркал.

Комплект NVIDIA 580xx можно собрать на Arch x86_64 обычным пользователем с установленными `base-devel` и `git`:

```bash
bash tools/build_nvidia_580.sh "$PWD/out-nvidia-580"
export FURROS_NVIDIA_580_DIR="$PWD/out-nvidia-580"
```

Скрипт собирает `nvidia-580xx-dkms`, `nvidia-580xx-utils` и `lib32-nvidia-580xx-utils` из закреплённых ревизий AUR. Передайте `FURROS_NVIDIA_580_DIR` при подготовке пакетов и подпишите архивы ключом репозитория. В подписанный набор для Offline включите все три пакета. Для Lite создайте отдельный подписанный индекс без них, а полный набор опубликуйте на зеркалах пакетов. Lite скачивает драйвер с зеркала, а Offline использует встроенные пакеты и зависимости DKMS. Перед публикацией проверьте сборку модуля и загрузку на поддерживаемой карте.

Workflow `Build FurrOS ISO` использует образ Arch по digest и датированный снимок пакетов. Он публикует артефакт проверки с ISO, SHA‑256, списком входных файлов и версиями инструментов. Опция `compare_rebuild` запускает две сборки с одного исходного коммита и сравнивает хеши. Локально дату зеркала можно задать через `FURROS_ARCH_SNAPSHOT=YYYY/MM/DD`. `SOURCE_DATE_EPOCH` берётся из Git или задаётся явно для распакованного архива исходников. Побитовую воспроизводимость подтверждает совпадение двух независимо собранных образов.

### Проверка содержимого ISO

Перед выдачей контрольной суммы сборщик проверяет меню BIOS и UEFI, идентификатор ISO, ядра Linux и LTS, соответствие модулей в initramfs и копий на разделе EFI. Внутри Live сверяются файлы ядер, имена пакетов и наличие индексов модулей для каждой версии. Для отдельного запуска нужны Rust, xorriso, mtools, squashfs-tools и lsinitcpio из пакета mkinitcpio. Укажите свой файл вместо `out/furros.iso`.

```bash
cargo run --locked --manifest-path tools/rust-tools/Cargo.toml --bin verify_live_boot -- \
  out/furros.iso "$(cat VERSION)"
```

Для проверки потребуются `xorriso`, `squashfs-tools`, `libarchive` с `bsdtar` и `gettext`. Команда сверяет SHA-512 SquashFS и читает файлы внутри образа. Она сравнивает обновлятор, переводы, файлы оформления и службы с checkout. При наличии встроенного подписанного репозитория она проверяет ссылки на выбранные архивы в обоих индексах, сравнивает установленную версию и содержимое пакета оформления с Live. Для FurrBoot проверяются версия пакета, скрипты, хуки и EFI из проверенной сборки, если передан его путь. Рабочий каталог для распаковки задаётся через `TMPDIR`.

```bash
cargo run --locked --release --manifest-path tools/rust-tools/Cargo.toml --bin verify_release_payload -- \
  --iso out/furros.iso --version "$(cat VERSION)" \
  --repository signed --against-checkout --require-furrboot \
  --furrboot-efi /path/to/tested/furrboot.efi
```

При сборке и отдельной проверке утилита читает непрерывный SquashFS прямо с носителя. Если его части расположены не подряд, утилита сохраняет копию в рабочем каталоге. В обоих случаях она читает файлы целиком, в том числе за пределами выбранной для распаковки части. Содержимое Live не исполняется. Для проверки готового ISO рядом со сверенным деревом сборки добавьте `--against-staging /path/to/airootfs`. Это также сравнит установщик, список отозванных ключей и набор пакетов с подписями. Для проверки меток программ используйте исходники, из которых собран образ.

Для сравнения с прежней реализацией на тестовых данных запустите в корне репозитория на Linux

```bash
cargo build --locked --release --manifest-path tools/rust-tools/Cargo.toml \
  --bin verify_release_payload --bin extract_live_root
FURROS_TEST_PAYLOAD="$PWD/tools/rust-tools/target/release/verify_release_payload" \
FURROS_TEST_EXTRACTOR="$PWD/tools/rust-tools/target/release/extract_live_root" \
  python3 -B -m unittest discover -s tools -p 'test_payload_parity.py'
```

Для локального ISO без FurrBoot оставьте `--repository signed --against-checkout` и уберите оба аргумента FurrBoot. При проверке готового образа по умолчанию требуется подписанный репозиторий. Режим `--repository source` служит для диагностики старых образов без пакетов. Для тестового ISO со старыми пакетами передайте `--repository-version 1.0-beta.4.3.2`. Проверка содержимого дополняет проверку подписей репозитория на стадии сборки и проверку отдельной подписи ISO перед выпуском.

Для 1.0-beta5 храните подписанный репозиторий Offline в отдельном каталоге `/repo/1.0-beta5/x86_64`. Пакеты, общие с Lite, должны совпадать побайтно. Список драйверов для автономной установки входит только в Offline. Подготовка локальных комплектов не меняет стабильный канал. После разрешения на выпуск и публикации повторите команду для обоих ISO с `--check-published`. Сверьте встроенные индексы с описью своей редакции и отдельно проверьте `furros.db` и его подпись на всех зеркалах.

После разделения и подписи ISO сложите части, файлы `.sha256` и `.sig` обеих редакций в отдельный каталог. Запустите `python3 tools/release_downloads.py out/release --keyring ./furros-iso-signing.gpg` с независимо проверенным ключом ISO. Скрипт проверит нумерацию частей, SHA-256 и подпись потока данных каждой редакции, затем выведет таблицу ссылок для описания выпуска. Используется версия из `VERSION`. Перед открытием выпуска сверьте имена и хеши загруженных файлов с локальными.

При отправке тега `v*` workflow автоматически сравнивает две сборки каждой редакции и запускает установку в QEMU. До создания тега запустите тот же workflow для коммита кандидата с параметрами `compare_rebuild` и `smoke`. Дождитесь успеха всех заданий перед публикацией. Отдельно сверьте хеши выпускаемых образов. GitHub Actions проверяет сборки из исходников, которые могут отличаться от файлов со всеми подписанными пакетами.

Lite проверяется с Xfce и KDE, для KDE требуется запуск Plasma в сессии тестового пользователя. Offline устанавливается без сети в UEFI и Legacy BIOS. Два дополнительных прогона Offline используют синтетический диск с EFI и NTFS, со свободным местом и с уменьшением NTFS. Проверяются размер, идентификатор раздела, содержимое двух контрольных файлов и загрузка Linux. Реальную Windows и BitLocker нужно проверять отдельно.

Для испытания миграции из пустого каталога запустите `python3 /path/to/tools/qemu_smoke.py migration /path/to/old.qcow2 --code /path/to/OVMF_CODE.fd --vars /path/to/old-vars.fd --migrator /path/to/verified.sh`. Нужны согласованные диск и NVRAM старой установки FurrBoot до миграции. Запись идёт в отдельный слой qcow2 и копию NVRAM. Сохраните исходный диск до окончания проверки.

Перед подписью релиза соберите Lite и Offline по два раза в чистых сборочных средах. Для всех четырёх сборок используйте один коммит, один digest образа Arch, одну дату снимка пакетов и один `SOURCE_DATE_EPOCH`. Для двух сборок каждой редакции используйте один подписанный набор пакетов и одинаковые дополнительные обои. Lite использует XZ для меньшего размера, Offline использует Zstandard. Сверьте сами ISO и манифесты:

```bash
bash tools/verify-release-builds.sh out/lite out/lite-rebuild out/offline out/offline-rebuild
```

Подписывайте и публикуйте проверенные ISO только после успешной сверки. Вместе с ними публикуйте точный коммит, digest образа Arch, дату снимка и манифесты сборки. Публикуйте контрольные суммы дополнительных входных файлов и указывайте, где их получить для независимой пересборки. Сравнение ISO выполняется до подписи, так как отдельная подпись содержит время её создания.

На Arch запустите `sudo bash tools/check-packages.sh` для загрузки свежих баз во временный каталог. Для повторной проверки без обновления баз используйте `bash tools/check-packages.sh --cached /путь/к/sync`. Каталог должен содержать `core.db`, `extra.db` и `multilib.db`. Нужны Cargo и зависимости сборки установщика.

Тест проверяет 17 профилей на пяти языках, для каждого отдельно берёт базовый набор и расширенный набор приложений. После разрешения зависимостей он сверяет объявленные конфликты с именами, версиями и виртуальными зависимостями в одной транзакции. Проверка не устанавливает пакеты. Подписи, содержимое файлов, пересечения путей и доступность пакетов FurrOS проверяйте отдельно.

Проверка UEFI, BIOS, установки рядом с Windows и полного сценария на медленной сети требует отдельной виртуальной машины. Патчи Deepin из Arch соответствуют тегу `6.0.8-12`, коммиту `04fe41ee406e6b193948c0e8eda6f39d45ec6ffa`. `PKGBUILD` проверяет SHA‑512 всех патчей.

Проверка ABI Deepin принимает путь к собранному пакету. Запуск в сборочной среде Arch выглядит так: `sudo bash tools/check-kwin-abi.sh /path/to/furros-deepin-kwin.pkg.tar.zst`.

## Проверка установки Arch Lite

В интерактивном мастере при нехватке места в Live пользователь отдельно решает, разрешать ли загрузку на целевой раздел после изменения разметки. В режиме `--install` по умолчанию такая установка завершится до разметки. Для одноразовой ВМ с проверенным тестовым диском `tools/qemu_smoke.py` задаёт в плане `"allow_deferred_download": true`. Этот параметр не подтверждает диалог графического мастера и не нужен в режиме Offline. После начала записи прерывание соединения в автоматическом режиме может оставить незавершённую установку.

## Упаковка загрузчика ISO

Arch-пакет собирается из текущего checkout через `bash tools/build_downloader_pkg.sh`. Артефакты записываются в `build-dl/out`, либо в каталог из `FURROS_DOWNLOADER_OUTPUT`. При запуске от root скрипт передаёт сборку пользователю `FURROS_BUILD_USER` (по умолчанию `builder`).

Для AppImage задайте `FURROS_APPIMAGE_CHROOT` с путём к подготовленному Ubuntu 22.04 chroot, `APPIMAGETOOL_PATH` и независимо проверенный `APPIMAGETOOL_SHA256`. Загрузчик и его виртуальное окружение внутри chroot ожидаются в `/root/dl` и `/root/venv`.

## Подписи выпуска

Версии пакетов, подготовка airootfs без ISO и пересборка одного пакета описаны в [инструкции по пакетам](packages/README.md). Для проверки нового набора относительно предыдущего используйте `FURROS_PREVIOUS_REPO_DIR` или `tools/staged_packages.py --verify-revisions`.

### Сборка с ключами на Windows

Arch собирает пакеты, индексы и ISO. Windows подписывает готовые файлы GnuPG. Для варианта ниже на Arch нужен только открытый сертификат подписи пакетов. Оба отпечатка изначально сверяются по доверенному каналу.

1. Подготовьте пакеты на Arch из проверенного checkout. Укажите полный отпечаток ключа пакетов в `FURROS_REPO_SIGNER`, путь к его открытому сертификату в `FURROS_REPO_PUBLIC_KEY` и опубликованный HTTPS-адрес будущего репозитория в `FURROS_REPO_URL`. Сохраните параметры снимка Arch и ресурсы, чтобы использовать их при сборке ISO.

   ```bash
   sudo --preserve-env=FURROS_REPO_SIGNER,FURROS_REPO_PUBLIC_KEY,FURROS_REPO_URL,FURROS_BUILD_USER,FURROS_ARCH_SNAPSHOT,SOURCE_DATE_EPOCH,FURROS_WALLPAPERS_DIR,FURROS_WALLPAPER_PLAYERS_DIR,FURROS_NVIDIA_580_DIR,FURROS_CACHYOS_DIR \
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

Скопируйте `.env.example` в `.env` и заполните полные отпечатки из вывода GnuPG. Для выпуска укажите `FURROS_ISO_SIGNER`, `FURROS_REPO_SIGNER` и фактический HTTPS-адрес, где будут опубликованы пакеты и база. При неполных настройках подписи сборка остановится. Сборка пакетов требует `base-devel` и непривилегированного пользователя `FURROS_BUILD_USER`.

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
