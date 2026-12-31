/* Lapa's School, levels 2 and 3: Pixie (a confident user) and Danyok (the system inside out). 14 chapters each. */
Object.assign(window.CONTENT.de.ui, {
  levelsTitle: "Stufen", level: "Stufe",
  levelsIntro: "Drei Lehrer, jeder schwieriger als der vorige. Lapa bringt dir bei, in FurrOS zu leben, Pixie, das System sicher zu beherrschen, Danyok, es bis zur letzten Schraube zu zerlegen.",
  lvl_lapa: "Lapa", lvl_pixie: "Pixie", lvl_danyok: "Danyok",
  diff_lapa: "Einsteiger", diff_pixie: "sicherer Anwender", diff_danyok: "Systemmeister",
  lvlIntro_lapa: "Der Desktop, Dateien, Terminal, Programme, Spiele und Erste Hilfe.",
  lvlIntro_pixie: "Pipes, Prozesse, Dienste, Datenträger, Netzwerk, SSH, das AUR und eigene Skripte.",
  lvlIntro_danyok: "Boot, Kernel, Btrfs, eigene Dienste, Container, VMs, Verschlüsselung und knallharte Reparaturen.",
  lvlHello_lapa: "Lapas Stufe 🐾", lvlHello_pixie: "Yo, ich bin Pixie. Jetzt unterrichte ich 🖤", lvlHello_danyok: "Hey. Ich bin Danyok, und ich habe eine Zitrone 🍋",
  lvlText_lapa: "Die Grundlagen: wie du in FurrOS ohne Angst lebst. Fang hier an, wenn Linux neu für dich ist.",
  lvlText_pixie: "Lapa hat dir beigebracht, das Terminal nicht zu fürchten. Ich bringe dir bei, es zu beherrschen: Befehle verketten, alles finden, Prozesse und Dienste verwalten, per SSH auf andere Computer springen und eigene Skripte schreiben. Es wird etwas schwieriger, aber danach schaffst du in einer Minute, was früher eine Stunde gedauert hat.",
  lvlText_danyok: "Die letzte Stufe. Wir gehen ins Innere: wie das System bootet, was der Kernel tut, wie Btrfs und systemd funktionieren, wie man ein eigenes Paket baut, einen Container und eine VM startet, einen Datenträger verschlüsselt und das System von den Toten erweckt. Lass dir Zeit und probiere Dinge in einer VM oder mit einem frischen Snapshot aus.",
  lvlFirst: "Wir empfehlen, zuerst die Stufe „{0}“ abzuschließen. Aber wenn du dich sicher fühlst, leg einfach los.",
  says_pixie: "Pixie sagt", says_danyok: "Danyok sagt",
  nextLevel: "Weiter: {0}",
  diplomaTitle_pixie: "Pixies Diplom 🎓", diplomaText_pixie: "Du hast die Stufe des sicheren Anwenders abgeschlossen: Pipes, Prozesse, Dienste, Datenträger, Netzwerk, SSH, das AUR und Skripte. Das Terminal arbeitet jetzt für dich, nicht umgekehrt. Pixie ist zufrieden 🖤",
  diplomaTitle_danyok: "Danyoks Diplom 🎓🍋", diplomaText_danyok: "Du hast alle drei Stufen von Lapas Schule abgeschlossen. Boot, Kernel, Btrfs, systemd, Pakete, Container, Verschlüsselung und Reparaturen gehören jetzt dir. Du bist offiziell ein FurrOS-Meister. Nimm eine Zitrone 🍋",
});

