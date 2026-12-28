# 🐾 Как установить FurrOS 1.0 (бета)

[English version below](#-how-to-install-furros-10-beta)

> ⚠️ Это бета. Перед установкой **сохрани важные файлы** на другой диск или в облако.

## Что нужно

| | Минимум | Лучше |
|---|---|---|
| Компьютер | 64-битный (x86_64), UEFI или старый BIOS | UEFI |
| Оперативная память | 2 ГБ | 4 ГБ и больше (на 2–4 ГБ бери лёгкую оболочку: Xfce, LXQt) |
| Место на диске | 20 ГиБ | 50 ГБ и больше |
| Флешка | 4 ГБ для Lite, 8 ГБ для Offline (всё на ней сотрётся) | — |
| Интернет | нужен для Lite. Offline устанавливает Xfce и Firefox без сети | кабель для Lite |

## 1. Скачай образ

Скачай готовый ISO или [FurrOS Downloader для Windows](https://furros.xyz/download.html?lang=ru). Используй Arch Lite для установки по сети или Arch Offline для установки Xfce и Firefox без интернета.

На [странице выпуска](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) образы разбиты на части. Для Lite скачай все файлы от `.iso.part1` до `.iso.part4`, для Offline — от `.iso.part1` до `.iso.part8`. Для выбранного образа также нужны `.iso.sha256` и `.iso.sig`. Не смешивай части разных образов.

Используй отдельную папку для каждой сборки. Если скачал цельный ISO с сайта, пропусти объединение и проверь его хеш и подпись. В Linux выбери одну строку image. Для проверки подписи скачай [открытый ключ ISO](https://furros.xyz/downloads/releases/v1.0-beta.4.7/furros-iso-signing.gpg), сверь полный отпечаток по независимому каналу и сохрани проверенный ключ в формате GPG в furros-iso-signing.gpg. При ошибке остановись.

~~~bash
image=furros-1.0-beta.4.7-x86_64.iso       # Lite
# image=furros-offline-1.0-beta.4.7-x86_64.iso
(set -C; cat "$image".part[1-9] > "$image") &&
  sha256sum -c "$image.sha256" &&
  gpgv --keyring "$PWD/furros-iso-signing.gpg" "$image.sig" "$image"
~~~

- macOS: `shasum -a 256 -c "$image.sha256"`
- Windows (PowerShell). Установи GnuPG и убедись, что доступна команда `gpgv`. Если уже есть цельный ISO, выполни только последние пять команд начиная с `$expected`.

~~~powershell
$image = 'furros-1.0-beta.4.7-x86_64.iso'
# $image = 'furros-offline-1.0-beta.4.7-x86_64.iso'
$count = if ($image -like 'furros-offline-*') { 8 } else { 4 }
$output = [IO.File]::Open((Join-Path $PWD $image), 'CreateNew', 'Write')
try {
    foreach ($n in 1..$count) {
        $part = [IO.File]::OpenRead((Join-Path $PWD "$image.part$n"))
        try { $part.CopyTo($output) } finally { $part.Dispose() }
    }
} finally { $output.Dispose() }
$expected = ((Get-Content -LiteralPath "$image.sha256" -ErrorAction Stop -Raw).Trim() -split "\s+")[0]
if ($expected -notmatch "^[a-f0-9]{64}$" -or (Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash -ne $expected) { throw "SHA-256 mismatch" }
if (-not (Get-Command gpgv -CommandType Application -ErrorAction Stop)) { throw "Install GnuPG" }
gpgv --keyring "./furros-iso-signing.gpg" "$image.sig" "$image"
if ($LASTEXITCODE -ne 0) { throw "Signature verification failed" }
~~~

## 2. Запиши флешку

Подойдёт любая из программ: **Rufus** (когда спросит — выбери режим **DD**), **Ventoy** или **balenaEtcher**. Всё, что было на флешке, сотрётся.

## 3. Подготовь компьютер

- Проверь режим загрузки. Для установки рядом с Windows нужна UEFI. До изменения настроек прошивки сохрани ключ восстановления BitLocker отдельно от компьютера, если диск зашифрован. Для запуска FurrOS потребуется отключить Secure Boot.
- **Если хочешь оставить Windows** (только в режиме UEFI), сначала загрузи Windows и:
  1. Если включён BitLocker, освободи место из Windows через Win+X → «Управление дисками» → правой кнопкой по C: → «Сжать том». Оставь пространство нераспределённым. Установщику потребуется минимум 20 ГиБ, а с дополнительными программами больше.
  2. Незашифрованный NTFS установщик может уменьшить только в пределах доступного размера. Если нужного объёма нет, вернись в Windows и проверь состояние тома. Перед подтверждением сверь диск и объём.
  3. Когда закончишь подготовку разделов в Windows, сохрани файлы и полностью выключи компьютер командой `shutdown /s /t 0`.

## 4. Загрузись с флешки

Вставь флешку, включи компьютер и сразу нажимай клавишу загрузочного меню — обычно **F12**, **F11**, **F8** или **Esc** (зависит от производителя). Выбери флешку. Если экран остался чёрным — перезагрузись и выбери в меню пункт **«безопасная графика»** (safe graphics). Если флешка не появилась в списке — проверь, что Secure Boot выключен, и попробуй другой USB-порт.

## 5. Установи

На рабочем столе живой системы открой **«Установить FurrOS»**. Лапа проведёт по шагам и подскажет, если навести мышку на любой пункт:

1. **Привет** — язык установщика (русский, English, polski, español) и язык самой системы (любой из 51).
2. **Условия** — прочитай и прими.
3. **Проверка готовности** — интернет, режим загрузки, память, диск. Красный пункт останавливает установку, жёлтый только предупреждает. Нет интернета — подключись через значок сети в углу экрана.
4. **Регион** — часовой пояс и раскладки клавиатуры.
5. **Диск** — **«Весь диск»** (всё на нём сотрётся), **«Рядом с Windows»** или **«Свои разделы»**: размечаешь диск сам (кнопка «Открыть менеджер разделов») и выбираешь раздел для FurrOS и существующий раздел EFI — так удобно ставить рядом с Arch или другим Linux. Тут же можно выбрать Btrfs (рекомендуем: снимки системы и откат), шифрование и подкачку.
   При ручной установке Arch 4.7 с шифрованием выдели под `/boot` отдельный раздел Linux размером от 2 ГиБ. Не выбирай для этого существующий EFI-раздел Windows.
6. **Рабочий стол** — если сомневаешься, бери **KDE Plasma**. Xfce, MATE и Deepin пока помечены «Экспериментальная».
7. **Ядро и приложения** — выбери ядро для обычной загрузки, браузер и наборы программ. Установщик Arch Lite и Offline добавляет Linux, Zen, LTS и CachyOS. Проверь выбор на итоговом экране. Остальные ядра будут доступны в меню загрузчика.
8. **Оформление** — обои (есть анимированные) и мелочи вроде «Школы Лапы» при первом входе.
9. **Аккаунт** — имя, имя пользователя латиницей и пароль. Пароль нужен для входа и для `sudo`, не забудь его.
10. **Итог** — проверь всё, особенно диск, и нажми **«Установить»**. После этого назад дороги нет.

Если нет подключения к сети, запусти образ Offline и на шаге «Рабочий стол» выбери **«Установить без интернета (Xfce)»**. Можно выбрать любое из четырёх ядер. Дополнительные приложения и драйверы можно установить после первого входа.

При онлайн-установке сначала скачиваются и проверяются базовые пакеты, затем начинается разметка диска. Когда Лапа скажет «Готово!», вытащи флешку и перезагрузись.

## 6. После установки

- Если приостанавливал BitLocker, загрузи Windows и проверь защиту диска в панели управления. При необходимости нажми «Возобновить защиту». Сохрани ключ восстановления и проверь загрузку обеих систем.
- Тебя встретит Данёк, а потом Лапа покажет, где что, в **«Школе Лапы»**.
- `furros-update --check` считает обновления pacman. Команда `furros-update` также обновляет AUR и Flatpak при наличии yay и Flatpak.
- Для входа с другого устройства открой **«Настроить удалённый доступ (SSH)»** в приветствии или в меню приложений. Вставь публичный ключ клиента из файла `.pub`, укажи доверенный адрес или подсеть и подтверди запуск. Для мастера нужен активный UFW с запретом входящих соединений по умолчанию.
- Если обновление прервалось, сохрани вывод и журнал `/var/log/pacman.log`. Проверь свободное место и сеть. При сбое загрузки попробуй запасное ядро в GRUB или Live USB. Для отката нужен ранее созданный снимок Btrfs.

## Если что-то пошло не так

- **Чёрный экран после установки** — в меню загрузки выбери «Безопасная графика», войди и выполни `sudo furros-drivers --install`.
- **Windows просит ключ BitLocker**, когда выбираешь её в меню FurrOS — введи ключ или запускай Windows через загрузочное меню компьютера (F8, F11 или F12).
- **Нет нужного пункта в меню загрузки / не грузится** — заходи в [Discord](https://discord.gg/ZA3GuBYKwG): там отвечают Лапа и команда.

---

# 🐾 How to install FurrOS 1.0 (beta)

> ⚠️ This is a beta. **Back up your important files** to another drive or the cloud before installing.

## What you need

| | Minimum | Better |
|---|---|---|
| Computer | 64-bit (x86_64), UEFI or old BIOS | UEFI |
| Memory (RAM) | 2 GB | 4 GB or more (with 2–4 GB pick a light desktop: Xfce, LXQt) |
| Disk space | 20 GiB | 50 GB or more |
| USB stick | 4 GB for Lite, 8 GB for Offline (everything on it is erased) | — |
| Internet | required for Lite. Offline installs Xfce and Firefox without a connection | cable for Lite |

## 1. Download the image

Download a full ISO or the [Windows downloader](https://furros.xyz/download.html?lang=en). Choose Arch Lite for an online installation or Arch Offline to install Xfce and Firefox without an internet connection.

The [GitHub release](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) provides split images. Get `.iso.part1` through `.iso.part4` for Lite or `.iso.part1` through `.iso.part8` for Offline. Also get the matching `.iso.sha256` and `.iso.sig`. Do not mix parts from different images.

Use a fresh folder for each build. For a complete ISO from the website skip joining and verify the checksum and signature. On Linux choose one image assignment. Download the [public ISO key](https://furros.xyz/downloads/releases/v1.0-beta.4.7/furros-iso-signing.gpg), confirm its full fingerprint independently and save the verified GPG keyring as furros-iso-signing.gpg. Stop on any error.

~~~bash
image=furros-1.0-beta.4.7-x86_64.iso       # Lite
# image=furros-offline-1.0-beta.4.7-x86_64.iso
(set -C; cat "$image".part[1-9] > "$image") &&
  sha256sum -c "$image.sha256" &&
  gpgv --keyring "$PWD/furros-iso-signing.gpg" "$image.sig" "$image"
~~~

- macOS: `shasum -a 256 -c "$image.sha256"`
- Windows (PowerShell). Install GnuPG and make sure `gpgv` is available. If you have a complete ISO, run only the last five commands starting with `$expected`.

~~~powershell
$image = 'furros-1.0-beta.4.7-x86_64.iso'
# $image = 'furros-offline-1.0-beta.4.7-x86_64.iso'
$count = if ($image -like 'furros-offline-*') { 8 } else { 4 }
$output = [IO.File]::Open((Join-Path $PWD $image), 'CreateNew', 'Write')
try {
    foreach ($n in 1..$count) {
        $part = [IO.File]::OpenRead((Join-Path $PWD "$image.part$n"))
        try { $part.CopyTo($output) } finally { $part.Dispose() }
    }
} finally { $output.Dispose() }
$expected = ((Get-Content -LiteralPath "$image.sha256" -ErrorAction Stop -Raw).Trim() -split "\s+")[0]
if ($expected -notmatch "^[a-f0-9]{64}$" -or (Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash -ne $expected) { throw "SHA-256 mismatch" }
if (-not (Get-Command gpgv -CommandType Application -ErrorAction Stop)) { throw "Install GnuPG" }
gpgv --keyring "./furros-iso-signing.gpg" "$image.sig" "$image"
if ($LASTEXITCODE -ne 0) { throw "Signature verification failed" }
~~~

## 2. Write the USB stick

Any of these works: **Rufus** (pick **DD** mode when asked), **Ventoy** or **balenaEtcher**. Everything on the stick is erased.

## 3. Prepare the computer

- Check the boot mode. Installing alongside Windows requires UEFI. If BitLocker is enabled, save the recovery key away from the computer before changing firmware settings. FurrOS requires Secure Boot to be off.
- **To keep Windows** (UEFI mode only), boot Windows first and:
  1. For BitLocker volumes, free space in Windows. Press Win+X, open Disk Management, right-click C: and choose Shrink Volume. Leave the space unallocated. Allow at least 20 GiB and more for additional software.
  2. The installer can shrink an unencrypted NTFS volume only within the available limit. If this is too little, check the volume in Windows. Verify the target disk and size before confirming.
  3. When you finish preparing the Windows partitions, save your files and fully shut down Windows with `shutdown /s /t 0`.

## 4. Boot from the USB stick

Plug in the stick, turn the computer on and keep pressing the boot menu key — usually **F12**, **F11**, **F8** or **Esc** (depends on the maker). Pick the stick. If the screen stays black, reboot and pick the **safe graphics** entry in the menu. If the stick isn't in the list, check that Secure Boot is off and try another USB port.

## 5. Install

On the live desktop open **«Install FurrOS»**. Lapa guides you through each step and explains any item you hover with the mouse:

1. **Welcome** — the installer language (Русский, English, polski, español) and the system language (any of 51).
2. **Terms** — read and accept.
3. **Readiness check** — internet, boot mode, memory, disk. A red item stops the install, a yellow one only warns. No internet? Connect with the network icon in the screen corner.
4. **Region** — time zone and keyboard layouts.
5. **Disk** — **«Whole disk»** (everything on it is erased), **«Next to Windows»** or **«Your own partitions»**: you partition the disk yourself (the «Open the partition manager» button) and pick a partition for FurrOS and an existing EFI partition — handy next to Arch or another Linux. Here you also choose Btrfs (recommended: system snapshots and rollback), encryption and swap.
   For a manual encrypted Arch 4.7 installation, use a separate Linux partition of at least 2 GiB for `/boot`. Keep the existing Windows EFI partition separate.
6. **Desktop** — if unsure, take **KDE Plasma**. Xfce, MATE and Deepin are still marked «Experimental».
7. **Kernel & apps** — pick the default kernel, a browser and any app bundles. New Arch Lite and Offline installations include Linux, Zen, LTS and CachyOS. Check the default on the summary screen. You can start any of the others from the boot menu.
8. **Look** — wallpapers (animated ones too) and small things like opening Lapa's School at first login.
9. **Account** — your name, a Latin-letters user name and a password. You need the password to log in and for `sudo`, don't forget it.
10. **Summary** — check everything, especially the disk, and press **«Install»**. There's no way back after that.

If you have no internet connection, boot the Offline image and select **Install without internet (Xfce)** on the Desktop page. All four kernels are available. You can add optional apps and vendor drivers after first boot.

Online installation downloads and verifies the base packages before partitioning. When Lapa says «Done!», remove the stick and reboot.

## 6. After installing

- If you suspended BitLocker, boot Windows and check protection in Control Panel. Select Resume protection if needed. Keep your recovery key and verify both systems boot.
- Danyok greets you, then Lapa shows you around in **Lapa's School**.
- `furros-update --check` counts pacman updates. `furros-update` also updates AUR and Flatpak when yay and Flatpak are installed.
- To connect from another device, open **Set up remote access (SSH)** from the welcome screen or the app menu. Paste the client's public key from a `.pub` file, enter a trusted address or subnet, and confirm. The wizard needs an active UFW firewall with incoming traffic denied by default.
- After an interrupted update, save the output and `/var/log/pacman.log`. Check free space and connectivity. If boot fails, try the fallback kernel in GRUB or a live USB. Btrfs rollback requires an existing snapshot.

## If something goes wrong

- **Black screen after installing** — pick «Safe graphics» in the boot menu, log in and run `sudo furros-drivers --install`.
- **Windows asks for the BitLocker key** when you pick it in the FurrOS menu — enter the key, or start Windows from the computer's boot menu (F8, F11 or F12).
- **A boot menu entry is missing / it won't boot** — join our [Discord](https://discord.gg/ZA3GuBYKwG): Lapa and the team answer there.
