
// Appended to each locale's levels file by the Ubuntu image builder.
;(function () {
  const translations = {
    ru: [
      "На Ubuntu программы из репозиториев устанавливает APT. Сначала обнови список пакетов, затем найди нужную программу. Перед подтверждением проверь список изменений.",
      "Команда furros-update обновляет пакеты через APT, затем приложения Flatpak, если он установлен. Команда apt update только обновляет список доступных пакетов.",
      "Какая команда обновляет список пакетов?", "Какая команда удаляет GIMP?",
      "Очистить кэш скачанных пакетов", "Примеры для Arch. На Ubuntu смотри главы об установке программ и обновлениях.",
      "Проверь, откуда будет установлен пакет и какая версия доступна. Сравни зависимости и список файлов установленного пакета.",
    ],
    en: [
      "On Ubuntu, APT installs software from repositories. Refresh the package index, then search for the app. Review the changes before confirming.",
      "furros-update upgrades APT packages and then Flatpak apps if Flatpak is installed. apt update only refreshes the package index.",
      "Which command refreshes the package index?", "Which command removes GIMP?",
      "Clear the downloaded package cache", "Arch examples. On Ubuntu, see the chapters on installing apps and updates.",
      "Check the package source and candidate version. Compare dependencies and the files installed by the package.",
    ],
    pl: [
      "W Ubuntu APT instaluje programy z repozytoriów. Odśwież listę pakietów, wyszukaj program i sprawdź zmiany przed zatwierdzeniem.",
      "furros-update aktualizuje pakiety przez APT, a potem aplikacje Flatpak, jeśli Flatpak jest zainstalowany. apt update tylko odświeża listę pakietów.",
      "Które polecenie odświeża listę pakietów?", "Które polecenie usuwa GIMP?",
      "Wyczyść pamięć podręczną pobranych pakietów", "Przykłady dla Arch. W Ubuntu zobacz rozdziały o instalacji i aktualizacjach.",
      "Sprawdź źródło i dostępną wersję pakietu. Porównaj zależności i pliki zainstalowane przez pakiet.",
    ],
    es: [
      "En Ubuntu, APT instala programas desde los repositorios. Actualiza el índice, busca la aplicación y revisa los cambios antes de confirmar.",
      "furros-update actualiza los paquetes con APT y luego las aplicaciones Flatpak si tienes Flatpak. apt update solo actualiza el índice de paquetes.",
      "¿Qué comando actualiza el índice de paquetes?", "¿Qué comando elimina GIMP?",
      "Limpiar la caché de paquetes descargados", "Ejemplos para Arch. En Ubuntu consulta los capítulos de instalación y actualizaciones.",
      "Comprueba el origen y la versión candidata del paquete. Compara las dependencias y los archivos instalados.",
    ],
  };
  Object.keys(translations).forEach(lang => {
    const c = window.CONTENT[lang];
    if (!c || !c.levels || c.apt) return;
    c.apt = true;
    const [intro, upgrade, indexQuestion, removeQuestion, clean, arch, details] = translations[lang];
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
    c.term.ynHint = c.term.ynHint.replace(/pacman/gi, "APT");
    packages.intro = "APT · Flatpak";
    const first = packages.lessons[0];
    first.title = "APT";
    first.blocks = [{ p: intro }, { cmd: "sudo apt update" }, { cmd: "apt search gimp" },
      { cmd: "apt show gimp" }, { cmd: "sudo apt install gimp" }, { cmd: "sudo apt remove gimp" }];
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
    regular.blocks = [{ p: upgrade }, { cmd: "furros-update" }, { tip: note }, snapshot,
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
    // Keep Arch-specific reference material identifiable in the shared course.
    const all = c.chapters.concat(c.levels.pixie.chapters, c.levels.danyok.chapters);
    const archOnly = /\b(pacman|yay|AUR|arch-chroot|makepkg|mkinitcpio|paccache|reflector)\b/i;
    all.forEach(ch => {
      if (ch.id === "p-aur") ch.title = "Arch · " + ch.title;
      ch.lessons.forEach(lesson => {
        if (!archOnly.test(JSON.stringify(lesson.blocks))) return;
        lesson.blocks.unshift({ warn: arch });
        lesson.blocks.forEach(b => { if (b.cmd && archOnly.test(b.cmd)) b.noRun = true; });
      });
    });
  });
})();
