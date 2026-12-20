
// Appended to each locale's levels file by the Ubuntu image builder.
;(function () {
  const translations = {
    ru: [
      "На Ubuntu программы из репозиториев устанавливает APT. Сначала обнови список пакетов, затем найди нужную программу. Перед подтверждением проверь список изменений.",
      "Команда furros-update обновляет пакеты через APT, затем приложения Flatpak, если он установлен. Команда apt update только обновляет список доступных пакетов.",
      "Какая команда обновляет список пакетов?", "Какая команда удаляет GIMP?",
      "Очистить кэш скачанных пакетов",
      "Проверь, откуда будет установлен пакет и какая версия доступна. Сравни зависимости и список файлов установленного пакета.",
      "После установки без интернета часть приложений может ждать в очереди Flathub. Подключись к сети. В разделе «Приложения» можно повторить загрузку.",
      "Xfce и KDE Plasma доступны без сети. Для Niri и COSMIC понадобится интернет и подключение дополнительного репозитория. Сначала проверь источник.",
    ],
    en: [
      "On Ubuntu, APT installs software from repositories. Refresh the package index, then search for the app. Review the changes before confirming.",
      "furros-update upgrades APT packages and then Flatpak apps if Flatpak is installed. apt update only refreshes the package index.",
      "Which command refreshes the package index?", "Which command removes GIMP?",
      "Clear the downloaded package cache",
      "Check the package source and candidate version. Compare dependencies and the files installed by the package.",
      "After an offline installation, some apps may be waiting in the Flathub queue. Connect to the internet. You can retry the download in Apps.",
      "Xfce and KDE Plasma are available offline. Niri and COSMIC require an internet connection and an additional repository. Check its source first.",
    ],
    pl: [
      "W Ubuntu APT instaluje programy z repozytoriów. Odśwież listę pakietów, wyszukaj program i sprawdź zmiany przed zatwierdzeniem.",
      "furros-update aktualizuje pakiety przez APT, a potem aplikacje Flatpak, jeśli Flatpak jest zainstalowany. apt update tylko odświeża listę pakietów.",
      "Które polecenie odświeża listę pakietów?", "Które polecenie usuwa GIMP?",
      "Wyczyść pamięć podręczną pobranych pakietów",
      "Sprawdź źródło i dostępną wersję pakietu. Porównaj zależności i pliki zainstalowane przez pakiet.",
      "Po instalacji bez internetu część aplikacji może czekać w kolejce Flathub. Połącz się z siecią. Pobieranie możesz ponowić w sekcji Aplikacje.",
      "Xfce i KDE Plasma są dostępne bez sieci. Niri i COSMIC wymagają połączenia z internetem i dodatkowego repozytorium. Najpierw sprawdź jego źródło.",
    ],
    es: [
      "En Ubuntu, APT instala programas desde los repositorios. Actualiza el índice, busca la aplicación y revisa los cambios antes de confirmar.",
      "furros-update actualiza los paquetes con APT y luego las aplicaciones Flatpak si tienes Flatpak. apt update solo actualiza el índice de paquetes.",
      "¿Qué comando actualiza el índice de paquetes?", "¿Qué comando elimina GIMP?",
      "Limpiar la caché de paquetes descargados",
      "Comprueba el origen y la versión candidata del paquete. Compara las dependencias y los archivos instalados.",
      "Tras una instalación sin conexión, algunas aplicaciones pueden quedar en la cola de Flathub. Conéctate a internet. Puedes reintentar la descarga en Aplicaciones.",
      "Xfce y KDE Plasma están disponibles sin conexión. Niri y COSMIC requieren conexión a internet y un repositorio adicional. Comprueba primero su origen.",
    ],
    de: [
      "Unter Ubuntu installiert APT Programme aus Repositories. Aktualisiere den Paketindex, suche das Programm und prüfe die Änderungen vor der Bestätigung.",
      "furros-update aktualisiert APT-Pakete und danach Flatpak-Programme, falls Flatpak installiert ist. apt update aktualisiert nur den Paketindex.",
      "Welcher Befehl aktualisiert den Paketindex?", "Welcher Befehl entfernt GIMP?",
      "Den Cache heruntergeladener Pakete leeren",
      "Prüfe die Paketquelle und die verfügbare Version. Vergleiche die Abhängigkeiten und die vom Paket installierten Dateien.",
      "Nach einer Installation ohne Internet warten manche Programme womöglich in der Flathub-Warteschlange. Verbinde dich mit dem Internet. Den Download kannst du im Bereich «Programme» wiederholen.",
      "Xfce und KDE Plasma sind offline verfügbar. Niri und COSMIC brauchen eine Internetverbindung und ein zusätzliches Repository. Prüfe zuerst seine Quelle.",
    ],
  };
  Object.keys(translations).forEach(lang => {
    const c = window.CONTENT[lang];
    if (!c || !c.levels || c.apt) return;
    c.apt = true;
    const [intro, upgrade, indexQuestion, removeQuestion, clean, details, queue, desktops] = translations[lang];
    const chapter = id => c.chapters.find(ch => ch.id === id);
    const hello = chapter("hello");
    hello.intro = hello.intro.replace("Arch", "Ubuntu");
    const base = hello.quiz[0];
    base.a[base.ok] = base.a[base.ok].replace("Arch Linux", "Ubuntu");
    base.why = base.why.replace("Arch Linux", "Ubuntu");
    const start = hello.lessons[0].blocks;
    start[1].p = base.why + " " + intro;
    start[2].lapa = start[2].lapa.replace("17 ", "");
    start.find(b => b.table).table.rows.forEach(row => {
      row[1] = row[1].replace("sudo pacman -Syu", "furros-update");
    });
    const blocks = id => chapter(id).lessons.reduce((all, lesson) => all.concat(lesson.blocks), []);
    const packages = chapter("packages");
    const updates = chapter("updates");
    const snapshot = blocks("security").find(b => b.cmd === "sudo snapper -c root list");
    const commands = ["apt search cowsay", "sudo apt install cowsay", null, "furros-update", "sudo apt remove cowsay"];
    c.missions.packages = c.missions.packages.map((line, i) =>
      commands[i] ? line.replace(/<code>.*<\/code>/, "<code>" + commands[i] + "</code>") : line);
    c.term.help = c.term.help.replace("pacman", "apt").replace("treat", "furros-update");
    packages.intro = "APT · Flatpak";
    const first = packages.lessons[0];
    const guides = first.blocks.filter(b => b.cmd && b.cmd.startsWith("furros-control-center --section "));
    first.title = "APT";
    first.blocks = [{ p: intro }, { cmd: "sudo apt update" }, { cmd: "apt search gimp" },
      { cmd: "apt show gimp" }, { cmd: "sudo apt install gimp" }, { cmd: "sudo apt remove gimp" },
      ...guides, { tip: queue }, { tip: desktops }];
    const flatpak = packages.lessons[2];
    flatpak.title = "Flatpak";
    flatpak.blocks = flatpak.blocks.filter(b => b.cmd && b.cmd.startsWith("flatpak ") || b.p && b.p.includes("flathub.org"));
    packages.quiz = [
      { q: packages.quiz[0].q, a: ["apt search firefox", "sudo apt install firefox", "apt show firefox"], ok: 1 },
      { q: packages.quiz[1].q, a: ["furros-update", "sudo apt update", "apt list"], ok: 0 },
      { q: indexQuestion, a: ["apt search gimp", "sudo apt update", "apt show gimp"], ok: 1 },
      { q: removeQuestion, a: ["sudo apt remove gimp", "apt search gimp", "apt show gimp"], ok: 0 },
    ];
    const note = blocks("rescue").find(b => b.cmd === snapshot.cmd).note;
    const regular = updates.lessons[0];
    const center = regular.blocks.find(b => b.cmd === "furros-control-center --section updates");
    regular.blocks = [{ p: upgrade }, { cmd: "furros-update" }, center, { tip: note }, snapshot,
      { ul: regular.blocks.find(b => b.ul).ul.slice(1, 3).map(s => s.replace(/\s*\([^)]*<code>linux<\/code>[^)]*\)/, "")) }];
    updates.lessons[1].blocks = [{ cmd: "sudo apt clean", note: clean }];
    updates.quiz[2] = { q: indexQuestion, a: ["sudo apt update", "apt list", "apt search gimp"], ok: 0 };
    const final = chapter("final");
    final.quiz.forEach(q => {
      if (/Arch/.test(q.q)) {
        q.q = q.q.replace(/Arch[a]?/, "Ubuntu");
        q.a[q.ok] = "help.ubuntu.com";
        delete q.why;
      }
    });
    const advanced = c.levels.pixie.chapters.find(ch => ch.id === "p-pacman");
    advanced.title = "APT · dpkg";
    advanced.badge = "⚡ APT";
    advanced.intro = details;
    advanced.lessons = [{ title: "APT", blocks: ["apt policy bash", "apt depends bash", "dpkg -L bash", "dpkg -S /usr/bin/apt"].map(cmd => ({ cmd })) }];
    advanced.quiz = [packages.quiz[2], packages.quiz[3]];
    // Keep progress identifiers stable, including old chapter IDs in saved profiles.
    const all = c.chapters.concat(c.levels.pixie.chapters, c.levels.danyok.chapters);
    const get = id => all.find(ch => ch.id === id);
    const lesson = (id, index = 0) => get(id).lessons[index];
    const content = (id, index = 0) => lesson(id, index).blocks;
    const t = (ru, en, pl, es, de) => ({ ru, en, pl, es, de })[lang];
    const command = (cmd, note) => note ? { cmd, noRun: true, note } : { cmd, noRun: true };
    const question = (q, ok, ...a) => ({ q, a, ok });
    const studio = "furros-control-center --section ";
    const docs = "<a href='https://help.ubuntu.com/'>help.ubuntu.com</a>";
    const session = t("Выбери рабочий стол в центре управления. После установки выйди из сеанса и выбери окружение на экране входа.",
      "Pick a desktop in Control Center. After installation, sign out and choose the session at the login screen.",
      "Wybierz pulpit w centrum sterowania. Po instalacji wyloguj się i wybierz sesję na ekranie logowania.",
      "Elige un escritorio en el centro de control. Una vez instalado, cierra sesión y elígelo en la pantalla de acceso.", "Wähle im Kontrollzentrum einen Desktop. Melde dich nach der Installation ab und wähle die Sitzung auf dem Anmeldebildschirm.");
    c.ui.q_update_d = t("Обновить пакеты APT и приложения Flatpak. Для снимков нужен профиль Snapper на Btrfs.",
      "Update APT packages and Flatpak apps. Snapshots require a Snapper profile on Btrfs.",
      "Zaktualizuj pakiety APT i aplikacje Flatpak. Migawki wymagają profilu Snapper na Btrfs.",
      "Actualiza los paquetes APT y las aplicaciones Flatpak. Para las instantáneas necesitas un perfil de Snapper en Btrfs.", "APT-Pakete und Flatpak-Programme aktualisieren. Snapshots brauchen ein Snapper-Profil unter Btrfs.");
    c.ui.q_firewall_d = t("Проверь, активен ли UFW и какие правила действуют.",
      "Check whether UFW is active and review its rules.", "Sprawdź stan i reguły UFW.",
      "Comprueba si UFW está activo y revisa sus reglas.", "Prüfe, ob UFW aktiv ist, und sieh dir die Regeln an.");
    for (const key of ["lvlIntro_pixie", "diplomaText_pixie"]) {
      c.ui[key] = c.ui[key].replace(/\bAUR\b/g, "APT");
    }
    const desktopPage = content("desktop");
    desktopPage.find(b => b.lapa && b.lapa.includes("pacman")).lapa =
      session + " <code>" + studio + "desktops</code>";
    const security = content("security");
    security[security.findIndex(b => b.cmd === "sudo ufw status verbose") - 1] = { p: c.ui.q_firewall_d };
    security[security.length - 1] = { tip: t(
      "Примеры с портом относятся к серверу игры. Открывай порт только на время работы нужной службы.",
      "The port examples are for a game server. Open a port only while you need the service.",
      "Przykłady z portem dotyczą serwera gry. Otwieraj port tylko na czas działania potrzebnej usługi.",
      "El ejemplo del puerto es para un servidor de juegos. Abre el puerto solo cuando necesites el servicio.", "Die Port-Beispiele gelten für einen Spieleserver. Öffne einen Port nur, solange du den Dienst brauchst.") };
    const backup = content("security", 1);
    backup[backup.length - 1] = { tip: t(
      "Для копий домашних файлов подойдёт Pika Backup из Flathub. Храни хотя бы одну копию на другом диске.",
      "Try Pika Backup from Flathub for personal files. Keep at least one copy on a different drive.",
      "Do kopii plików domowych możesz użyć Pika Backup z Flathub. Zachowaj kopię na innym dysku.",
      "Prueba Pika Backup de Flathub para tus archivos. Guarda al menos una copia en otro disco.", "Für persönliche Dateien probiere Pika Backup aus Flathub. Bewahre mindestens eine Kopie auf einem anderen Datenträger auf.") };
    const games = content("games");
    const steam = games.findIndex(b => b.cmd === "sudo pacman -S steam");
    games[steam] = command(studio + "apps", "Steam · Flathub");
    const tiling = content("tiling", 3);
    const hypr = tiling.findIndex(b => b.cmd && b.cmd.includes("pacman"));
    tiling[hypr] = command(studio + "desktops", session);
    const repair = content("rescue", 2);
    const snap = repair.find(b => b.cmd === "sudo snapper -c root list");
    const recoveryIntro = t(
      "Проверь файловую систему и точки монтирования. Снимки доступны только с настроенным Snapper. Перед восстановлением сохрани личные файлы отдельно.",
      "Check the filesystem and mount points. Snapshots require a configured Snapper profile. Back up personal files separately before restoring.",
      "Sprawdź system plików i punkty montowania. Migawki wymagają skonfigurowanego Snappera. Przed przywracaniem skopiuj pliki osobiste na inny dysk.",
      "Comprueba el sistema de archivos y los puntos de montaje. Las instantáneas requieren Snapper configurado. Copia tus archivos personales antes de restaurar.", "Prüfe das Dateisystem und die Einhängepunkte. Snapshots brauchen ein eingerichtetes Snapper-Profil. Sichere persönliche Dateien vor dem Wiederherstellen separat.");
    lesson("rescue", 2).blocks = [{ p: recoveryIntro }, command("lsblk -f"), snap,
      command(studio + "recovery"), { p: docs }];
    get("rescue").quiz[2] = question(t("Как увидеть файловые системы разделов?", "How can you list partition filesystems?",
      "Jak wyświetlić systemy plików partycji?", "¿Cómo se ven los sistemas de archivos de las particiones?", "Wie listest du die Dateisysteme der Partitionen auf?"),
      1, "apt update", "lsblk -f", "uname -r");
    content("final").find(b => b.ul && b.ul.some(s => s.includes("wiki.archlinux.org"))).ul[0] = docs;

    const timer = content("p-systemd", 1);
    timer.find(b => b.p && b.p.includes("pacman")).p = t(
      "Таймеры systemd запускают службы по расписанию. Проверь время следующего запуска apt-daily.",
      "Systemd timers schedule services. Check when apt-daily will run next.",
      "Timery systemd uruchamiają usługi według harmonogramu. Sprawdź następny termin apt-daily.",
      "Los temporizadores de systemd programan servicios. Busca la próxima ejecución de apt-daily.", "Systemd-Timer starten Dienste nach Zeitplan. Prüfe, wann apt-daily als Nächstes läuft.");
    const find = content("p-find", 1);
    const fileSearch = "apt-file search libGL.so.1";
    find.splice(find.findIndex(b => b.cmd && b.cmd.includes("pacman -F")), 2,
      command("sudo apt install apt-file"), command("sudo apt update"), command(fileSearch,
        t("Найди пакет по имени файла, даже если пакет не установлен.", "Find a package by filename, even if it is not installed.",
          "Znajdź pakiet po nazwie pliku, nawet jeśli nie jest zainstalowany.", "Busca un paquete por archivo aunque no esté instalado.", "Finde ein Paket anhand des Dateinamens, auch wenn es nicht installiert ist.")));
    const who = get("p-users").quiz[2];
    who.q = t("Какая группа в FurrOS на Ubuntu даёт право выполнять sudo?", "Which group grants sudo on FurrOS for Ubuntu?",
      "Która grupa daje uprawnienia sudo w FurrOS na Ubuntu?", "¿Qué grupo concede permisos de sudo en FurrOS sobre Ubuntu?", "Welche Gruppe gibt unter FurrOS für Ubuntu sudo-Rechte?");
    who.a[who.ok] = "sudo";
    content("p-archive")[2].note = "zstd · tar --zstd";
    const ppa = get("p-aur");
    ppa.title = t("Источники APT", "APT sources", "Źródła APT", "Orígenes de APT", "APT-Quellen");
    ppa.badge = "APT";
    ppa.intro = t("Узнай, откуда приходят обновления и какую версию выберет APT.",
      "Find out where updates come from and which version APT will choose.",
      "Sprawdź źródła aktualizacji i wersję wybraną przez APT.", "Averigua de dónde vienen las actualizaciones y qué versión elegirá APT.", "Finde heraus, woher Updates kommen und welche Version APT wählt.");
    ppa.lessons = [
      { title: "APT · " + t("Источники", "Sources", "Źródła", "Orígenes", "Quellen"), blocks: [
        { p: ppa.intro }, command("apt policy"), command("apt policy furros-branding"),
        { tip: t("Проверь установленную версию, кандидата на обновление и приоритет источника.",
          "Compare the installed version, the candidate and the source priority.",
          "Porównaj zainstalowaną wersję, kandydata i priorytet źródła.",
          "Compara la versión instalada, la candidata y la prioridad del origen.", "Vergleiche die installierte Version, den Kandidaten und die Priorität der Quelle.") }] },
      { title: "APT · " + t("Предпросмотр", "Preview", "Podgląd", "Vista previa", "Vorschau"), blocks: [
        command("ls /etc/apt/sources.list.d"), command("apt-get -s install gimp"),
        { tip: t("Флаг -s показывает план без установки. Проверь, что APT собирается добавить и удалить.",
          "The -s flag previews changes without installing. Review the planned additions and removals.",
          "Opcja -s pokazuje plan bez instalowania. Sprawdź, co APT doda i usunie.",
          "La opción -s simula los cambios. Revisa qué paquetes se añadirán o eliminarán.", "Das Flag -s zeigt Änderungen, ohne zu installieren. Prüfe, was hinzugefügt und entfernt werden soll.") }] },
    ];
    ppa.quiz = [question(t("Как посмотреть версию-кандидата?", "How do you see the candidate version?",
      "Jak sprawdzić wersję kandydującą?", "¿Cómo se comprueba la versión candidata?", "Wie siehst du die Kandidatenversion?"), 0, "apt policy gimp", "apt remove gimp", "uname -a"),
      question(t("Как посмотреть план установки?", "How do you preview installation?", "Jak wyświetlić plan instalacji?",
        "¿Cómo se simula la instalación?", "Wie siehst du eine Vorschau der Installation?"), 2, "dpkg -L gimp", "apt clean", "apt-get -s install gimp"),
      question(t("Где искать дополнительные источники?", "Where are additional sources stored?", "Gdzie są dodatkowe źródła?",
        "¿Dónde están los orígenes adicionales?", "Wo liegen zusätzliche Quellen?"), 1, "/home", "/etc/apt/sources.list.d", "/boot")];
    const boot = content("d-boot", 1);
    boot[2] = { p: t("Если система загружается через GRUB, после изменения его настроек используй <code>sudo update-grub</code>.",
      "If you boot with GRUB, run <code>sudo update-grub</code> after changing its settings.",
      "Jeśli używasz GRUB, po zmianie ustawień uruchom <code>sudo update-grub</code>.",
      "Si arrancas con GRUB, ejecuta <code>sudo update-grub</code> después de cambiar su configuración.", "Wenn du mit GRUB startest, führe nach Änderungen an seinen Einstellungen <code>sudo update-grub</code> aus.") };
    boot[4] = { p: t("Настройки initramfs находятся в /etc/initramfs-tools. Команда ниже обновляет уже созданные образы.",
      "Look in /etc/initramfs-tools for the configuration. This command updates existing images.",
      "Konfigurację znajdziesz w /etc/initramfs-tools. To polecenie aktualizuje istniejące obrazy.",
      "La configuración está en /etc/initramfs-tools. Este comando actualiza las imágenes existentes.", "Die Konfiguration findest du in /etc/initramfs-tools. Dieser Befehl aktualisiert vorhandene Abbilder.") };
    boot[5] = command("sudo update-initramfs -u -k all");
    const kernels = content("d-kernel");
    kernels[1] = { p: t("Сравни запущенное ядро и установленные пакеты. Пока не проверишь загрузку нового ядра, сохрани предыдущее рабочее.",
      "Compare the running kernel with installed packages. Keep the last working kernel until the new one boots successfully.",
      "Porównaj uruchomione jądro z pakietami. Zachowaj działające jądro do czasu sprawdzenia nowego.",
      "Compara el núcleo en uso con los paquetes. Conserva el anterior hasta comprobar que el nuevo arranca.", "Vergleiche den laufenden Kernel mit den installierten Paketen. Behalte den letzten funktionierenden Kernel, bis der neue erfolgreich startet.") };
    kernels[2] = command("dpkg -l 'linux-image-*'");
    get("d-kernel").quiz[0].q = t("Зачем сохранять предыдущее ядро?", "Why keep the previous kernel?",
      "Po co zachować poprzednie jądro?", "¿Para qué se conserva el núcleo anterior?", "Warum den vorherigen Kernel behalten?");
    const network = get("d-net");
    network.intro = "NetworkManager · DNS · UFW · WireGuard";
    const vpn = content("d-net", 1);
    vpn.splice(2, 6, command("sudo apt install wireguard-tools"),
      command("sudo wg show", t("Показывает состояние настроенных туннелей.", "Shows the status of configured tunnels.",
        "Pokazuje stan skonfigurowanych tuneli.", "Muestra el estado de los túneles configurados.", "Zeigt den Status der eingerichteten Tunnel.")));
    network.quiz[2] = question(t("Как проверить состояние WireGuard?", "How can you check WireGuard status?",
      "Jak sprawdzić stan WireGuard?", "¿Cómo se consulta el estado de WireGuard?", "Wie prüfst du den WireGuard-Status?"), 1,
      "sudo ufw status", "sudo wg show", "apt policy wireguard-tools");
    const gpu = content("d-gpu", 1);
    gpu[0] = { p: t("На ноутбуке проверь, какие видеокарты видит система. Выбор зависит от модели и установленного драйвера.",
      "See which graphics devices the laptop detects. GPU selection depends on hardware and drivers.",
      "Sprawdź wykryte karty graficzne. Wybór GPU zależy od sprzętu i sterowników.",
      "Comprueba qué tarjetas gráficas detecta el portátil. La selección depende del equipo y de los controladores.", "Sieh nach, welche Grafikgeräte der Laptop erkennt. Die GPU-Auswahl hängt von Hardware und Treibern ab.") };
    gpu[1] = command(studio + "drivers");
    gpu[3] = { say: recoveryIntro };
    get("d-gpu").quiz[2] = question(t("Где проверить драйверы?", "Where do you check drivers?",
      "Gdzie sprawdzisz sterowniki?", "¿Dónde puedes comprobar los controladores?", "Wo prüfst du Treiber?"), 0,
      studio + "drivers", "dpkg -L bash", "sudo apt clean");

    const build = get("d-pkg");
    build.title = t("Свой пакет .deb", "Your own .deb", "Własny pakiet .deb", "Tu propio paquete .deb", "Dein eigenes .deb");
    build.intro = t("Соберём пакет из текстового файла и проверим его без установки. Выполняй команды в одном терминале от своего пользователя.",
      "Build and inspect a package containing one text file without installing it. Use one terminal as your regular user.",
      "Zbuduj i sprawdź pakiet z plikiem tekstowym bez instalacji. Wykonaj polecenia w jednym terminalu jako zwykły użytkownik.",
      "Crea y revisa un paquete con un archivo de texto sin instalarlo. Usa la misma terminal como usuario normal.", "Baue ein Paket mit einer Textdatei und sieh es dir an, ohne es zu installieren. Nutze ein Terminal als normaler Benutzer.");
    build.lessons = [
      { title: "DEBIAN/control", blocks: [{ p: build.intro },
        command('work=$(mktemp -d) && cd "$work"'),
        command("mkdir -p lemon/DEBIAN lemon/usr/share/doc/lemon-example"),
        command("printf '%s\\n' 'Package: lemon-example' 'Version: 1.0' 'Architecture: all' 'Maintainer: Example <demo@example.org>' 'Description: Text file example' > lemon/DEBIAN/control"),
        command("echo Lemon > lemon/usr/share/doc/lemon-example/README")] },
      { title: "dpkg-deb", blocks: [command("dpkg-deb --root-owner-group --build lemon"),
        command("dpkg-deb --info lemon.deb"), command("dpkg-deb --contents lemon.deb"),
        { tip: t("Проверь поля Package, Version и путь к README. Для упражнения не нужны sudo и установка пакета.",
          "Check Package, Version and the README path. This exercise needs no sudo or installation.",
          "Sprawdź pola Package i Version oraz ścieżkę README. Nie potrzebujesz sudo ani instalacji pakietu.",
          "Comprueba Package, Version y la ruta de README. El ejercicio no necesita sudo ni instalación.", "Prüfe Package, Version und den Pfad der README. Für diese Übung brauchst du weder sudo noch eine Installation.") }] },
    ];
    build.quiz = [question(t("Где описание пакета?", "Where is the package description?", "Gdzie jest opis pakietu?",
      "¿Dónde se describe el paquete?", "Wo steht die Paketbeschreibung?"), 1, "README", "DEBIAN/control", "/etc/fstab"),
    question(t("Как проверить файлы?", "How do you inspect the files?", "Jak sprawdzić pliki?", "¿Cómo se revisan los archivos?", "Wie prüfst du die Dateien?"),
      0, "dpkg-deb --contents lemon.deb", "apt clean", "apt upgrade"),
    question(t("Как собрать пакет?", "How do you build the package?", "Jak zbudować pakiet?", "¿Cómo se crea el paquete?", "Wie baust du das Paket?"),
      2, "apt show lemon", "dpkg -L lemon", "dpkg-deb --root-owner-group --build lemon")];

    const verify = get("d-security");
    verify.intro = "LUKS · sudo · APT";
    const keys = lesson("d-security", 1);
    keys.title = t("Подписи APT", "APT signatures", "Podpisy APT", "Firmas de APT", "APT-Signaturen");
    keys.blocks = [
      { p: t("APT проверяет подпись метаданных репозитория и сверяет хеши пакетов. При ошибке подписи остановись и проверь источник и часы.",
        "APT verifies signed repository metadata and checks package hashes. If verification fails, stop and check the source and the clock.",
        "APT sprawdza podpis metadanych i sumy pakietów. Po błędzie sprawdź źródło i zegar.",
        "APT verifica las firmas de los metadatos y los hashes de los paquetes. Si falla, para y revisa el origen y la hora.", "APT prüft die Signatur der Repository-Metadaten und die Hashes der Pakete. Schlägt die Prüfung fehl, halte an und prüfe die Quelle und die Uhrzeit.") },
      command("timedatectl status"), command("apt policy furros-keyring"),
      command("dpkg -L furros-keyring"), command("sudo apt update")];
    verify.quiz[2] = question(t("Как проверить источники пакета?", "How do you check package origins?",
      "Jak sprawdzić źródła pakietu?", "¿Cómo se verifican los orígenes del paquete?", "Wie prüfst du die Herkunft von Paketen?"), 1,
      "apt clean", "apt policy furros-keyring", "uname -r");
    const emergency = get("d-rescue");
    emergency.intro = recoveryIntro;
    emergency.lessons[0].blocks[0] = { p: t(
      "Если APT занят, дождись окончания другого обновления. Не удаляй файлы блокировки. После прерывания проверь состояние пакетов.",
      "If APT is busy, wait for the other update to finish. Leave lock files alone. Check packages after an interruption.",
      "Jeżeli APT jest zajęty, zaczekaj na zakończenie aktualizacji. Nie usuwaj blokad. Po przerwaniu sprawdź stan pakietów.",
      "Si APT está ocupado, espera a que termine la otra actualización. Conserva los bloqueos. Revisa los paquetes tras una interrupción.", "Wenn APT beschäftigt ist, warte, bis das andere Update fertig ist. Lass Sperrdateien in Ruhe. Prüfe die Pakete nach einer Unterbrechung.") };
    emergency.lessons[0].blocks.splice(1, 0, command("sudo dpkg --audit"), command("apt-get -s --fix-broken install"));
    const rescue = lesson("d-rescue", 1);
    rescue.title = t("Диагностика", "Diagnostics", "Diagnostyka", "Diagnóstico", "Diagnose");
    rescue.blocks = [{ p: recoveryIntro }, command("journalctl -b -1 -p 3"), command("lsblk -f"),
      command("findmnt /"), command(studio + "recovery")];
    emergency.quiz[0] = question(t("Как проверить незавершённые установки?", "How can you check incomplete installs?",
      "Jak sprawdzić niedokończone instalacje?", "¿Cómo se comprueban las instalaciones incompletas?", "Wie prüfst du unvollständige Installationen?"), 0,
      "sudo dpkg --audit", "apt clean", "apt search dpkg");
    get("d-final").intro = "Git · FurrOS · " + t("Отчёты об ошибках", "Bug reports", "Zgłaszanie błędów", "Informes de errores", "Fehlerberichte");
    content("d-final", 1)[0].ul[2] = docs;
    const containers = content("d-containers");
    const podman = containers.find(b => b.cmd && b.cmd.includes("archlinux"));
    podman.cmd = "sudo apt install podman && podman run --rm -it docker.io/library/ubuntu:24.04 bash";
    podman.note = podman.note.replace("Arch", "Ubuntu");
    content("d-boot")[0].ol[1] = t(
      "В режиме UEFI FurrBoot показывает меню и запускает ядро с initramfs. Для BIOS установщик Ubuntu использует GRUB.",
      "In UEFI mode FurrBoot displays the menu and starts the kernel with its initramfs. On BIOS the Ubuntu installer uses GRUB.",
      "W trybie UEFI FurrBoot wyświetla menu i uruchamia jądro z initramfs. Dla BIOS instalator Ubuntu używa GRUB.",
      "En UEFI, FurrBoot muestra el menú e inicia el núcleo con initramfs. Con BIOS, el instalador de Ubuntu utiliza GRUB.", "Im UEFI-Modus zeigt FurrBoot das Menü und startet den Kernel mit seinem initramfs. Auf BIOS-Systemen nutzt der Ubuntu-Installer GRUB.");
    const modules = content("d-kernel", 1);
    modules[modules.length - 1] = { say: kernels[1].p };
    const graduation = get("d-final");
    graduation.quiz[2] = question(t("Где найти документацию Ubuntu?", "Where is Ubuntu documentation?",
      "Gdzie znaleźć dokumentację Ubuntu?", "¿Dónde está la documentación de Ubuntu?", "Wo gibt es die Ubuntu-Dokumentation?"),
      2, "/etc/hosts", "/usr/bin/env", "help.ubuntu.com");
    graduation.lessons[1].blocks[1] = { say: t(
      "Финиш! Ты прошёл путь от первой команды до сборки своего пакета. Вот твой лимон 🍋🎓",
      "You made it from your first command to building a package. Here's your lemon! 🍋🎓",
      "Od pierwszego polecenia do własnego pakietu. Oto twoja cytryna! 🍋🎓",
      "Desde tu primer comando hasta tu propio paquete. ¡Aquí tienes tu limón! 🍋🎓", "Du hast es vom ersten Befehl bis zum Bau eines Pakets geschafft. Hier ist deine Zitrone! 🍋🎓") };
    c.term.ynHint = t(
      "Внимательно посмотри, что изменит APT. В вопросе [Y/n] Enter означает согласие, в [y/N] — отказ.",
      "Review the proposed APT changes. Enter accepts [Y/n] and declines [y/N].",
      "Sprawdź plan zmian APT. Enter przy [Y/n] oznacza zgodę, a przy [y/N] odmowę.",
      "Revisa los cambios de APT. Intro acepta [Y/n] y rechaza [y/N].", "Prüfe die vorgeschlagenen APT-Änderungen. Enter bestätigt bei [Y/n] und lehnt bei [y/N] ab.");
    delete c.term.pacmanHelp;
    delete c.term.yaySandbox;

    // Shared lessons also have snippets in captions, quizzes and tables.
    // Replace complete invocations first, then the short forms in examples.
    const commandsForUbuntu = [
      [/archlinux\.org\/news/g, "ubuntu.com/blog"],
      [/archlinux\.org/g, "ubuntu.com"],
      [/sudo pacman -Syu/g, "furros-update"],
      [/sudo pacman -S openssh/g, "sudo apt install openssh-server"],
      [/systemctl enable --now sshd/g, "systemctl enable --now ssh"],
      [/systemctl reload sshd/g, "systemctl reload ssh"],
      [/journalctl -u sshd/g, "journalctl -u ssh"],
      [/sudo pacman -S qemu-desktop libvirt virt-manager dnsmasq edk2-ovmf swtpm/g,
        "sudo apt install qemu-system-x86 libvirt-daemon-system virt-manager dnsmasq-base ovmf swtpm"],
      [/sudo pacman -S btop lm_sensors nvtop iotop/g, "sudo apt install btop lm-sensors nvtop iotop"],
      [/sudo pacman -S compsize/g, "sudo apt install btrfs-compsize"],
      [/sudo pacman -S docker /g, "sudo apt install docker.io "],
      [/sudo pacman -S distrobox podman/g, "sudo apt install distrobox podman"],
      [/sudo pacman -S (pavucontrol|keepassxc|plocate|htop|ncdu|7zip|shellcheck|vulkan-tools)/g, "sudo apt install $1"],
      [/pacman -Qe/g, "apt-mark showmanual"],
      [/pacman -Qi/g, "apt show"],
      [/pacman -Q/g, "dpkg -l"],
      [/pacman -F libGL\.so\.1/g, fileSearch],
      [/pacman -Syu/g, "apt update"],
      [/^pacman$/, "apt"],
      [/\bwheel\b/g, "sudo"],
      [/\/run\/media\//g, "/media/"],
      [/\bzram-generator\b(?!\.conf)/g, "systemd-zram-generator"],
    ];
    const adapt = value => {
      if (typeof value === "string")
        return commandsForUbuntu.reduce((s, entry) => s.replace(entry[0], entry[1]), value);
      if (value && typeof value === "object") {
        Object.keys(value).forEach(key => { value[key] = adapt(value[key]); });
      }
      return value;
    };
    all.forEach(adapt);
  });
})();