window.CONTENT.de.levels = {
  pixie: { chapters: [
    {
      id: "p-shell", mood: "wave", badge: "⚡ Bash-Kenner", title: "Tiefer in Bash",
      intro: "Pfade, Platzhalter, Variablen, Aliase und deine ~/.bashrc.",
      lessons: [
        { title: "Pfade und Platzhalter", blocks: [
          { p: "Ein Pfad ist entweder <b>absolut</b> (ab der Wurzel: <code>/home/furry/Documents</code>) oder <b>relativ</b> (vom aktuellen Ordner aus: <code>Documents/notes.txt</code>). <code>.</code> ist der aktuelle Ordner, <code>..</code> der darüberliegende, <code>~</code> dein Home-Ordner und <code>-</code> in <code>cd -</code> der vorherige." },
          { p: "Platzhalter passen auf viele Dateien gleichzeitig: <code>*</code> steht für beliebige Zeichen, <code>?</code> für ein einzelnes Zeichen, <code>{a,b}</code> für Alternativen." },
          { cmd: "ls ~/Pictures/*.png", note: "Jede PNG-Datei in deinem Ordner „Bilder“." },
          { cmd: "mkdir -p project/{src,docs,tests}", note: "Drei Ordner mit einem Befehl. -p erstellt auch den übergeordneten Ordner." },
          { say: "Bash löst den Platzhalter selbst auf, nicht das Programm. Führe deshalb vor <code>rm *</code> zuerst <code>ls *</code> aus und sieh nach, was gleich getroffen wird 🖤" },
        ] },
        { title: "Variablen und Aliase", blocks: [
          { p: "Die Shell hat <b>Umgebungsvariablen</b>. Jedes von ihr gestartete Programm kann sie sehen:" },
          { table: { head: ["Variable", "Was sie enthält"], rows: [
            ["<code>$HOME</code>", "Dein Home-Ordner"], ["<code>$USER</code>", "Dein Benutzername"],
            ["<code>$PATH</code>", "Wo nach Befehlen gesucht wird (Ordner durch Doppelpunkte getrennt)"], ["<code>$EDITOR</code>", "Standardeditor"],
          ] } },
          { cmd: "echo $PATH" },
          { p: "Ein <b>Alias</b> ist ein kurzer Name für einen langen Befehl. Damit er für immer bleibt, füge ihn zu <code>~/.bashrc</code> hinzu:" },
          { cmd: "echo \"alias update='sudo pacman -Syu'\" >> ~/.bashrc && source ~/.bashrc", note: "source liest die Datei neu ein, ohne das Terminal neu zu starten." },
          { tip: "Bewahre deine eigenen Skripte in <code>~/.local/bin</code> auf: FurrOS hat diesen Ordner schon im $PATH, sodass Skripte dort aus jedem Ordner per Namen laufen." },
        ] },
      ],
      quiz: [
        { q: "Was macht cd -?", a: ["Geht zurück in den vorherigen Ordner", "Löscht den Ordner", "Geht in die Wurzel"], ok: 0 },
        { q: "Worauf passt der Platzhalter *.txt?", a: ["Auf jede Datei, die auf .txt endet", "Nur auf eine Datei, die wörtlich *.txt heißt", "Auf jede versteckte Datei"], ok: 0 },
        { q: "Welche Variable listet die Ordner auf, in denen Bash nach Befehlen sucht?", a: ["$HOME", "$PATH", "$USER"], ok: 1 },
      ],
    },
    {
      id: "p-pipes", mood: "wave", badge: "⚡ Klempner", title: "Umleitung und Pipes",
      intro: "Befehle verketten: >, >>, 2>, | und die Filter grep, sort, wc.",
      lessons: [
        { title: "Wohin die Ausgabe geht", blocks: [
          { p: "Jeder Befehl hat drei Datenströme: Eingabe (stdin), Ausgabe (stdout) und Fehler (stderr). Du kannst sie umleiten:" },
          { table: { head: ["Syntax", "Was sie bewirkt"], rows: [
            ["<code>befehl > datei</code>", "Die Ausgabe in eine Datei schreiben (alter Inhalt wird gelöscht)"],
            ["<code>befehl >> datei</code>", "Ans Ende der Datei anhängen"],
            ["<code>befehl 2> datei</code>", "Nur die Fehler schreiben"],
            ["<code>befehl &> datei</code>", "Ausgabe und Fehler zusammen"],
            ["<code>befehl > /dev/null</code>", "Die Ausgabe wegwerfen (ein „schwarzes Loch“)"],
            ["<code>befehl &lt; datei</code>", "Die Eingabe aus einer Datei nehmen"],
          ] } },
          { cmd: "pacman -Qe > ~/my-packages.txt", note: "Eine Liste der ausdrücklich installierten Pakete. Praktisch bei einer Neuinstallation." },
        ] },
        { title: "Die Pipe |", blocks: [
          { p: "Die Pipe <code>|</code> leitet die Ausgabe eines Befehls in die Eingabe des nächsten. So baut man große Befehle aus kleinen:" },
          { table: { head: ["Filter", "Was er tut"], rows: [
            ["<code>grep wort</code>", "Zeilen behalten, die das Wort enthalten (<code>-i</code> Groß-/Kleinschreibung ignorieren, <code>-v</code> das Gegenteil)"],
            ["<code>sort</code>", "Sortieren (<code>-n</code> numerisch, <code>-r</code> umgekehrt)"],
            ["<code>uniq -c</code>", "Gleiche benachbarte Zeilen zusammenfassen und zählen"],
            ["<code>wc -l</code>", "Zeilen zählen"],
            ["<code>head -n 5</code> / <code>tail -n 5</code>", "Erste / letzte Zeilen"],
            ["<code>less</code>", "Lange Ausgaben seitenweise anzeigen (beenden: q, suchen: /)"],
          ] } },
          { cmd: "pacman -Q | wc -l", note: "Wie viele Pakete installiert sind." },
          { cmd: "pacman -Q | grep -i nvidia", note: "Welche NVIDIA-Pakete installiert sind." },
          { cmd: "du -sh ~/* 2>/dev/null | sort -h | tail -n 5", note: "Die fünf größten Ordner in deinem Home-Ordner." },
          { say: "Pipes sind die Superkraft von Linux. Jeder Befehl macht eine Sache gut, und die Pipe klebt sie zu allem Möglichen zusammen. Wie Lego, nur für Erwachsene 🖤" },
        ] },
      ],
      quiz: [
        { q: "Wie unterscheidet sich > von >>?", a: ["> überschreibt die Datei, >> hängt an sie an", "Kein Unterschied", ">> löscht die Datei"], ok: 0 },
        { q: "Was bekommt der Befehl rechts von |?", a: ["Die Ausgabe des linken Befehls als Eingabe", "Er läuft getrennt und unabhängig", "Er hebt den linken auf"], ok: 0 },
        { q: "Wie wirfst du die Fehler eines Befehls weg?", a: ["2>/dev/null", "| grep", ">> errors"], ok: 0 },
      ],
    },
    {
      id: "p-find", mood: "hoodie", badge: "⚡ Schnüffler", title: "Alles finden",
      intro: "find, grep -r, plocate, which: eine Datei, einen Text oder ein Programm finden.",
      lessons: [
        { title: "Eine Datei finden", blocks: [
          { cmd: "find ~ -name \"*.pdf\"", note: "Jede PDF in deinem Home-Ordner. -iname ignoriert Groß-/Kleinschreibung." },
          { cmd: "find ~/Downloads -type f -size +500M", note: "Dateien über 500 MB in Downloads." },
          { cmd: "find ~ -type f -mtime -1", note: "In den letzten 24 Stunden geänderte Dateien." },
          { p: "find durchläuft wirklich jeden Ordner und kann daher langsam sein. Eine fertige Datenbank zu durchsuchen ist schneller: <b>plocate</b>." },
          { cmd: "sudo pacman -S plocate && sudo updatedb", note: "Installiere es und baue die Datenbank auf. Danach aktualisiert es sich täglich selbst." },
          { cmd: "locate hyprland.lua" },
        ] },
        { title: "Text und Programme finden", blocks: [
          { cmd: "grep -rn \"monitor\" ~/.config/hypr/", note: "In jeder Datei des Ordners: -r rekursiv, -n mit Zeilennummern." },
          { cmd: "which firefox", note: "Wo das Programm hinter einem Befehl liegt." },
          { cmd: "pacman -F libGL.so.1", note: "Welches Paket eine Datei enthält, auch wenn es nicht installiert ist. sudo pacman -Fy aktualisiert die Dateidatenbank." },
          { say: "Der Fehler „error while loading shared libraries: libsomething.so“ wird genau so behoben: pacman -F findet das Paket, das du installieren musst 🖤" },
        ] },
      ],
      quiz: [
        { q: "Wie findest du jede .jpg-Datei in deinem Home-Ordner?", a: ["find ~ -name \"*.jpg\"", "grep jpg ~", "ls -jpg"], ok: 0 },
        { q: "Wie findest du am schnellsten eine Datei nach Namen im ganzen System?", a: ["locate (plocate)", "cat", "wc"], ok: 0 },
        { q: "Wie findest du heraus, welches Paket libGL.so.1 enthält?", a: ["pacman -F libGL.so.1", "which libGL.so.1", "pacman -Syu"], ok: 0 },
      ],
    },
    {
      id: "p-text", mood: "hoodie", badge: "⚡ Editor", title: "Editoren und Text",
      intro: "nano wie ein Profi, vim überleben, diff und schnelle Änderungen mit sed.",
      lessons: [
        { title: "nano und vim", blocks: [
          { p: "<b>nano</b>: Hinweise unten, <code>^</code> bedeutet Strg. Nützlich: <kbd>Strg</kbd>+<kbd>W</kbd> suchen, <kbd>Strg</kbd>+<kbd>K</kbd> eine Zeile ausschneiden, <kbd>Strg</kbd>+<kbd>U</kbd> einfügen, <kbd>Alt</kbd>+<kbd>U</kbd> rückgängig, <kbd>Strg</kbd>+<kbd>O</kbd> speichern, <kbd>Strg</kbd>+<kbd>X</kbd> beenden." },
          { p: "Früher oder später öffnet sich <b>vim</b> von selbst (zum Beispiel in git). Fünf Dinge reichen zum Überleben:" },
          { table: { head: ["Tasten", "Was sie bewirken"], rows: [
            ["<kbd>i</kbd>", "Einfügemodus: jetzt kannst du tippen"], ["<kbd>Esc</kbd>", "Zurück in den Befehlsmodus"],
            ["<code>:w</code> + Enter", "Speichern"], ["<code>:q!</code> + Enter", "Beenden ohne Speichern"], ["<code>:wq</code> + Enter", "Speichern und beenden"],
          ] } },
          { cmd: "export EDITOR=nano", note: "So öffnen Programme nano statt vim. Füge es zu ~/.bashrc hinzu, damit es dauerhaft bleibt." },
        ] },
        { title: "Vergleichen und ersetzen", blocks: [
          { cmd: "diff -u old.conf new.conf", note: "Wie sich zwei Dateien unterscheiden: - entfernt, + hinzugefügt." },
          { cmd: "sed -i 's/alt/neu/g' datei.txt", noRun: true, note: "Überall in der Datei ersetzen. Ohne -i zeigt es nur das Ergebnis und lässt die Datei in Ruhe." },
          { warn: "sed -i bearbeitet die Datei sofort. Bevor du Systemkonfigurationen anfasst, mach eine Kopie: <code>sudo cp datei datei.bak</code>." },
          { say: "Pixies Trick: <code>sed</code> ohne <code>-i</code> ist eine Vorschau. Ich schaue erst, dann kommt -i dazu. Nicht eine kaputte Konfiguration, schnurr 🖤" },
        ] },
      ],
      quiz: [
        { q: "Wie beendest du vim ohne Speichern?", a: [":q! und Enter", "Ctrl+C", "Alt+F4"], ok: 0 },
        { q: "Was zeigt diff -u a b?", a: ["Die Unterschiede zwischen den Dateien", "Die Dateigrößen", "Es löscht b"], ok: 0 },
        { q: "Was macht das Flag -i bei sed?", a: ["Bearbeitet die Datei direkt", "Ignoriert Groß-/Kleinschreibung", "Zeigt die Hilfe"], ok: 0 },
      ],
    },
    {
      id: "p-proc", mood: "timer", badge: "⚡ Prozess-Bändiger", title: "Prozesse",
      intro: "Was gerade läuft, wie du es stoppst und wie du Dinge im Hintergrund startest.",
      lessons: [
        { title: "Ansehen und stoppen", blocks: [
          { p: "Jedes laufende Programm ist ein <b>Prozess</b> mit eigener Nummer (PID)." },
          { cmd: "htop", note: "Eine Live-Liste der Prozesse: F6 sortieren, F9 beenden, q verlassen. Falls es fehlt: sudo pacman -S htop" },
          { cmd: "ps aux | grep firefox", note: "Einen Prozess und seine PID finden." },
          { table: { head: ["Befehl", "Was er tut"], rows: [
            ["<code>kill PID</code>", "Höflich bitten, sich zu beenden (Signal TERM)"],
            ["<code>kill -9 PID</code>", "Ohne Rückfrage beenden (KILL), wenn er komplett eingefroren ist"],
            ["<code>pkill firefox</code>", "Nach Namen beenden"],
            ["<code>xkill</code> / <code>kill</code> in KRunner", "Auf das eingefrorene Fenster klicken (X11 und KDE)"],
          ] } },
          { say: "Erst normales kill, und nur wenn der Prozess nicht reagiert, -9. Kill -9 lässt dem Programm keine Zeit zum Speichern, ungespeicherte Arbeit kann also verloren gehen 🖤" },
        ] },
        { title: "Hintergrund und Vordergrund", blocks: [
          { ul: [
            "<code>befehl &</code> — im Hintergrund starten und das Terminal weiter benutzen.",
            "<kbd>Strg</kbd>+<kbd>Z</kbd> — den aktuellen Befehl anhalten.",
            "<code>jobs</code> — Hintergrundjobs auflisten, <code>bg</code> — im Hintergrund fortsetzen, <code>fg</code> — wieder in den Vordergrund holen.",
            "<code>nohup befehl &</code> — überlebt, auch wenn du das Terminal schließt.",
          ] },
          { cmd: "free -h", note: "Wie viel Arbeitsspeicher belegt ist. Die Spalte available ist das, was wirklich frei ist." },
          { cmd: "uptime", note: "Wie lange der Computer schon läuft, und die durchschnittliche Last." },
        ] },
      ],
      quiz: [
        { q: "Was ist eine PID?", a: ["Eine Prozessnummer", "Das Administratorpasswort", "Ein Dateityp"], ok: 0 },
        { q: "Wann solltest du kill -9 benutzen?", a: ["Wenn ein Prozess eingefroren ist und ein normales kill ignoriert", "Immer, statt kill", "Um den PC neu zu starten"], ok: 0 },
        { q: "Was macht Strg+Z im Terminal?", a: ["Hält den Befehl an", "Macht die letzte Aktion rückgängig", "Schließt das Terminal"], ok: 0 },
      ],
    },
    {
      id: "p-systemd", mood: "timer", badge: "⚡ Dienstverwalter", title: "systemd-Dienste",
      intro: "systemctl, Autostart, die Protokolle eines Dienstes und Timer.",
      lessons: [
        { title: "systemctl", blocks: [
          { p: "<b>systemd</b> startet das System und kümmert sich um <b>Dienste</b>: das Netzwerk, den Ton, Bluetooth, den Anmeldebildschirm. Du verwaltest sie mit <code>systemctl</code>:" },
          { table: { head: ["Befehl", "Was er tut"], rows: [
            ["<code>systemctl status name</code>", "Läuft der Dienst, plus seine letzten Protokollzeilen"],
            ["<code>sudo systemctl start / stop name</code>", "Jetzt starten / stoppen"],
            ["<code>sudo systemctl restart name</code>", "Neu starten"],
            ["<code>sudo systemctl enable name</code>", "Beim Systemstart starten (<code>--now</code> — und auch gleich jetzt)"],
            ["<code>sudo systemctl disable name</code>", "Aus dem Autostart nehmen"],
            ["<code>systemctl list-units --type=service</code>", "Alle laufenden Dienste"],
          ] } },
          { cmd: "sudo systemctl enable --now bluetooth" },
          { p: "Es gibt auch <b>Benutzer</b>-Dienste, die unter deinem Konto laufen: <code>systemctl --user status pipewire</code>." },
        ] },
        { title: "Protokolle und Timer", blocks: [
          { cmd: "journalctl -u NetworkManager -b", note: "Das Protokoll eines Dienstes seit diesem Start." },
          { cmd: "journalctl -f", note: "Das Protokoll live verfolgen (beenden: Strg+C)." },
          { p: "systemd-<b>Timer</b> ersetzen cron: Sie starten Dienste nach Zeitplan. FurrOS nutzt zum Beispiel einen, um den pacman-Cache zu leeren:" },
          { cmd: "systemctl list-timers" },
          { say: "Wenn etwas „nach einem Neustart nicht von selbst startet“, hat fast immer jemand <code>enable</code> vergessen. start gilt für jetzt, enable für immer 🖤" },
        ] },
      ],
      quiz: [
        { q: "Wie aktivierst du einen Dienst beim Start und startest ihn sofort?", a: ["sudo systemctl enable --now name", "sudo systemctl start name", "systemctl status name"], ok: 0 },
        { q: "Wie siehst du das Protokoll eines Dienstes?", a: ["journalctl -u name", "cat name", "pacman -Qi name"], ok: 0 },
        { q: "Was sind systemd-Timer?", a: ["Das Starten von Diensten nach Zeitplan", "Die Uhr in der Leiste", "Eine Stoppuhr im Terminal"], ok: 0 },
      ],
    },
    {
      id: "p-disks", mood: "hoodie", badge: "⚡ Datenträgerwart", title: "Datenträger und Speicherplatz",
      intro: "lsblk, df, du, Einhängen, UUIDs und /etc/fstab.",
      lessons: [
        { title: "Welche Datenträger es gibt und wo der Platz geblieben ist", blocks: [
          { cmd: "lsblk -f", note: "Alle Datenträger und Partitionen: Dateisystem, Bezeichnung, UUID, Einhängepunkt." },
          { cmd: "df -h", note: "Freier Platz auf jeder Partition." },
          { cmd: "du -sh ~/.cache", note: "Wie groß ein Ordner ist." },
          { cmd: "sudo pacman -S ncdu && ncdu ~", note: "Interaktiv: Gehe mit den Pfeiltasten durch die Ordner und sieh, was deinen Platz gefressen hat." },
          { warn: "Unter Btrfs lügt <code>df</code> manchmal wegen Snapshots und Komprimierung. Das genaue Bild liefert <code>sudo btrfs filesystem usage /</code>." },
        ] },
        { title: "Einen Datenträger dauerhaft einhängen", blocks: [
          { p: "USB-Sticks werden von selbst eingehängt. Ein zweiter interner Datenträger kann bei jedem Start eingehängt werden: Du trägst ihn über seine <b>UUID</b> in <code>/etc/fstab</code> ein (Namen wie sdb können sich ändern, eine UUID nie)." },
          { cmd: "sudo mkdir -p /mnt/data && sudo mount /dev/sdb1 /mnt/data", noRun: true, note: "Hänge ihn einmal von Hand ein. Aushängen: sudo umount /mnt/data" },
          { p: "Die fstab-Zeile (die UUID entnimmst du <code>lsblk -f</code>):" },
          { cmd: "UUID=xxxx-xxxx  /mnt/data  ext4  defaults,nofail  0 2", noRun: true, note: "nofail — das System startet auch dann, wenn der Datenträger fehlt." },
          { cmd: "sudo mount -a", note: "fstab testen, ohne neu zu starten: Keine Fehler bedeutet, dass alles eingehängt wird." },
          { say: "Ein Fehler in der fstab kann verhindern, dass das System startet. Nimm deshalb bei zusätzlichen Datenträgern immer <code>nofail</code> und führe vor dem Neustart immer <code>sudo mount -a</code> aus 🖤" },
        ] },
      ],
      quiz: [
        { q: "Welcher Befehl zeigt den freien Platz auf den Partitionen?", a: ["df -h", "ls -l", "free -h"], ok: 0 },
        { q: "Warum nimmt man in der fstab die UUID statt /dev/sdb1?", a: ["sdX-Namen können sich ändern, die UUID nicht", "Die UUID ist kürzer", "Es ist schneller"], ok: 0 },
        { q: "Was bewirkt die Option nofail?", a: ["Das System startet auch dann, wenn der Datenträger fehlt", "Der Datenträger geht nie kaputt", "Schaltet Datenträgerprüfungen für immer ab"], ok: 0 },
      ],
    },
    {
      id: "p-users", mood: "grr", badge: "⚡ Türsteher", title: "Benutzer, Gruppen, Berechtigungen",
      intro: "Neue Benutzer, Gruppen, chmod mit Zahlen und chown.",
      lessons: [
        { title: "Benutzer und Gruppen", blocks: [
          { cmd: "sudo useradd -m -G wheel -s /bin/bash sister && sudo passwd sister", noRun: true, note: "Ein neuer Benutzer mit Home-Ordner und sudo-Rechten (die Gruppe wheel)." },
          { cmd: "groups", note: "In welchen Gruppen du bist." },
          { cmd: "sudo usermod -aG docker $USER", noRun: true, note: "Füge dich zu einer Gruppe hinzu. -a ist Pflicht, sonst wirst du aus allen anderen Gruppen entfernt! Gilt nach der nächsten Anmeldung." },
          { p: "Gruppen geben Zugriff auf Geräte und Funktionen: <code>wheel</code> — sudo, <code>libvirt</code> — virtuelle Maschinen, <code>docker</code> — Docker." },
        ] },
        { title: "chmod mit Zahlen und chown", blocks: [
          { p: "Berechtigungen lassen sich als Zahlen schreiben: r=4, w=2, x=1, addiert für den Besitzer, die Gruppe und alle anderen." },
          { table: { head: ["Zahl", "Berechtigungen", "Für"], rows: [
            ["<code>755</code>", "rwxr-xr-x", "Skripte und Ordner"], ["<code>644</code>", "rw-r--r--", "Normale Dateien"],
            ["<code>600</code>", "rw-------", "Geheimnisse: SSH-Schlüssel, Passwörter"], ["<code>700</code>", "rwx------", "Ein privater Ordner"],
          ] } },
          { cmd: "chmod 600 ~/.ssh/id_ed25519" },
          { cmd: "sudo chown -R $USER:$USER ~/Games", note: "Hol dir einen Ordner zurück, den du versehentlich mit sudo erstellt hast." },
          { say: "Ein Klassiker: Du hast Dateien mit sudo erstellt, und jetzt kommt in deinem eigenen Ordner „Permission denied“. Ein chown repariert das. Nimm nicht chmod 777 — das lässt die Tür sperrangelweit offen 😤" },
        ] },
      ],
      quiz: [
        { q: "Was bedeuten die Berechtigungen 644?", a: ["Der Besitzer liest und schreibt, alle anderen lesen nur", "Jeder darf alles", "Niemand darf etwas"], ok: 0 },
        { q: "Warum braucht usermod -a zusammen mit -G?", a: ["Ohne -a wirst du aus deinen anderen Gruppen entfernt", "Es macht den Befehl schneller", "Ohne -a wird der Benutzer gelöscht"], ok: 0 },
        { q: "Welche Gruppe gibt unter Arch und FurrOS sudo-Rechte?", a: ["wheel", "users", "audio"], ok: 0 },
      ],
    },
    {
      id: "p-net", mood: "wave", badge: "⚡ Netzwerker", title: "Tiefer ins Netzwerk",
      intro: "IP-Adressen, ping, wer an welchem Port lauscht, curl und Downloads.",
      lessons: [
        { title: "Diagnose", blocks: [
          { cmd: "ip -br a", note: "Netzwerkschnittstellen und ihre IP-Adressen, in Kurzform." },
          { cmd: "ping -c 4 archlinux.org", note: "Gibt es eine Verbindung? Wenn eine IP antwortet (ping 1.1.1.1), ein Name aber nicht, liegt das Problem bei DNS." },
          { cmd: "ip route", note: "Über welchen Router das Internet läuft (die Zeile default)." },
          { cmd: "sudo ss -tulpn", note: "Welche Programme auf deinem Computer an Ports lauschen." },
          { cmd: "resolvectl status", note: "Welche DNS-Server verwendet werden." },
        ] },
        { title: "Downloads im Terminal", blocks: [
          { cmd: "curl -LO https://example.com/file.iso", noRun: true, note: "-L folgt Weiterleitungen, -O speichert unter dem Originalnamen." },
          { cmd: "curl -s ifconfig.me", note: "Deine öffentliche IP-Adresse." },
          { cmd: "sha256sum file.iso", noRun: true, note: "Die Prüfsumme: Vergleiche sie mit der auf der Webseite. Stimmen sie überein, ist die Datei intakt." },
          { say: "ISO heruntergeladen? Prüfe die Summe. Das dauert zehn Sekunden und erspart dir eine Stunde Ärger mit einem kaputten Abbild 🖤" },
        ] },
      ],
      quiz: [
        { q: "ping 1.1.1.1 funktioniert, aber ping archlinux.org nicht. Was ist los?", a: ["DNS", "Die Netzwerkkarte ist durchgebrannt", "Du musst das System neu installieren"], ok: 0 },
        { q: "Wie siehst du, welche Programme an Ports lauschen?", a: ["sudo ss -tulpn", "ls /ports", "pacman -Q"], ok: 0 },
        { q: "Warum sha256sum nach einem Download ausführen?", a: ["Um zu prüfen, dass die Datei weder defekt noch manipuliert ist", "Um den Download zu beschleunigen", "Um die Datei zu entpacken"], ok: 0 },
      ],
    },
    {
      id: "p-ssh", mood: "hoodie", badge: "⚡ Teleporter", title: "SSH: andere Computer",
      intro: "Mit einem Server verbinden, Schlüssel statt Passwörter, Dateien kopieren.",
      lessons: [
        { title: "Verbinden und Schlüssel", blocks: [
          { p: "<b>SSH</b> ist ein sicheres Terminal auf einem anderen Computer: einem Server, einem Raspberry Pi, deinem Zweit-PC." },
          { cmd: "ssh user@192.168.1.50", noRun: true },
          { p: "Jedes Mal ein Passwort einzutippen ist mühsam und weniger sicher. Erzeuge ein Schlüsselpaar: Der private Schlüssel bleibt bei dir, der öffentliche geht auf den Server." },
          { cmd: "ssh-keygen -t ed25519", note: "Bei den Fragen kannst du Enter drücken. Eine Passphrase für den Schlüssel ist eine gute Idee." },
          { cmd: "ssh-copy-id user@192.168.1.50", noRun: true, note: "Sende den öffentlichen Schlüssel an den Server. Ab dann ist kein Passwort mehr nötig." },
          { warn: "Die Datei <code>~/.ssh/id_ed25519</code> ohne .pub ist dein privater Schlüssel. Gib ihn niemals an jemanden weiter, genau wie ein Passwort." },
        ] },
        { title: "Dateien und Komfort", blocks: [
          { cmd: "scp photo.png user@192.168.1.50:~/", noRun: true, note: "Eine Datei auf den Server kopieren." },
          { cmd: "rsync -avP ~/Music/ user@192.168.1.50:~/Music/", noRun: true, note: "Einen Ordner synchronisieren: Beim nächsten Mal werden nur die Änderungen gesendet." },
          { p: "Damit du keine Adressen mehr tippen musst, erstelle <code>~/.ssh/config</code>:" },
          { cmd: "Host pi\n    HostName 192.168.1.50\n    User furry", noRun: true, note: "Jetzt reicht ssh pi." },
          { say: "Damit sich andere mit dir verbinden können, brauchst du einen Server: <code>sudo pacman -S openssh && sudo systemctl enable --now sshd</code>, plus Port 22 in der Firewall. Schalte ihn nicht ein, wenn du ihn nicht brauchst — weniger Türen, weniger Probleme 🖤" },
        ] },
      ],
      quiz: [
        { q: "Welchen Schlüssel darfst du dem Server geben?", a: ["Den öffentlichen (.pub)", "Den privaten (ohne .pub)", "Beide"], ok: 0 },
        { q: "Was kopiert eine Datei per SSH auf einen anderen Computer?", a: ["scp", "cp", "mv"], ok: 0 },
        { q: "Wofür ist ~/.ssh/config?", a: ["Kurznamen und Einstellungen für Server", "Passwörter im Klartext speichern", "Den SSH-Server einschalten"], ok: 0 },
      ],
    },
    {
      id: "p-pacman", mood: "timer", badge: "⚡ pacman-Lord", title: "pacman für Fortgeschrittene",
      intro: "Paketdetails, eine Version zurückrollen, IgnorePkg und .pacnew.",
      lessons: [
        { title: "Alles über Pakete herausfinden", blocks: [
          { table: { head: ["Befehl", "Was er tut"], rows: [
            ["<code>pacman -Qi name</code>", "Details eines installierten Pakets (Version, Größe, Abhängigkeiten)"],
            ["<code>pacman -Ql name</code>", "Welche Dateien das Paket installiert hat"],
            ["<code>pacman -Qe</code>", "Was du selbst installiert hast, ohne Abhängigkeiten"],
            ["<code>pacman -Qdt</code>", "Waisen: Abhängigkeiten, die nichts mehr braucht"],
            ["<code>pactree name</code>", "Abhängigkeitsbaum (Paket pacman-contrib)"],
            ["<code>expac -H M '%m\\t%n' | sort -h | tail</code>", "Die schwersten Pakete (Paket expac)"],
          ] } },
        ] },
        { title: "Zurückrollen und festhalten", blocks: [
          { p: "Eine neue Version hat etwas kaputtgemacht? Die alte liegt im Cache, und du kannst sie wieder installieren:" },
          { cmd: "ls /var/cache/pacman/pkg/ | grep firefox" },
          { cmd: "sudo pacman -U /var/cache/pacman/pkg/firefox-VERSION-x86_64.pkg.tar.zst", noRun: true },
          { p: "Damit pacman dieses Paket vorerst nicht aktualisiert, trage es mit der Zeile <code>IgnorePkg = firefox</code> in <code>/etc/pacman.conf</code> ein. Denk daran, es später wieder zu entfernen: Alte Versionen lange festzuhalten ist unter Arch riskant." },
          { cmd: "sudo pacdiff", note: ".pacnew-Dateien sortieren: Vergleiche die neue Beispielkonfiguration mit deiner und entscheide, was du behältst." },
          { say: "Ein Rollback ist ein Pflaster, keine Heilung. Zurückrollen, einen Fehlerbericht schreiben, in ein paar Tagen wieder aktualisieren. So machen es die Profis 🖤" },
        ] },
      ],
      quiz: [
        { q: "Wie siehst du die Dateien, die ein Paket installiert hat?", a: ["pacman -Ql name", "pacman -Ss name", "pacman -R name"], ok: 0 },
        { q: "Wo werden alte Paketversionen für Rollbacks aufbewahrt?", a: ["/var/cache/pacman/pkg", "/tmp", "~/Downloads"], ok: 0 },
        { q: "Was macht pacdiff?", a: ["Hilft dir, .pacnew-Dateien zu sortieren", "Entfernt pacman", "Vergleicht zwei Systeme"], ok: 0 },
      ],
    },
    {
      id: "p-aur", mood: "grr", badge: "⚡ Baumeister", title: "Das AUR von Hand",
      intro: "Was in einer PKGBUILD steckt, makepkg und wie du dir kein übles Paket einfängst.",
      lessons: [
        { title: "Bauen ohne Helfer", blocks: [
          { p: "yay erledigt das für dich, aber es lohnt sich zu wissen, was passiert. Ein AUR-Paket ist kein Programm, sondern ein <b>Rezept</b>: eine PKGBUILD-Datei, mit der das Programm auf deinem Rechner gebaut wird." },
          { cmd: "sudo pacman -S --needed base-devel git" },
          { cmd: "git clone https://aur.archlinux.org/yay-bin.git && cd yay-bin" },
          { cmd: "less PKGBUILD", note: "Lies zuerst das Rezept! Schau auf source (woher heruntergeladen wird) und auf die Befehle in package()." },
          { cmd: "makepkg -si", note: "Bauen und installieren (mit Abhängigkeiten). Führe makepkg niemals mit sudo aus." },
        ] },
        { title: "Wie du dich nicht erwischen lässt", blocks: [
          { ul: [
            "Schau dir die Stimmen und die Beliebtheit auf aur.archlinux.org an.",
            "Prüfe das Datum der letzten Aktualisierung und die Kommentare: Dort werden Probleme gemeldet.",
            "Alles in einer PKGBUILD, das von seltsamen Webseiten herunterlädt oder <code>curl … | sh</code> ausführt, ist verdächtig.",
            "Beim Aktualisieren zeigt yay einen Diff des Rezepts. Lies ihn, besonders bei wenig bekannten Paketen.",
          ] },
          { cmd: "yay -Sua", note: "Nur die AUR-Pakete aktualisieren." },
          { say: "Das AUR ist ein Markt: tolle Sachen und zwielichtige Sachen. Ein Paket mit fünf Stimmen und einem Rezept, das etwas von einer Dateitauschseite zieht? Finger weg 😤" },
        ] },
      ],
      quiz: [
        { q: "Was ist eine PKGBUILD?", a: ["Ein Rezept zum Bauen eines Pakets", "Ein fertiges Programm", "Die Protokolle von pacman"], ok: 0 },
        { q: "Darfst du makepkg mit sudo ausführen?", a: ["Nein, makepkg läuft als normaler Benutzer", "Ja, so macht man das", "Nur freitags"], ok: 0 },
        { q: "Was ist in einer PKGBUILD verdächtig?", a: ["Downloads von seltsamen Webseiten und curl | sh", "Kommentare", "Das Feld pkgver"], ok: 0 },
      ],
    },
    {
      id: "p-archive", mood: "hoodie", badge: "⚡ Packer", title: "Archive und Komprimierung",
      intro: "tar, zip, zstd und 7z: packen, entpacken, hineinschauen.",
      lessons: [
        { title: "tar und Freunde", blocks: [
          { p: "<b>tar</b> klebt viele Dateien zu einer zusammen, und gzip, xz oder zstd komprimieren sie. Merke dir die Buchstaben: <b>c</b> create (erstellen), <b>x</b> extract (entpacken), <b>t</b> list (auflisten), <b>f</b> file (Datei), <b>v</b> verbose (ausführlich)." },
          { cmd: "tar -czf backup.tar.gz ~/Documents", note: "Mit gzip packen." },
          { cmd: "tar --zstd -cf backup.tar.zst ~/Documents", note: "zstd: schneller und meist kleiner. Auch Arch-Pakete werden damit komprimiert." },
          { cmd: "tar -xf backup.tar.gz -C ~/restore", note: "In einen Ordner entpacken (tar erkennt die Komprimierung selbst)." },
          { cmd: "tar -tf backup.tar.gz | head", note: "Ansehen, was drin ist, ohne zu entpacken." },
        ] },
        { title: "zip, 7z und rar", blocks: [
          { cmd: "zip -r photos.zip ~/Pictures", note: "zip versteht jedes System — praktisch für Freunde mit Windows." },
          { cmd: "unzip photos.zip -d photos" },
          { cmd: "sudo pacman -S 7zip && 7z x archive.7z", note: "7z entpackt fast alles, auch .rar." },
          { say: "Auch Dateimanager kommen mit Archiven zurecht: Rechtsklick → „Komprimieren“ oder „Entpacken“. Das Terminal ist für den Fall, dass du viele und schnell brauchst 🖤" },
        ] },
      ],
      quiz: [
        { q: "Welcher tar-Buchstabe bedeutet „entpacken“?", a: ["x", "c", "z"], ok: 0 },
        { q: "Wie siehst du den Inhalt eines Archivs, ohne es zu entpacken?", a: ["tar -tf archiv", "tar -xf archiv", "cat archiv"], ok: 0 },
        { q: "Welches Format lässt sich am einfachsten an einen Freund mit Windows schicken?", a: ["zip", "tar.zst", "pkg.tar.zst"], ok: 0 },
      ],
    },
    {
      id: "p-script", mood: "wave", badge: "⚡ Skripter", title: "Deine eigenen Skripte",
      intro: "Shebang, Variablen, Bedingungen, Schleifen, Argumente und Pixies Abschluss.",
      lessons: [
        { title: "Dein erstes Skript", blocks: [
          { p: "Ein Skript ist eine Textdatei voller Befehle. Die erste Zeile (der <b>Shebang</b>) legt fest, was es ausführt:" },
          { cmd: "#!/bin/bash\nset -euo pipefail\nname=${1:-Freund}\necho \"Hallo, $name! Heute ist $(date +%A)\"", noRun: true, note: "set -euo pipefail: beim ersten Fehler anhalten. $1 ist das erste Argument, :-Freund ein Standardwert. $(…) fügt die Ausgabe eines Befehls ein." },
          { cmd: "nano ~/.local/bin/hello && chmod +x ~/.local/bin/hello", note: "Erstelle das Skript und mache es ausführbar. Dann einfach: hello Pixie" },
        ] },
        { title: "Bedingungen und Schleifen", blocks: [
          { cmd: "if [ -f ~/.bashrc ]; then\n  echo \"bashrc ist da\"\nelse\n  echo \"keine bashrc\"\nfi", noRun: true, note: "-f Datei existiert, -d Ordner, -z leere Zeichenkette. Die Leerzeichen innerhalb von [ ] sind Pflicht!" },
          { cmd: "for f in ~/Pictures/*.png; do\n  echo \"Gefunden: $f\"\ndone", noRun: true },
          { p: "Ein Beispiel aus der Praxis: jeden Screenshot umbenennen und das Datum hinzufügen:" },
          { cmd: "for f in Screenshot*.png; do mv -- \"$f\" \"$(date +%F)-$f\"; done", noRun: true },
          { tip: "Prüfe deine Skripte mit <b>shellcheck</b> (<code>sudo pacman -S shellcheck</code>): Es findet Fehler, die sonst im schlechtesten Moment auftauchen würden." },
          { say: "Das war's, du hast meine Stufe geschafft! Du verkettest Befehle, verwaltest Dienste, springst per SSH und schreibst Skripte. Als Nächstes kommt Danyok, und ich glaube, er hat eine Zitrone 🍋🖤", mood: "lying" },
        ] },
      ],
      quiz: [
        { q: "Was ist ein Shebang?", a: ["Die erste Zeile #!, die festlegt, was das Skript ausführt", "Ein Bash-Fehler", "Ein Kommentar am Ende"], ok: 0 },
        { q: "Was enthält $1?", a: ["Das erste Argument des Skripts", "Den Preis des Skripts", "Die Zeilennummer"], ok: 0 },
        { q: "Was macht set -e?", a: ["Hält das Skript beim ersten Fehler an", "Schaltet Emoji ein", "Löscht die Variablen"], ok: 0 },
      ],
    },
  ] },

  danyok: { chapters: [
    {
      id: "d-boot", mood: "wave", badge: "🍋 Bootloader", title: "Wie Linux bootet",
      intro: "UEFI, das Bootmenü FurrBoot, der Kernel, initramfs und systemd: was nach dem Druck auf den Einschaltknopf passiert.",
      lessons: [
        { title: "Die Bootkette", blocks: [
          { ol: [
            "<b>UEFI</b> liest den Bootloader von der EFI-Systempartition. Ältere Rechner mit <b>BIOS</b> starten auf einem anderen Weg.",
            "Der Bootloader startet den Kernel mit der initramfs. UEFI x64 kann FurrBoot oder GRUB nutzen. UEFI IA32 benötigt einen 32-Bit-GRUB. Bei BIOS kommt Limine oder GRUB zum Einsatz. Die Menüeinträge hängen von der Installation ab.",
            "Das <b>initramfs</b> ist ein winziges temporäres System: Es enthält die Treiber, um die echte Root-Partition zu finden und einzuhängen (Btrfs, Verschlüsselung, NVMe).",
            "Der Kernel startet <b>systemd</b> (PID 1), und systemd startet jeden Dienst und den Anmeldebildschirm.",
          ] },
          { cmd: "systemd-analyze", note: "Wie lange jede Boot-Phase gedauert hat." },
          { cmd: "systemd-analyze blame | head", note: "Welche Dienste am längsten zum Starten brauchen." },
        ] },
        { title: "Kernel-Parameter und das initramfs", blocks: [
          { p: "FurrBoot liest Kerneloptionen aus <code>/etc/kernel/cmdline</code>. Sichere die Datei. Aktualisiere nach Änderungen das Menü im installierten System mit eingehängter Bootpartition." },
          { cmd: "sudo furrboot-update", noRun: true },
          { p: "Prüfe bei GRUB <code>/etc/default/grub</code> und den Speicherort von <code>/boot/grub/grub.cfg</code>. Bei diesem Aufbau führst du nach Änderungen <code>sudo grub-mkconfig -o /boot/grub/grub.cfg</code> aus." },
          { cmd: "cat /proc/cmdline", note: "Mit welchen Parametern der Kernel gerade gestartet wurde." },
          { p: "Was ins initramfs kommt, steht in <code>/etc/mkinitcpio.conf</code> (die Zeilen MODULES und HOOKS). Baue es nach dem Bearbeiten neu:" },
          { cmd: "sudo mkinitcpio -P", noRun: true },
          { say: "In FurrBoot ändert <kbd>E</kbd> die Optionen für einen Start. Falls der neue Kernel ausfällt, suche im Menü nach einem funktionierenden Kernel. Teste ihn, bevor du alte Dateien entfernst." },
        ] },
      ],
      quiz: [
        { q: "Was ist das initramfs?", a: ["Ein winziges temporäres System, das die echte Wurzel einhängt", "Eine Auslagerungsdatei", "Das Bootmenü"], ok: 0 },
        { q: "Was startet als erster Prozess (PID 1)?", a: ["systemd", "GRUB", "bash"], ok: 0 },
        { q: "Wie aktualisierst du nach Änderungen an /etc/kernel/cmdline das FurrBoot-Menü?", a: ["sudo furrboot-update", "Nichts", "sudo pacman -Syu"], ok: 0 },
      ],
    },
    {
      id: "d-kernel", mood: "hoodie", badge: "🍋 Kernel-Hacker", title: "Der Kernel und Module",
      intro: "Kernel-Varianten, Module, Blacklists, DKMS und sysctl.",
      lessons: [
        { title: "Kernel und Module", blocks: [
          { cmd: "uname -r", note: "Die Version des laufenden Kernels." },
          { p: "Arch hat mehrere Kernel: <code>linux</code> (der neueste), <code>linux-lts</code> (Langzeitunterstützung, ein Ersatz), <code>linux-zen</code> (auf Reaktionsfreude getrimmt). Das CachyOS-Projekt pflegt den Kernel <code>linux-cachyos</code>. Du kannst zwei behalten: Das Bootmenü aktualisiert sich selbst, und der zweite erscheint unter «Anderer Kernel»." },
          { cmd: "sudo pacman -S linux-lts linux-lts-headers", noRun: true, note: "Ein Ersatzkernel: Wenn ein neuer etwas kaputtmacht, starte den LTS." },
          { cmd: "lsmod | head", note: "Geladene Module (Treiber)." },
          { cmd: "modinfo btusb", note: "Was ein Modul ist und welche Parameter es kennt." },
        ] },
        { title: "Blacklists, DKMS, sysctl", blocks: [
          { p: "Ein Modul stört (zum Beispiel ein fehlerhafter Webcam-Treiber)? Blockiere es:" },
          { cmd: "echo 'blacklist uvcvideo' | sudo tee /etc/modprobe.d/no-webcam.conf", noRun: true },
          { p: "<b>DKMS</b> baut Module von Drittanbietern (zum Beispiel nvidia-580xx) für jeden neuen Kernel neu. Dafür braucht es Header: <code>linux-headers</code> für jeden installierten Kernel." },
          { cmd: "dkms status" },
          { p: "<b>sysctl</b> ändert Kernel-Parameter im laufenden Betrieb. Dauerhafte gehören in <code>/etc/sysctl.d/*.conf</code>:" },
          { cmd: "sysctl vm.swappiness" },
          { say: "Ein Rat, der eine Million Zitronen wert ist: Behalte <code>linux-lts</code> als Ersatzkernel. Er kostet fast keinen Platz und rettet an einem schlechten Tag das ganze System 🍋" },
        ] },
      ],
      quiz: [
        { q: "Warum linux-lts neben linux behalten?", a: ["Ein Ersatzkernel, falls der neue etwas kaputtmacht", "Damit Spiele schneller laufen", "WLAN verlangt es"], ok: 0 },
        { q: "Was macht DKMS?", a: ["Baut Module von Drittanbietern für einen neuen Kernel neu", "Entfernt alte Kernel", "Aktualisiert das BIOS"], ok: 0 },
        { q: "Wohin gehören dauerhafte sysctl-Einstellungen?", a: ["/etc/sysctl.d/*.conf", "~/.bashrc", "/boot/grub"], ok: 0 },
      ],
    },
    {
      id: "d-btrfs", mood: "timer", badge: "🍋 Btrfs-Meister", title: "Btrfs für Fortgeschrittene",
      intro: "Subvolumes, Snapshots, Komprimierung, Scrub und wie viel Platz wirklich belegt ist.",
      lessons: [
        { title: "Subvolumes und Snapshots", blocks: [
          { p: "Bei der üblichen Btrfs-Aufteilung von FurrOS liegt das System in <code>@</code> und die persönlichen Verzeichnisse in <code>@home</code>. Ein Snapshot von <code>@</code> enthält keine Dateien anderer Subvolumes. Prüfe <code>findmnt -T /home</code>. Bei anderer Aufteilung können persönliche Dateien im Snapshot enthalten sein. Sichere sie vor einer Wiederherstellung separat." },
          { cmd: "sudo btrfs subvolume list /" },
          { cmd: "sudo snapper -c root list", note: "System-Snapshots. Sie sind Copy-on-Write: Sie brauchen fast keinen Platz, bis sich Dateien ändern." },
          { cmd: "sudo snapper -c root create -d \"vor dem Experiment\"", note: "Ein manueller Snapshot vor riskanten Änderungen." },
          { cmd: "sudo snapper -c root status 41..42", noRun: true, note: "Was sich zwischen zwei Snapshots geändert hat." },
        ] },
        { title: "Komprimierung und Zustand", blocks: [
          { p: "FurrOS hängt Btrfs mit zstd-Komprimierung ein: Dateien brauchen weniger Platz auf dem Datenträger und lassen sich oft sogar schneller lesen." },
          { cmd: "sudo pacman -S compsize && sudo compsize /usr", note: "Wie viel die Komprimierung wirklich spart." },
          { cmd: "sudo btrfs filesystem usage /", note: "Das genaue Bild des Speicherplatzes (df lügt unter Btrfs)." },
          { cmd: "sudo btrfs scrub start / && sudo btrfs scrub status /", note: "Alle Daten gegen ihre Prüfsummen prüfen. Lohnt sich einmal im Monat." },
          { warn: "<code>btrfs check --repair</code> ist das letzte Mittel, nur auf Rat von Leuten, die sich auskennen, und mit einem Backup. Es kann alles noch schlimmer machen." },
          { say: "Ein Snapshot ist kein Backup. Er liegt auf demselben Datenträger. Stirbt der Datenträger, sterben die Snapshots mit. Backups gehören auf einen anderen Datenträger, Zitronen in den Kühlschrank 🍋" },
        ] },
      ],
      quiz: [
        { q: "Warum fehlt /home bei der üblichen Btrfs-Aufteilung von FurrOS im Snapshot von @?", a: ["home ist ein eigenes Subvolume, @home", "Snapper kann nicht zurücksetzen", "Dateien in home sind schreibgeschützt"], ok: 0 },
        { q: "Was prüft Btrfs-Daten gegen ihre Prüfsummen?", a: ["btrfs scrub", "fsck.vfat", "rm -rf"], ok: 0 },
        { q: "Ersetzen Snapshots Backups?", a: ["Nein, Snapshots liegen auf demselben Datenträger", "Ja, vollständig", "Nur auf SSDs"], ok: 0 },
      ],
    },
    {
      id: "d-units", mood: "hoodie", badge: "🍋 Im Dienst", title: "Deine eigenen Dienste und Timer",
      intro: "Unit-Dateien schreiben, Drop-in-Änderungen und Timer statt cron.",
      lessons: [
        { title: "Dein eigener Dienst", blocks: [
          { p: "Ein Dienst wird durch eine <b>Unit</b>-Datei beschrieben. Deine eigenen System-Units kommen nach <code>/etc/systemd/system/</code>, Benutzer-Units nach <code>~/.config/systemd/user/</code>." },
          { cmd: "[Unit]\nDescription=Mein Bot\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nExecStart=/home/furry/bot/run.sh\nRestart=on-failure\n\n[Install]\nWantedBy=default.target", noRun: true, note: "~/.config/systemd/user/bot.service — ein Bot, der neu startet, wenn er abstürzt." },
          { cmd: "systemctl --user daemon-reload && systemctl --user enable --now bot", noRun: true },
          { cmd: "loginctl enable-linger $USER", noRun: true, note: "So laufen Benutzerdienste auch dann, wenn du nicht angemeldet bist." },
        ] },
        { title: "Änderungen und Timer", blocks: [
          { p: "System-Unit-Dateien bearbeitet man nicht direkt (ein Update würde sie überschreiben). Nimm stattdessen ein <b>Drop-in</b>:" },
          { cmd: "sudo systemctl edit sddm", noRun: true, note: "Öffnet einen Editor für eine Override-Datei. Was du dort schreibst, übersteht Updates." },
          { p: "Ein Timer besteht aus einer .timer- und einer .service-Datei mit demselben Namen:" },
          { cmd: "[Timer]\nOnCalendar=daily\nPersistent=true\n\n[Install]\nWantedBy=timers.target", noRun: true, note: "backup.timer: startet backup.service einmal am Tag. Persistent — holt einen verpassten Lauf nach, wenn der PC aus war." },
          { cmd: "systemd-analyze calendar \"Mon *-*-* 10:00\"", note: "Einen Zeitplan prüfen: wann er das nächste Mal auslöst." },
          { say: "Timer schlagen cron: Alles ist in <code>systemctl list-timers</code> sichtbar, die Protokolle stehen in journalctl, und verpasste Läufe werden nachgeholt. Ein saurer Rat, aber wahr 🍋" },
        ] },
      ],
      quiz: [
        { q: "Wohin gehören deine eigenen Benutzerdienste?", a: ["~/.config/systemd/user/", "/boot", "/tmp"], ok: 0 },
        { q: "Was ist der richtige Weg, einen Systemdienst zu ändern?", a: ["sudo systemctl edit name (ein Drop-in)", "Die Datei in /usr/lib/systemd direkt bearbeiten", "Es gibt keinen"], ok: 0 },
        { q: "Was bewirkt Persistent=true in einem Timer?", a: ["Holt einen verpassten Lauf nach", "Verhindert das Stoppen", "Läuft jede Sekunde"], ok: 0 },
      ],
    },
    {
      id: "d-net", mood: "wave", badge: "🍋 Netzwerkadmin", title: "Netzwerk von innen",
      intro: "NetworkManager im Terminal, DNS, /etc/hosts, ufw-Regeln und ein VPN, das auch dort funktioniert, wo VPNs gesperrt werden.",
      lessons: [
        { title: "Verbindungen und DNS", blocks: [
          { cmd: "nmcli connection show" },
          { cmd: "nmcli connection modify \"Mein Netzwerk\" ipv4.dns \"1.1.1.1 9.9.9.9\" ipv4.ignore-auto-dns yes", noRun: true, note: "Ein eigener DNS für ein Netzwerk. Anwenden: nmcli connection up \"Mein Netzwerk\"." },
          { p: "<code>/etc/hosts</code> ist ein lokales „Telefonbuch“: Name → IP. Praktisch für Heimserver:" },
          { cmd: "192.168.1.50  pi.home", noRun: true, note: "Eine Zeile in /etc/hosts. Jetzt geht ssh furry@pi.home." },
        ] },
        { title: "Firewall und VPN", blocks: [
          { cmd: "sudo ufw allow from 192.168.1.0/24 to any port 22 proto tcp", noRun: true, note: "SSH nur aus dem Heimnetz." },
          { cmd: "sudo ufw status numbered", note: "Regeln mit Nummern; eine löschen: sudo ufw delete N." },
          { p: "<b>VPN, ehrlich gesagt:</b> Reines <b>WireGuard</b> ist im Kernel eingebaut und sehr schnell, wird in Russland aber (wie OpenVPN) oft abgeschnitten: Die Sperre erkennt das Protokoll selbst. Es funktioniert dort, wo es nicht gesperrt ist, zum Beispiel um an deinen eigenen Heimserver zu kommen. Die Konfiguration kommt nach <code>/etc/wireguard/wg0.conf</code>:" },
          { cmd: "sudo pacman -S wireguard-tools && sudo wg-quick up wg0", noRun: true, note: "Trennen: sudo wg-quick down wg0." },
          { p: "Wenn sich WireGuard nicht verbindet, brauchst du ein getarntes Protokoll. <b>AmneziaWG</b> ist ein WireGuard-Fork, der die erkennbaren Pakete verbirgt. Am einfachsten geht es mit der App <b>AmneziaVPN</b> aus dem AUR: Füge den Schlüssel oder die Konfiguration deines VPN-Anbieters (oder deines eigenen Amnezia-Servers) ein und drücke Verbinden:" },
          { cmd: "yay -S amneziavpn-bin", noRun: true, note: "Für das Terminal gibt es amneziawg-tools + amneziawg-dkms (AUR): Konfiguration in /etc/amnezia/amneziawg/awg0.conf, Start mit sudo awg-quick up awg0." },
          { p: "Wenn dein Anbieter dir ein <b>VLESS-/Reality-Abo</b> gibt (einen Link vless://… oder eine Abo-URL), brauchst du dafür einen Client: <b>Throne</b> (früher NekoRay) oder <b>Hiddify</b>. Beide sind im AUR: Füge den Link ein, und fertig:" },
          { cmd: "yay -S throne-bin", noRun: true, note: "Oder yay -S hiddify. AUR-Pakete werden von Menschen gemacht, nicht von Arch: Prüfe, was du installierst, und nimm Schlüssel nur von deinem eigenen Anbieter." },
          { say: "Eine Firewall-Regel ist ein Schloss: Schreibe die engste, die funktioniert. „Alles für alle öffnen“ ist keine Einstellung, sondern Limonade statt einer Zitrone 🍋" },
        ] },
      ],
      quiz: [
        { q: "Wofür ist /etc/hosts?", a: ["Namen lokal IP-Adressen zuordnen", "WLAN-Passwörter speichern", "Eine Paketliste"], ok: 0 },
        { q: "Wie erlaubst du SSH nur aus dem Heimnetz?", a: ["ufw allow from 192.168.1.0/24 to any port 22", "ufw disable", "ufw allow 22 from everyone"], ok: 0 },
        { q: "WireGuard verbindet sich wegen einer Sperre nicht. Was solltest du versuchen?", a: ["AmneziaWG (die App AmneziaVPN) oder einen VLESS/Reality-Client", "Den Kernel neu installieren", "Die Firewall ausschalten"], ok: 0 },
      ],
    },
    {
      id: "d-sshd", mood: "grr", badge: "🍋 Serverbetreiber", title: "Dein eigener SSH-Server",
      intro: "Nur Schlüssel, kein root und Tunnel.",
      lessons: [
        { title: "Die Schrauben anziehen", blocks: [
          { cmd: "sudo pacman -S openssh && sudo systemctl enable --now sshd", noRun: true },
          { p: "Die Einstellungen kommen nach <code>/etc/ssh/sshd_config.d/</code> (deine eigene Datei, z. B. <code>10-furros.conf</code>):" },
          { cmd: "PermitRootLogin no\nPasswordAuthentication no\nKbdInteractiveAuthentication no", noRun: true, note: "Nur Schlüssel, kein root. Stelle zuerst sicher, dass die Anmeldung per Schlüssel funktioniert!" },
          { cmd: "sudo sshd -t && sudo systemctl reload sshd", noRun: true, note: "sshd -t prüft die Konfiguration. Ein Fehler dort kann dich aussperren." },
          { warn: "SSH auf einem entfernten Server bearbeiten? Lass eine zweite Sitzung offen, bis du die neue Anmeldung getestet hast. Sonst kannst du dich aussperren." },
        ] },
        { title: "Tunnel", blocks: [
          { cmd: "ssh -L 8080:localhost:80 user@server", noRun: true, note: "Das Webpanel des Servers (Port 80) öffnet sich auf deinem localhost:8080. Nichts muss ins Internet freigegeben werden." },
          { cmd: "ssh -D 1080 user@server", noRun: true, note: "Ein SOCKS-Proxy über den Server." },
          { cmd: "sudo journalctl -u sshd | grep -i failed | tail", note: "Wer versucht hat, ein Passwort zu erraten." },
          { say: "Ein Server mit Passwort und offenem Port 22 wird innerhalb von Minuten nach dem Start angegriffen. Nimm Schlüssel, und die Bots können sich in die Ecke setzen. Mit einer Zitrone 🍋" },
        ] },
      ],
      quiz: [
        { q: "Was musst du vor PasswordAuthentication no tun?", a: ["Sicherstellen, dass die Anmeldung per Schlüssel funktioniert", "Die Schlüssel löschen", "Die Firewall ausschalten"], ok: 0 },
        { q: "Wie prüfst du die sshd-Konfiguration auf Fehler?", a: ["sudo sshd -t", "ssh -v", "cat sshd"], ok: 0 },
        { q: "Was macht ssh -L 8080:localhost:80?", a: ["Leitet den Port des Servers zu dir weiter", "Öffnet den Port ins Internet", "Löscht Port 80"], ok: 0 },
      ],
    },
    {
      id: "d-perf", mood: "timer", badge: "🍋 Übertakter", title: "Leistung",
      intro: "Wo es hakt: CPU, Arbeitsspeicher, Datenträger. zram, Governors und Temperaturen.",
      lessons: [
        { title: "Den Engpass finden", blocks: [
          { table: { head: ["Werkzeug", "Was es zeigt"], rows: [
            ["<code>btop</code>", "Alles auf einmal, hübsch: CPU, Speicher, Datenträger, Netzwerk, Prozesse"],
            ["<code>sudo iotop</code>", "Wer den Datenträger belastet"], ["<code>free -h</code>", "Speicher und Swap"],
            ["<code>sensors</code>", "Temperaturen (Paket lm_sensors)"], ["<code>nvtop</code>", "GPU-Auslastung"],
            ["<code>journalctl -k -p 4</code>", "Kernel-Warnungen: Überhitzung, Datenträgerfehler"],
          ] } },
          { cmd: "sudo pacman -S btop lm_sensors nvtop iotop" },
        ] },
        { title: "Speicher und CPU", blocks: [
          { p: "<b>zram</b> ist komprimierter Swap direkt im Arbeitsspeicher: Wenn der RAM knapp wird, wird das System viel weniger langsam als mit Swap auf dem Datenträger." },
          { cmd: "zramctl", note: "Ist zram da? Zum Einrichten: das Paket zram-generator und /etc/systemd/zram-generator.conf." },
          { p: "Der <b>Governor</b> entscheidet, wie schnell die CPU ihren Takt erhöht:" },
          { cmd: "cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor" },
          { cmd: "powerprofilesctl set performance", noRun: true, note: "Das Profil performance (oder balanced / power-saver). Praktisch vor dem Spielen; auf einem Laptop kostet es Akku." },
          { say: "Erst messen, dann optimieren. Ein „Internet-Tweak“ ohne Messung ist Wahrsagerei mit Zitronenkernen 🍋" },
        ] },
      ],
      quiz: [
        { q: "Was ist zram?", a: ["Komprimierter Swap im RAM", "Eine neue Art von SSD", "Ein GPU-Treiber"], ok: 0 },
        { q: "Was zeigt, wer den Datenträger belastet?", a: ["iotop", "ping", "ls"], ok: 0 },
        { q: "Was solltest du vor Leistungs-Tweaks tun?", a: ["Messen, wo der Engpass ist", "Alles auf einmal ändern", "Das System neu installieren"], ok: 0 },
      ],
    },
    {
      id: "d-gpu", mood: "wave", badge: "🍋 Pixelzauberer", title: "Grafik: Wayland, X11, Treiber",
      intro: "Mesa und NVIDIA, Wayland gegen X11, Hybridgrafik und Vulkan prüfen.",
      lessons: [
        { title: "Wer das Bild zeichnet", blocks: [
          { p: "<b>Mesa</b> ist der offene Treiber-Stack für AMD und Intel; er steckt im Kernel und funktioniert sofort. Für NVIDIA: <code>nvidia-open</code> (RTX und GTX 16xx) oder <code>nvidia-580xx</code> aus [furros] (GTX 750–10xx). Was installiert ist, siehst du mit <code>furros-drivers</code>." },
          { cmd: "echo $XDG_SESSION_TYPE", note: "wayland oder x11: worauf deine Sitzung läuft." },
          { cmd: "sudo pacman -S vulkan-tools mesa-utils && vulkaninfo --summary && glxinfo -B", noRun: true, note: "Welche GPU und welchen Treiber Vulkan und OpenGL verwenden." },
          { p: "<b>Wayland</b> ist das neue Anzeigeprotokoll: flüssiger, sicherer, besser bei gemischten Bildwiederholraten. <b>X11</b> ist das alte, aber manche Programme gibt es noch nur dort. Sie laufen unter Wayland über <b>Xwayland</b>." },
        ] },
        { title: "Hybridgrafik und NVIDIA", blocks: [
          { p: "Ein Laptop mit zwei GPUs: Standardmäßig läuft die integrierte (das spart Akku), und schwere Sachen laufen auf der dedizierten:" },
          { cmd: "prime-run steam", noRun: true, note: "Das Paket nvidia-prime. Für AMD+AMD: DRI_PRIME=1 programm." },
          { cmd: "cat /sys/module/nvidia_drm/parameters/modeset", note: "Y — der Modus, den Wayland mit NVIDIA braucht, ist aktiv." },
          { say: "Schwarzer Bildschirm bei NVIDIA nach einem Update? Fast immer passt der Treiber nicht zum Kernel. Konsole (Strg+Alt+F3), <code>sudo pacman -Syu</code>, neu starten. Oder der LTS-Ersatzkernel 🍋" },
        ] },
      ],
      quiz: [
        { q: "Woran erkennst du, ob du unter Wayland oder X11 läufst?", a: ["echo $XDG_SESSION_TYPE", "uname -r", "ls /wayland"], ok: 0 },
        { q: "Was ist Xwayland?", a: ["Eine Möglichkeit, X11-Programme in Wayland auszuführen", "Ein neuer Desktop", "Ein NVIDIA-Treiber"], ok: 0 },
        { q: "Wie startest du ein Programm auf der dedizierten NVIDIA-GPU eines Laptops?", a: ["prime-run programm", "sudo programm", "nvidia programm --fast"], ok: 0 },
      ],
    },
    {
      id: "d-pkg", mood: "hoodie", badge: "🍋 Paketierer", title: "Dein eigenes Paket und Repository",
      intro: "Eine PKGBUILD schreiben, mit namcap prüfen und ein eigenes Repository aufbauen.",
      lessons: [
        { title: "Eine PKGBUILD von Grund auf", blocks: [
          { p: "Dein eigenes Skript oder Programm installierst du am besten als Paket: pacman kennt seine Dateien, aktualisiert es und entfernt es sauber." },
          { cmd: "pkgname=lemon-timer\npkgver=1.0\npkgrel=1\npkgdesc=\"Ein Timer mit einer Zitrone\"\narch=(any)\nlicense=(MIT)\ndepends=(bash libnotify)\nsource=(lemon-timer)\nsha256sums=(SKIP)\n\npackage() {\n  install -Dm755 lemon-timer \"$pkgdir/usr/bin/lemon-timer\"\n}", noRun: true, note: "Eine PKGBUILD neben dem Skript lemon-timer." },
          { cmd: "updpkgsums && makepkg --sign", noRun: true },
          { cmd: "namcap PKGBUILD *.pkg.tar.zst", noRun: true, note: "Prüft auf häufige Fehler: Abhängigkeiten, Berechtigungen, Pfade." },
          { tip: "Setze statt SKIP echte Prüfsummen ein: <code>updpkgsums</code> (Paket pacman-contrib) berechnet sie für dich." },
        ] },
        { title: "Dein eigenes Repository", blocks: [
          { p: "Mehrere eigene Pakete für mehrere Computer hält man am einfachsten in einem Repository, genau wie FurrOS es mit seinem [furros] macht:" },
          { cmd: "repo-add --sign --include-sigs /srv/lemon/lemon.db.tar.zst /srv/lemon/*.pkg.tar.zst", noRun: true },
          { cmd: "[lemon]\nSigLevel = Required TrustedOnly\nServer = file:///srv/lemon", noRun: true, note: "Ein Abschnitt in /etc/pacman.conf. Prüfe auf jedem Computer den Fingerabdruck des Signaturschlüssels, bevor du ihm in pacman vertraust. Nur der Herausgeber sollte in /srv/lemon schreiben dürfen." },
          { say: "Genau so liefert FurrOS deine Hintergründe, Lapas Schule und Treiber aus: signierte Pakete im Repository [furros], aktualisiert mit einem einfachen <code>pacman -Syu</code> 🍋" },
        ] },
      ],
      quiz: [
        { q: "Wohin legt package() die Dateien?", a: ["In $pkgdir, das dann zum Paket wird", "Direkt nach /usr", "In deinen Home-Ordner"], ok: 0 },
        { q: "Was prüft ein Paket auf häufige Fehler?", a: ["namcap", "ping", "grep"], ok: 0 },
        { q: "Welcher Befehl erstellt eine Repository-Datenbank?", a: ["repo-add", "pacman -Syu", "mkinitcpio"], ok: 0 },
      ],
    },
    {
      id: "d-containers", mood: "wave", badge: "🍋 Container-Kapitän", title: "Container",
      intro: "Podman und Docker, distrobox für Programme anderer Distributionen, Flatpak-Berechtigungen.",
      lessons: [
        { title: "Podman und Docker", blocks: [
          { p: "Ein Container ist eine isolierte Kiste mit einem eigenen Mini-System. Das Programm darin stört das Hauptsystem nicht und wird mit einem Befehl entfernt." },
          { cmd: "sudo pacman -S podman && podman run --rm -it archlinux bash", noRun: true, note: "Ein sauberes Arch im Container. --rm — beim Beenden löschen. Podman funktioniert ohne root." },
          { cmd: "podman ps -a && podman images", noRun: true, note: "Container und Images. Aufräumen: podman system prune." },
          { p: "Docker funktioniert ähnlich (<code>sudo pacman -S docker && sudo systemctl enable --now docker</code>), aber über einen Dienst mit root-Rechten." },
        ] },
        { title: "distrobox und Flatpak", blocks: [
          { p: "<b>distrobox</b> führt eine andere Distribution in einem Container aus, aber mit deinem Home-Ordner, Ton und Grafik. Ein Programm, das es nur für Ubuntu gibt? Kein Problem:" },
          { cmd: "sudo pacman -S distrobox podman && distrobox create -n ubuntu -i ubuntu:24.04 && distrobox enter ubuntu", noRun: true },
          { cmd: "distrobox-export --app programmname", noRun: true, note: "Im Container: das Programm ins FurrOS-Menü aufnehmen." },
          { p: "Die Berechtigungen von Flatpak-Programmen (Ordner, Geräte) lassen sich in <b>Flatseal</b> leicht ansehen und ändern:" },
          { cmd: "flatpak install flathub com.github.tchx84.Flatseal", noRun: true },
          { say: "Willst du etwas Zwielichtiges ausprobieren? Mach es in einem Container. Hat es dir nicht gefallen — lösche die Kiste, das System bleibt sauber. Wie eine Zitrone in der Tüte: nichts tropft 🍋" },
        ] },
      ],
      quiz: [
        { q: "Was macht podman run --rm?", a: ["Löscht den Container beim Beenden", "Löscht das Image", "Löscht podman"], ok: 0 },
        { q: "Wofür ist distrobox?", a: ["Programme anderer Distributionen wie native auszuführen", "WLAN zu beschleunigen", "Btrfs-Snapshots anzulegen"], ok: 0 },
        { q: "Wo kannst du die Berechtigungen von Flatpak-Programmen leicht ändern?", a: ["Flatseal", "GRUB", "htop"], ok: 0 },
      ],
    },
    {
      id: "d-vm", mood: "timer", badge: "🍋 VM-Bändiger", title: "Virtuelle Maschinen",
      intro: "KVM/QEMU und virt-manager: Windows oder ein anderes Linux in einem Fenster.",
      lessons: [
        { title: "KVM installieren", blocks: [
          { cmd: "grep -Ec '(vmx|svm)' /proc/cpuinfo", note: "Mehr als null — die CPU unterstützt Virtualisierung. Bei 0 aktiviere VT-x/AMD-V (SVM) im BIOS." },
          { cmd: "sudo pacman -S qemu-desktop libvirt virt-manager dnsmasq edk2-ovmf swtpm", noRun: true, note: "edk2-ovmf — UEFI, swtpm — das TPM, das Windows 11 braucht." },
          { cmd: "sudo systemctl enable --now libvirtd && sudo usermod -aG libvirt $USER", noRun: true, note: "Melde dich ab und wieder an, damit die Gruppe wirksam wird." },
          { p: "Öffne dann den <b>Virtual Machine Manager</b>, klicke auf „Neue VM erstellen“ und wähle ein ISO. Für einfache Fälle gibt es auch <b>GNOME Boxes</b>." },
        ] },
        { title: "Schnell machen", blocks: [
          { ul: [
            "Datenträger und Netzwerk — der Typ <b>virtio</b>: viel schneller als emulierte. Windows braucht die virtio-win-Treiber (ein ISO von der Fedora-Seite).",
            "CPU — der Modus <b>host-passthrough</b>.",
            "Gib der VM nicht mehr als die Hälfte deiner Kerne und deines Speichers; der Host muss ja auch leben.",
            "VM-Snapshots vor Experimenten, genau wie bei FurrOS selbst.",
          ] },
          { say: "Eine VM ist der beste Übungsplatz. Willst du den Bootloader kaputtmachen, um zu lernen, wie man ihn repariert? Mach ihn dort kaputt, nicht auf deinem Hauptsystem 🍋" },
        ] },
      ],
      quiz: [
        { q: "Wie prüfst du, ob die CPU Virtualisierung unterstützt?", a: ["grep -Ec '(vmx|svm)' /proc/cpuinfo", "uname -r", "lsusb"], ok: 0 },
        { q: "Welcher Datenträger- und Netzwerktyp ist in KVM am schnellsten?", a: ["virtio", "IDE", "floppy"], ok: 0 },
        { q: "Welcher Gruppe trittst du für libvirt bei?", a: ["libvirt", "wheel", "audio"], ok: 0 },
      ],
    },
    {
      id: "d-security", mood: "grr", badge: "🍋 Paranoid", title: "Sicherheit für Fortgeschrittene",
      intro: "LUKS-Verschlüsselung, sudoers, pacman-Schlüssel und Secure Boot.",
      lessons: [
        { title: "Verschlüsselung und sudo", blocks: [
          { p: "<b>LUKS</b> verschlüsselt eine ganze Partition: Wird dein Laptop gestohlen, lassen sich die Daten ohne das Passwort nicht lesen. Einen USB-Stick verschlüsseln:" },
          { cmd: "sudo cryptsetup luksFormat /dev/sdX1", noRun: true, note: "LÖSCHT alles auf der Partition! Danach: sudo cryptsetup open /dev/sdX1 secret && sudo mkfs.ext4 /dev/mapper/secret" },
          { cmd: "sudo cryptsetup luksDump /dev/sdX1", noRun: true, note: "Details zur Verschlüsselung und den Schlüssel-Slots." },
          { p: "sudo-Rechte bearbeitet man nur mit <code>visudo</code>: Es prüft die Syntax, sodass du dich nicht aus sudo aussperren kannst." },
          { cmd: "sudo EDITOR=nano visudo -f /etc/sudoers.d/10-furry", noRun: true },
          { warn: "Eine kaputte sudoers = kein sudo. Also nur visudo — niemals mit einem normalen Editor bearbeiten." },
        ] },
        { title: "Schlüssel und Secure Boot", blocks: [
          { p: "pacman prüft die Signatur jedes Pakets. Wenn es sich über Schlüssel beschwert (passiert nach einer langen Pause):" },
          { cmd: "sudo pacman -Sy archlinux-keyring furros-keyring && sudo pacman -Su", noRun: true },
          { cmd: "pacman-key --list-keys | grep -i furros", note: "Der Schlüssel des Repositorys [furros] ist vorhanden." },
          { p: "<b>Secure Boot</b> lässt sich unter Linux mit eigenen Schlüsseln über <b>sbctl</b> einschalten (<code>sbctl status</code>, <code>sbctl create-keys</code>, <code>sbctl enroll-keys -m</code>, danach Bootloader und Kernel signieren). Das ist eine anspruchsvolle Einrichtung: Lies das Arch-Wiki und halte einen FurrOS-USB-Stick bereit." },
          { say: "Sicherheit besteht aus Schichten: Updates, Firewall, Schlüssel, Verschlüsselung, Backups. Keine Schicht ist perfekt; zusammen sind sie eine Festung. Selbst eine Zitrone hat eine Schale 🍋" },
        ] },
      ],
      quiz: [
        { q: "Womit bearbeitest du sudo-Rechte?", a: ["visudo", "nano /etc/sudoers direkt", "chmod 777"], ok: 0 },
        { q: "Was macht cryptsetup luksFormat mit einer Partition?", a: ["Erstellt eine verschlüsselte Partition und löscht die Daten", "Prüft den Datenträger", "Beschleunigt den Datenträger"], ok: 0 },
        { q: "pacman beschwert sich über Schlüssel. Was aktualisierst du zuerst?", a: ["archlinux-keyring (und furros-keyring)", "Den Kernel", "Firefox"], ok: 0 },
      ],
    },
    {
      id: "d-rescue", mood: "grr", badge: "🍋 Wiederbeleber", title: "Knallharte Reparaturen",
      intro: "Ermittle, wo der Start abbrach, prüfe das letzte Update und finde die verwendeten Partitionen.",
      lessons: [
        { title: "Typische Abstürze", blocks: [
          { table: { head: ["Problem", "Lösung"], rows: [
            ["„unable to lock database“", "Prüfe, ob ein Installer oder Paketmanager läuft, und warte auf den Abschluss. Bleibt der Fehler bestehen, sichere das Protokoll und ermittle den Besitzer der Sperre."],
            ["Ein Update wurde unterbrochen (Strom, Akku)", "Prüfe im installierten System <code>furros-update --history</code> und <code>/var/log/pacman.log</code>. Ermittle den unterbrochenen Schritt und prüfe vor dem nächsten Update die Bootpartitionen."],
            ["„invalid or corrupted package (PGP signature)“", "Den Schlüsselbund aktualisieren (siehe das vorige Kapitel)"],
            ["Das FurrBoot-Menü ist nach Windows verschwunden", "Prüfe Bootreihenfolge und Einträge im Firmwaremenü. Behalte den Windows-Eintrag. Fehlt FurrOS, starte das Live-System und prüfe vor der Reparatur die Partitionen."],
            ["Die Grafik startet nicht", "Strg+Alt+F3. <code>journalctl -b -p 3</code> zeigt Fehler des aktuellen Starts und <code>journalctl -b -1 -p 3</code> die des vorigen, sofern das Protokoll noch vorliegt."],
          ] } },
          { p: "Falls das Menü Änderungen für einen Start erlaubt, fordert <code>systemd.unit=rescue.target</code> den Rettungsmodus an. Das Root-Passwort kann erforderlich sein. Ist dieser Weg nicht verfügbar, nutze das Live-System und sichere vor der Reparatur das Protokoll." },
        ] },
        { title: "Vor dem Wechsel in eine chroot-Umgebung", blocks: [
          { p: "Starte das Live-System. Prüfe Modell und Größe des Laufwerks. Die Reihenfolge der Geräte kann sich ändern. Ermittle zuerst Dateisystemtypen und UUIDs." },
          { cmd: "lsblk -f", noRun: true, note: "Vergleiche die UUIDs mit der <code>/etc/fstab</code> des installierten Systems. Prüfe bei Btrfs das Root-Subvolume, üblicherweise <code>@</code>. ext4 hat keine Subvolumes. Der LUKS-Container und das darin liegende Dateisystem haben verschiedene UUIDs." },
          { p: "Ermittle zuerst die Wurzel, dann gegebenenfalls das separate <code>/boot</code> und danach das darunter liegende <code>/boot/efi</code>. Manchmal ist die ESP direkt unter <code>/boot</code> eingehängt. Windows kann dieselbe Partition nutzen. Bewahre ihren Inhalt." },
          { warn: "Eine chroot-Umgebung braucht die richtigen Einhängepunkte. Prüfe sie vor dem Schreiben. Ist die Aufteilung unklar, halte an, sichere deine Daten und bitte um Hilfe. Formatieren oder ein neuerstelltes initramfs-Abbild könnten den Start verhindern." },
        ] },
      ],
      quiz: [
        { q: "Was prüfst du zuerst bei gesperrter pacman-Datenbank?", a: ["Ob gerade eine Installation oder ein Update läuft", "Das System neu installieren", "pacman entfernen"], ok: 0 },
        { q: "Wie startest du aus dem Bootmenü in einen minimalen Modus?", a: ["systemd.unit=rescue.target anhängen", "F12 drücken", "quiet anhängen"], ok: 0 },
        { q: "Wie siehst du Fehler des vorigen Starts?", a: ["journalctl -b -1 -p 3", "dmesg --future", "pacman -Qe"], ok: 0 },
      ],
    },
    {
      id: "d-final", mood: "wave", badge: "🍋 FurrOS-Meister", title: "Danyoks Abschluss",
      intro: "Git, Fehlerberichte, das Arch-Wiki und wie du FurrOS helfen kannst.",
      lessons: [
        { title: "Git in fünf Minuten", blocks: [
          { cmd: "git clone https://github.com/FurrOS-linux/FurrOS.git && cd FurrOS", noRun: true },
          { table: { head: ["Befehl", "Was er tut"], rows: [
            ["<code>git status</code>", "Was sich geändert hat"], ["<code>git diff</code>", "Die Änderungen selbst"],
            ["<code>git add datei</code>", "Zum Speichern vormerken"], ["<code>git commit -m \"was ich getan habe\"</code>", "Eine Version speichern"],
            ["<code>git log --oneline</code>", "Verlauf"], ["<code>git switch -c fix-typo</code>", "Ein neuer Branch für deine Änderungen"],
          ] } },
          { tip: "Deine Konfigurationen in git zu halten ist eine großartige Gewohnheit: Jede schlechte Änderung lässt sich zurückrollen, und der Umzug auf einen neuen Computer braucht einen Befehl." },
        ] },
        { title: "Wie du helfen kannst", blocks: [
          { ul: [
            "<b>Ein guter Fehlerbericht</b>: was du getan hast, was du erwartet hast, was passiert ist, die Version (<code>fastfetch</code>), ein Protokoll (<code>journalctl -b -p 3</code> oder <code>/var/log/furros-install.log</code>).",
            "Einen Fehler in einer Übersetzung oder Lektion gefunden? Schreib im FurrOS-Discord oder eröffne ein Issue auf GitHub.",
            "Das <b>Arch-Wiki</b> wird von Nutzern wie dir geschrieben. Etwas Falsches gefunden? Korrigiere es — das beste Geschenk an die Linux-Welt.",
            "Hilf Neulingen im Chat: Einem anderen etwas zu erklären ist der beste Weg, es selbst zu verstehen.",
          ] },
          { say: "Das war's. Drei Lehrer, zweiundvierzig Kapitel. Du bist vom „Was ist ein Terminal“ bis zu chroot und eigenen Paketen gekommen. Lapa ist stolz, Pixie ist zufrieden, und von mir — eine Zitrone. Die hast du dir verdient 🍋🎓" },
        ] },
      ],
      quiz: [
        { q: "Was muss ein Fehlerbericht enthalten?", a: ["Die Schritte, was du erwartet hast, was passiert ist, und ein Protokoll", "Nur „es funktioniert nicht“", "Einen Screenshot deines Hintergrunds"], ok: 0 },
        { q: "Welcher Befehl speichert eine Version in git?", a: ["git commit", "git status", "git log"], ok: 0 },
        { q: "Wer schreibt das Arch-Wiki?", a: ["Nutzer — und du kannst es auch", "Nur Microsoft-Mitarbeiter", "Niemand, es schreibt sich von selbst"], ok: 0 },
      ],
    },
  ] },
};
