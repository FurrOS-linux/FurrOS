# 🐾 Как установить FurrOS 1.0-beta5

[English version below](#-how-to-install-furros-10-beta5)

> ⚠️ Это бета. Перед установкой **сохрани важные файлы** на другой диск или в облако.

## Что нужно

| | Минимум | Лучше |
|---|---|---|
| Компьютер | 64-битный (x86_64), UEFI или старый BIOS | UEFI |
| Оперативная память | 2 ГБ | 4 ГБ и больше (на 2–4 ГБ бери лёгкую оболочку: Xfce, LXQt) |
| Место на диске | 20 ГиБ | 50 ГБ и больше |
| Флешка | 4 ГБ для Lite, 8 ГБ для Offline (всё на ней сотрётся) | — |
| Интернет | нужен для Lite. Offline устанавливает Xfce и Firefox без сети | кабель для Lite |

## 1. Подготовь комплект 1.0-beta5

Если у тебя уже стоит FurrOS Arch, начни с [обновления или мигратора](tools/migration/README.md).

На Windows открой [страницу загрузки](https://furros.xyz/ru/download/) и скачай мастер `FurrOS-Downloader-beta5-1.2.2.exe`. Он сам скачает нужный образ, поможет запустить Live на этом ПК или записать флешку. У мастера **тестовая подпись SignPath**. Windows может предупредить о недоверенном издателе. На странице можно проверить скачанный файл.

Если нужен только ISO, раскрой список образов под кнопкой мастера.

- **Lite** · `furros-1.0-beta5-x86_64.iso`. Во время установки нужен интернет.
- **Offline** · `furros-offline-1.0-beta5-x86_64.iso`. Без сети доступны Xfce и Firefox.

Скачанный ISO также можно записать на флешку другой доверенной программой.

Для проверки комплекта скачай в отдельную папку выбранный ISO, EXE и их файлы `.sha256`. Открой терминал в этой папке. Остановись при несовпадении сумм. Подлинность проверь отдельно по файлам `.sig` и независимо сверённому ключу FurrOS.

Linux

~~~bash
sha256sum --check ./*.iso.sha256 ./*.exe.sha256
~~~

Windows PowerShell

~~~powershell
$files = @(Get-ChildItem -File | Where-Object { $_.Extension -in '.iso', '.exe' })
if (@($files | Where-Object Extension -eq '.iso').Count -ne 1 -or
    @($files | Where-Object Extension -eq '.exe').Count -ne 1) { throw 'Expected one ISO and one EXE' }
foreach ($file in $files) {
    $line = Get-Content -LiteralPath ($file.FullName + '.sha256') -Raw -ErrorAction Stop
    if ($line.TrimEnd() -notmatch '^([0-9a-f]{64}) [ *]([a-z0-9_.-]+\.(iso|exe))$' -or
        $Matches[2] -cne $file.Name) { throw 'Check the file name and its .sha256 file' }
    if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash -ne $Matches[1]) {
        throw "SHA-256 mismatch for $($file.Name)"
    }
    "OK  $($file.Name)"
}
~~~

В Windows открой EXE рядом с ISO и нажми «Проверить ISO». Убедись, что выбрана нужная флешка. Запись сотрёт все её данные.

**Без флешки.** В версии Full или переносимом сетевом мастере выбери ISO этой же сборки из любой папки. После проверки выбери запуск Live на этом ПК. Для этого нужны Windows x64 в режиме UEFI, один внутренний диск GPT, незашифрованный системный том NTFS, отключённый Secure Boot и минимум 8 ГиБ ОЗУ. Если памяти для Offline не хватает, попробуй Lite при наличии интернета или запиши флешку. Сохрани открытые документы. Дождись окончания подготовки и отдельно подтверди перезагрузку. После запуска Live переходи к настройкам установщика.

## 2. Запиши флешку

В мастере записи сверь модель и объём флешки. Дождись окончания записи и повторной проверки. Если используешь **Rufus**, при запросе выбери режим **DD**. Для установки с другой системы можно записать цельный ISO через **balenaEtcher**.

## 3. Подготовь компьютер

- Проверь режим загрузки. Для установки рядом с Windows нужна UEFI. До изменения настроек прошивки сохрани ключ восстановления BitLocker отдельно от компьютера, если диск зашифрован. Для запуска FurrOS потребуется отключить Secure Boot.
- **Если хочешь оставить Windows** (только в режиме UEFI), сначала загрузи Windows и:
  1. Если включён BitLocker, освободи место из Windows через Win+X → «Управление дисками» → правой кнопкой по C: → «Сжать том». Оставь пространство нераспределённым. Установщику потребуется минимум 20 ГиБ, а с дополнительными программами больше.
  2. Незашифрованный NTFS установщик может уменьшить только в пределах доступного размера. Если нужного объёма нет, вернись в Windows и проверь состояние тома. Перед подтверждением сверь диск и объём.
  3. Когда закончишь подготовку разделов в Windows, сохрани файлы и полностью выключи компьютер командой `shutdown /s /t 0`.

## 4. Загрузись с флешки

Вставь флешку и сразу после включения нажимай клавишу загрузочного меню. Обычно это **F12**, **F11**, **F8** или **Esc**. Выбери флешку. Если её нет в списке, попробуй другой USB-порт и проверь параметры загрузки в прошивке.

Начни с первого пункта. Если мастер не открылся и установка ещё не началась, перезагрузись и выбери другой вариант. Названия зависят от образа.

- **Software graphics (KMS)** оставляет драйвер экрана и переносит отрисовку на процессор.
- **Safe graphics** отключает настройку видеорежима драйвером. На старых ПК с BIOS вариант **800×600** запрашивает изображение у прошивки. Если такой режим недоступен, попробуй KMS или текстовую консоль.
- **Recovery console** открывает консоль без графики. Выполни `furros-live-report`. Перед отправкой отчёта в поддержку проверь его содержимое.
- **LTS kernel** меняет ядро только для текущего запуска Live. Ядро установленной системы выберешь в мастере.

> **На компьютере с UEFI 32 бит остановись до разметки.** Даже если Live запустилась, проверь, что установщик подобрал загрузчик для твоей прошивки. В Live проверь `cat /sys/firmware/efi/fw_platform_size`. Если видишь `32`, продолжай только с образом, где проверка явно указывает GRUB IA32. Для обычного BIOS этого файла нет.

## 5. Установи

На рабочем столе живой системы открой **«Установить FurrOS»**. Лапа проведёт по шагам и подскажет, если навести мышку на любой пункт:

1. **Привет** — язык установщика (русский, English, polski, español, Deutsch) и язык самой системы (любой из 51).
2. **Условия** — прочитай и прими.
3. **Проверка готовности** — интернет, режим загрузки, память, диск. Красный пункт останавливает установку, жёлтый только предупреждает. Нет интернета — подключись через значок сети в углу экрана.
4. **Регион** — часовой пояс и раскладки клавиатуры.
5. **Диск** — **«Весь диск»** (всё на нём сотрётся), **«Рядом с Windows»** или **«Свои разделы»**: размечаешь диск сам (кнопка «Открыть менеджер разделов») и выбираешь раздел для FurrOS и существующий раздел EFI — так удобно ставить рядом с Arch или другим Linux. Тут же можно выбрать Btrfs (рекомендуем: снимки системы и откат), шифрование и подкачку.
   При ручной установке Arch с шифрованием выдели под `/boot` отдельный раздел Linux размером от 2 ГиБ. Не выбирай для этого существующий EFI-раздел Windows.
6. **Рабочий стол** — если сомневаешься, бери **KDE Plasma**. Xfce, MATE и Deepin пока помечены «Экспериментальная».
7. **Ядро и приложения** — выбери ядро для обычной загрузки, браузер и наборы программ. Установщик Arch Lite и Offline добавляет Linux, Zen, LTS и CachyOS. Проверь выбор на итоговом экране. Остальные ядра будут доступны в меню загрузчика.
8. **Оформление** — обои (есть анимированные) и мелочи вроде «Школы Лапы» при первом входе.
9. **Аккаунт** — имя, имя пользователя латиницей и пароль. Пароль нужен для входа и для `sudo`, не забудь его.
10. **Итог** — проверь всё, особенно диск, и нажми **«Установить»**. После этого назад дороги нет.

Если нет подключения к сети, запусти образ Offline и на шаге «Рабочий стол» выбери **«Установить без интернета (Xfce)»**. Можно выбрать любое из четырёх ядер. Дополнительные приложения и драйверы можно установить после первого входа.

При онлайн-установке мастер сначала пробует скачать и проверить базовые пакеты в Live. Если для них мало места, мастер предложит скачать их на целевой диск **после разметки**. При ненадёжной связи откажись до записи и загрузи Offline. После согласия оставь компьютер подключённым к питанию и сети. При обрыве связи восстанови её и повтори загрузку в том же окне. После перезагрузки продолжение с этого места не гарантируется.

Дождись сообщения об успешном завершении и перезагрузи компьютер. Извлеки флешку перед следующей загрузкой.

## 6. После установки

- Если приостанавливал BitLocker, загрузи Windows и проверь защиту диска в панели управления. При необходимости нажми «Возобновить защиту». Сохрани ключ восстановления и проверь загрузку обеих систем.
- Тебя встретит Данёк, а потом Лапа покажет, где что, в **«Школе Лапы»**.
- `furros-update --check` считает обновления pacman. Команда `furros-update` также обновляет AUR и Flatpak при наличии yay и Flatpak.
- Для входа с другого устройства открой **«Настроить удалённый доступ (SSH)»** в приветствии или в меню приложений. Вставь публичный ключ клиента из файла `.pub`, укажи доверенный адрес или подсеть и подтверди запуск. Для мастера нужен активный UFW с запретом входящих соединений по умолчанию.
- Если обновление прервалось, сохрани вывод и журнал `/var/log/pacman.log`. Проверь свободное место и сеть. При сбое загрузки попробуй запасное ядро в GRUB или Live USB. Для отката нужен ранее созданный снимок Btrfs.

## Если что-то пошло не так

- **Приложения из Discover** — уточни источник приложения. Для Flatpak открой «Диагностика» → «Проверить приложения Flatpak» в Control Center или выполни `furros-report --apps` без sudo. Если видишь `temporary`, сохрани важные файлы на постоянном носителе и повтори проверку после обычной загрузки FurrOS. Старый снимок может содержать другой набор системных приложений и сред запуска.
- **Проверка загрузки в 1.0-beta5** — выполни `furros-report --boot` в Live и ещё раз после установки. Сравни ядро и драйверы. `driver=unbound` означает, что к устройству сейчас не привязан драйвер. `wifi no-interface` означает, что система не видит интерфейс Wi-Fi. До разметки диска проверь кабель или USB-модем, если для установки нужен интернет. Команда работает без sudo и показывает результат только в терминале.
- **Чёрный экран после установки** — попробуй «Безопасную графику» в меню установленной системы или переключись в консоль клавишами **Ctrl+Alt+F3**. Войди под своей учётной записью и выполни `furros-drivers --display-report`. Если в отчёте указана несовместимость Xorg и NVIDIA, на FurrOS Arch проверь доступные варианты командой `furros-drivers --repair-x11 --check`. Сохрани результат перед изменением пакетов.
- **Windows просит ключ BitLocker**, когда выбираешь её в меню FurrOS — введи ключ или запускай Windows через загрузочное меню компьютера (F8, F11 или F12).
- **Нет нужного пункта в меню загрузки / не грузится** — заходи в [Discord](https://discord.gg/ZA3GuBYKwG): там отвечают Лапа и команда.

---

# 🐾 How to install FurrOS 1.0-beta5

> ⚠️ This is a beta. **Back up your important files** to another drive or the cloud before installing.

## What you need

| | Minimum | Better |
|---|---|---|
| Computer | 64-bit (x86_64), UEFI or old BIOS | UEFI |
| Memory (RAM) | 2 GB | 4 GB or more (with 2–4 GB pick a light desktop: Xfce, LXQt) |
| Disk space | 20 GiB | 50 GB or more |
| USB stick | 4 GB for Lite, 8 GB for Offline (everything on it is erased) | — |
| Internet | required for Lite. Offline installs Xfce and Firefox without a connection | cable for Lite |

## 1. Prepare a 1.0-beta5 kit

If you already use FurrOS Arch, start with the [upgrade and migration guide](tools/migration/README.md).

On Windows, get `FurrOS-Downloader-beta5-1.2.2.exe` from the [download page](https://furros.xyz/en/download/). The wizard downloads your chosen image and helps you boot Live on this PC or write a USB drive. It uses a **SignPath test signature**. Windows may show an untrusted publisher warning. You can check the downloaded file on the same page.

If you only need an ISO, expand the image list below the wizard button.

- **Lite** · `furros-1.0-beta5-x86_64.iso` requires internet access during installation.
- **Offline** · `furros-offline-1.0-beta5-x86_64.iso` includes Xfce and Firefox for installation without internet.

You can also write the ISO to a USB drive with another trusted utility.

Put one ISO, the EXE and their corresponding `.sha256` files in a separate folder. Open a terminal there. Stop on any mismatch. Verify authenticity separately using the `.sig` files and an independently confirmed FurrOS public key.

Linux

~~~bash
sha256sum --check ./*.iso.sha256 ./*.exe.sha256
~~~

Windows PowerShell

~~~powershell
$files = @(Get-ChildItem -File | Where-Object { $_.Extension -in '.iso', '.exe' })
if (@($files | Where-Object Extension -eq '.iso').Count -ne 1 -or
    @($files | Where-Object Extension -eq '.exe').Count -ne 1) { throw 'Expected one ISO and one EXE' }
foreach ($file in $files) {
    $line = Get-Content -LiteralPath ($file.FullName + '.sha256') -Raw -ErrorAction Stop
    if ($line.TrimEnd() -notmatch '^([0-9a-f]{64}) [ *]([a-z0-9_.-]+\.(iso|exe))$' -or
        $Matches[2] -cne $file.Name) { throw 'Check the file name and its .sha256 file' }
    if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash -ne $Matches[1]) {
        throw "SHA-256 mismatch for $($file.Name)"
    }
    "OK  $($file.Name)"
}
~~~

On Windows, open the EXE next to the ISO and select “Check ISO”. Make sure the intended USB stick is selected. Writing the image erases all data on it.

**Without a USB drive.** In the Full or portable online installer, choose a matching ISO from any folder. After verification, choose to start Live on this PC. This requires Windows x64 in UEFI mode, a single internal GPT disk, an unencrypted NTFS system volume, Secure Boot disabled and at least 8 GiB of RAM. If Offline does not fit in usable memory, try Lite with an internet connection or write a USB drive. Save your work. Wait for preparation to finish, then confirm the restart separately. Once Live starts, continue to the installer settings.

## 2. Write the USB stick

Check the USB drive model and capacity in the writer. Wait for the write and read-back verification to finish. If using **Rufus**, choose **DD** mode when prompted. On another operating system you can write the full ISO using **balenaEtcher**.

## 3. Prepare the computer

- Check the boot mode. Installing alongside Windows requires UEFI. If BitLocker is enabled, save the recovery key away from the computer before changing firmware settings. FurrOS requires Secure Boot to be off.
- **To keep Windows** (UEFI mode only), boot Windows first and:
  1. For BitLocker volumes, free space in Windows. Press Win+X, open Disk Management, right-click C: and choose Shrink Volume. Leave the space unallocated. Allow at least 20 GiB and more for additional software.
  2. The installer can shrink an unencrypted NTFS volume only within the available limit. If this is too little, check the volume in Windows. Verify the target disk and size before confirming.
  3. When you finish preparing the Windows partitions, save your files and fully shut down Windows with `shutdown /s /t 0`.

## 4. Boot from the USB stick

Plug in the stick and press the boot menu key when you switch the computer on. Usually this is **F12**, **F11**, **F8** or **Esc**. Select the stick. If it is missing, try another USB port and check the firmware boot settings.

Try the first entry. If the wizard fails to appear and installation has not started, restart and try another entry. Available options depend on the image.

- **Software graphics (KMS)** keeps the display driver and renders on the CPU.
- **Safe graphics** disables kernel mode setting. On older BIOS machines, the **800×600** entry requests a display mode from the firmware. If the mode is unavailable, try KMS or the text console.
- **Recovery console** opens a text console without a desktop. Run `furros-live-report` and review the output before sharing it with support.
- **LTS kernel** changes the kernel for this Live session only. Choose the installed system's kernel in the wizard.

> **Stop before partitioning on 32-bit UEFI.** Even if Live boots, check which bootloader the installer selected for your firmware. Run `cat /sys/firmware/efi/fw_platform_size` in Live. If it prints `32`, only continue with an image whose readiness check explicitly lists GRUB IA32. On a legacy BIOS machine there is no such file.

## 5. Install

On the live desktop open **«Install FurrOS»**. Lapa guides you through each step and explains any item you hover with the mouse:

1. **Welcome** — the installer language (Русский, English, polski, español, Deutsch) and the system language (any of 51).
2. **Terms** — read and accept.
3. **Readiness check** — internet, boot mode, memory, disk. A red item stops the install, a yellow one only warns. No internet? Connect with the network icon in the screen corner.
4. **Region** — time zone and keyboard layouts.
5. **Disk** — **«Whole disk»** (everything on it is erased), **«Next to Windows»** or **«Your own partitions»**: you partition the disk yourself (the «Open the partition manager» button) and pick a partition for FurrOS and an existing EFI partition — handy next to Arch or another Linux. Here you also choose Btrfs (recommended: system snapshots and rollback), encryption and swap.
   For a manual encrypted Arch installation, use a separate Linux partition of at least 2 GiB for `/boot`. Keep the existing Windows EFI partition separate.
6. **Desktop** — if unsure, take **KDE Plasma**. Xfce, MATE and Deepin are still marked «Experimental».
7. **Kernel & apps** — pick the default kernel, a browser and any app bundles. New Arch Lite and Offline installations include Linux, Zen, LTS and CachyOS. Check the default on the summary screen. You can start any of the others from the boot menu.
8. **Look** — wallpapers (animated ones too) and small things like opening Lapa's School at first login.
9. **Account** — your name, a Latin-letters user name and a password. You need the password to log in and for `sudo`, don't forget it.
10. **Summary** — check everything, especially the disk, and press **«Install»**. There's no way back after that.

If you have no internet connection, boot the Offline image and select **Install without internet (Xfce)** on the Desktop page. All four kernels are available. You can add optional apps and vendor drivers after first boot.

During online installation the wizard first tries to download and verify the base packages in Live. If space is tight it may ask to download them to the destination **after partitioning**. With an unreliable connection, decline before the write and boot Offline. If you accept, keep power and network connected. If the connection drops, reconnect and retry in the same window. You may lose the ability to resume if you reboot.

Wait for the success message, restart and remove the stick before the next boot.

## 6. After installing

- If you suspended BitLocker, boot Windows and check protection in Control Panel. Select Resume protection if needed. Keep your recovery key and verify both systems boot.
- Danyok greets you, then Lapa shows you around in **Lapa's School**.
- `furros-update --check` counts pacman updates. `furros-update` also updates AUR and Flatpak when yay and Flatpak are installed.
- To connect from another device, open **Set up remote access (SSH)** from the welcome screen or the app menu. Paste the client's public key from a `.pub` file, enter a trusted address or subnet, and confirm. The wizard needs an active UFW firewall with incoming traffic denied by default.
- After an interrupted update, save the output and `/var/log/pacman.log`. Check free space and connectivity. If boot fails, try the fallback kernel in GRUB or a live USB. Btrfs rollback requires an existing snapshot.

## If something goes wrong

- **Apps from Discover** — check the app source. For Flatpak, open Diagnostics → Check Flatpak apps in Control Center or run `furros-report --apps` without sudo. If the report says `temporary`, save your files to persistent storage and repeat the check after a normal FurrOS boot. An older snapshot can contain a different selection of system apps and runtimes.
- **Boot check in 1.0-beta5** — run `furros-report --boot` in the live session and again after installation. Compare the kernel and drivers. `driver=unbound` means the device has no driver bound to it. `wifi no-interface` means no Wi-Fi interface was detected. If the install needs internet access, test a wired connection or USB tethering before partitioning. The command runs without sudo and prints only to the terminal.
- **Black screen after installing** — try Safe graphics in the installed system's boot menu or press **Ctrl+Alt+F3** for a text console. Log in and run `furros-drivers --display-report`. If it reports an Xorg and NVIDIA mismatch on FurrOS Arch, run `furros-drivers --repair-x11 --check` to see the available options. Save the output before changing packages.
- **Windows asks for the BitLocker key** when you pick it in the FurrOS menu — enter the key, or start Windows from the computer's boot menu (F8, F11 or F12).
- **A boot menu entry is missing / it won't boot** — join our [Discord](https://discord.gg/ZA3GuBYKwG): Lapa and the team answer there.
