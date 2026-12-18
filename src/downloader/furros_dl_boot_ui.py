"""Windows-only instructions shown after the written USB drive has been verified."""

from html import escape
from pathlib import Path

from PySide6.QtCore import Qt, QThread
from PySide6.QtWidgets import (QCheckBox, QFileDialog, QHBoxLayout, QLabel, QMessageBox, QPushButton,
                               QStackedWidget, QTextBrowser, QVBoxLayout, QWidget)

import furros_dl_boot as boot
from furros_dl_layout import WorkAreaDialog


TEXT = {
    "title": ("Загрузка FurrOS с флешки", "Boot FurrOS from USB", "Rozruch FurrOS z pendrive’a", "Arrancar FurrOS desde USB",
        "FurrOS vom USB-Stick starten"),
    "loading": ("Определяю модель и режим загрузки…", "Checking this PC and its boot mode…",
                "Sprawdzam model i tryb rozruchu…", "Comprobando el equipo y su modo de arranque…",
        "Dieser PC und sein Startmodus werden geprüft…"),
    "preparation": ("Перед перезагрузкой", "Before restarting", "Przed ponownym uruchomieniem", "Antes de reiniciar",
        "Vor dem Neustart"),
    "prepare": (
        "Сохрани открытые файлы и сделай резервную копию важных данных. Если включены BitLocker или «Шифрование устройства», заранее проверь доступ к ключу восстановления с другого устройства. После изменения Secure Boot Windows может запросить этот ключ.",
        "Save your open files and back up your important data. If BitLocker or Device Encryption is on, make sure you can access your recovery key from another device. Windows may ask for it after a Secure Boot change.",
        "Zapisz otwarte pliki i zrób kopię ważnych danych. Jeśli działa funkcja BitLocker lub szyfrowanie urządzenia, sprawdź, czy możesz uzyskać klucz odzyskiwania na innym urządzeniu. Windows może go zażądać po zmianie Secure Boot.",
        "Guarda los archivos abiertos y haz una copia de tus datos importantes. Si usas BitLocker o Cifrado de dispositivo, comprueba que puedes acceder a la clave de recuperación desde otro dispositivo. Windows podría pedirla tras cambiar el Arranque seguro.",
        "Speichere offene Dateien und sichere wichtige Daten. Bei aktiviertem BitLocker oder aktivierter Geräteverschlüsselung solltest du von einem anderen Gerät aus auf deinen Wiederherstellungsschlüssel zugreifen können. Windows kann nach einer Änderung von Secure Boot danach fragen."),
    "microsoft": ("Как найти ключ восстановления BitLocker", "Find your BitLocker recovery key",
                  "Jak znaleźć klucz odzyskiwania BitLocker", "Cómo encontrar la clave de recuperación de BitLocker",
        "BitLocker-Wiederherstellungsschlüssel suchen"),
    "model": ("Модель по данным Windows", "Model reported by Windows", "Model wykryty przez Windows", "Modelo detectado por Windows",
        "Von Windows gemeldetes Modell"),
    "manual_model": (
        "Модель не определилась. Открой «Сведения о системе» (Win+R → msinfo32) и найди модель ПК или платы.",
        "The model is unknown. Open System Information (Win+R → msinfo32) and check the PC or motherboard model.",
        "Nie udało się ustalić modelu. Otwórz Informacje o systemie (Win+R → msinfo32) i sprawdź model komputera lub płyty głównej.",
        "No se pudo identificar el modelo. Abre Información del sistema (Win+R → msinfo32) y comprueba el modelo del equipo o la placa.",
        "Modell unbekannt. Öffne die Systeminformationen (Win+R → msinfo32) und prüfe das PC- oder Mainboard-Modell."),
    "legacy": (
        "Windows загружена в режиме Legacy BIOS. Пункт установки рядом с Windows в FurrOS требует UEFI. Не переключай Legacy/CSM на UEFI наугад. Иначе Windows может перестать загружаться.",
        "Windows started in Legacy BIOS mode. The FurrOS option to install alongside Windows requires UEFI. Leave Legacy/CSM as-is until you have a migration plan. Changing it can prevent Windows from starting.",
        "Windows działa w trybie Legacy BIOS. Instalacja FurrOS obok Windows wymaga UEFI. Zachowaj ustawienie Legacy/CSM, dopóki nie zaplanujesz migracji. Zmiana może uniemożliwić rozruch Windows.",
        "Windows se inició en modo Legacy BIOS. La opción de instalar FurrOS junto a Windows requiere UEFI. Conserva el ajuste Legacy/CSM hasta tener un plan de migración. Cambiarlo puede impedir que Windows arranque.",
        "Windows wurde im Legacy-BIOS-Modus gestartet. Für die Installation neben Windows benötigt FurrOS UEFI. Lass Legacy/CSM unverändert, bis du die Umstellung geplant hast. Sonst startet Windows möglicherweise nicht mehr."),
    "unknown": (
        "Режим загрузки неизвестен. Проверь «Режим BIOS» и «Состояние безопасной загрузки» в msinfo32. Для установки рядом с Windows нужен режим UEFI.",
        "The boot mode is unknown. Check BIOS Mode and Secure Boot State in msinfo32. Installing alongside Windows requires UEFI.",
        "Tryb rozruchu jest nieznany. Sprawdź Tryb systemu BIOS i Stan bezpiecznego rozruchu w msinfo32. Instalacja obok Windows wymaga UEFI.",
        "No se detectó el modo de arranque. Consulta Modo de BIOS y Estado de arranque seguro en msinfo32. La instalación junto a Windows requiere UEFI.",
        "Startmodus unbekannt. Prüfe in msinfo32 den BIOS-Modus und den sicheren Startzustand. Die Installation neben Windows erfordert UEFI."),
    "uefi": ("Windows загружена в режиме UEFI.", "Windows started in UEFI mode.", "Windows działa w trybie UEFI.", "Windows se inició en modo UEFI.",
        "Windows wurde im UEFI-Modus gestartet."),
    "dual_heading": ("Если хочешь сохранить Windows", "If you want to keep Windows",
                     "Jeśli chcesz zachować Windows", "Si quieres conservar Windows",
        "Wenn du Windows behalten möchtest"),
    "dual": (
        "Для установки рядом на том же диске нужен непрерывный участок нераспределённого места от 20 ГиБ. Если места мало, открой «Управление дисками» Windows и выбери «Сжать том». После полного выключения Windows загрузи флешку в UEFI и выбери «Рядом с Windows». Сверь диск и разделы на итоговом экране. Пункт «Весь диск» стирает выбранный диск.",
        "Installing on the same drive requires at least 20 GiB of contiguous unallocated space. If you need more space, open Windows Disk Management and choose Shrink Volume. Fully shut down Windows, boot the stick in UEFI mode and choose Install alongside Windows. Check the drive and partitions on the summary screen. The whole-disk option erases the selected drive.",
        "Instalacja na tym samym dysku wymaga co najmniej 20 GiB ciągłego, nieprzydzielonego miejsca. Jeśli miejsca jest za mało, w Zarządzaniu dyskami Windows wybierz Zmniejsz wolumin. Całkowicie wyłącz Windows, uruchom pendrive w UEFI i wybierz instalację obok Windows. Sprawdź dysk i partycje w podsumowaniu. Opcja całego dysku usuwa jego zawartość.",
        "Para instalar en el mismo disco se necesitan al menos 20 GiB contiguos sin asignar. Si falta espacio, abre Administración de discos de Windows y elige Reducir volumen. Apaga Windows por completo, arranca el USB en UEFI y elige Instalar junto a Windows. Revisa el disco y las particiones en el resumen. La opción de disco completo borra la unidad seleccionada.",
        "Auf demselben Laufwerk benötigst du mindestens 20 GiB zusammenhängenden, nicht zugeordneten Speicherplatz. Öffne bei Bedarf die Windows-Datenträgerverwaltung und wähle „Volume verkleinern“. Fahre Windows vollständig herunter, starte den Stick im UEFI-Modus und wähle „Neben Windows installieren“. Prüfe Laufwerk und Partitionen in der Übersicht. Die Option für das gesamte Laufwerk löscht alle Daten darauf."),
    "secure_on": (
        "Secure Boot включён. Отключи его в UEFI, чтобы загрузить FurrOS.",
        "Secure Boot is on. Turn it off in UEFI to start FurrOS.",
        "Secure Boot jest włączony. Wyłącz go w UEFI, aby uruchomić FurrOS.",
        "El Arranque seguro está activado. Desactívalo en UEFI para iniciar FurrOS.",
        "Secure Boot ist aktiviert. Deaktiviere es im UEFI, um FurrOS zu starten."),
    "secure_off": (
        "Secure Boot уже отключён. Переходи к выбору флешки.",
        "Secure Boot is already off. Continue to the USB boot menu.",
        "Secure Boot jest już wyłączony. Przejdź do menu rozruchu USB.",
        "El Arranque seguro ya está desactivado. Ve al menú de arranque USB.",
        "Secure Boot ist bereits deaktiviert. Weiter zum USB-Startmenü."),
    "secure_unknown": (
        "Проверь Secure Boot в UEFI. Для загрузки FurrOS этот параметр должен быть выключен.",
        "Check Secure Boot in UEFI. It needs to be off to start FurrOS.",
        "Sprawdź Secure Boot w UEFI. Ta funkcja musi być wyłączona, aby uruchomić FurrOS.",
        "Comprueba el Arranque seguro en UEFI. Debe estar desactivado para iniciar FurrOS.",
        "Prüfe Secure Boot im UEFI. Zum Starten von FurrOS muss es deaktiviert sein."),
    "secure_generic": (
        "Найди Secure Boot в разделе Boot, Security или Authentication. Выбери Disabled или Off, запиши исходное значение и сохрани изменения (Save & Exit). Названия зависят от модели. Оставь режим UEFI/Legacy и параметры TPM без изменений. Если настройка скрыта или заблокирована, сверься с инструкцией производителя.",
        "Look for Secure Boot under Boot, Security or Authentication. Choose Disabled or Off, note the original setting, then select Save & Exit. Names vary by model. Leave UEFI/Legacy mode and TPM settings as they are. If the setting is hidden or locked, check your device manual.",
        "Poszukaj Secure Boot w sekcji Boot, Security lub Authentication. Wybierz Disabled lub Off, zapisz poprzednie ustawienie i kliknij Save & Exit. Nazwy zależą od modelu. Zachowaj ustawienia UEFI/Legacy i TPM. Jeśli opcja jest ukryta lub zablokowana, zajrzyj do instrukcji urządzenia.",
        "Busca Secure Boot en Boot, Security o Authentication. Elige Disabled u Off, apunta el ajuste anterior y selecciona Save & Exit. Los nombres dependen del modelo. Conserva el modo UEFI/Legacy y los ajustes de TPM. Si la opción está oculta o bloqueada, consulta el manual del equipo.",
        "Suche unter Boot, Security oder Authentication nach Secure Boot. Notiere den ursprünglichen Wert, wähle Disabled oder Off und dann Save & Exit. Die Bezeichnungen hängen vom Modell ab. Lass UEFI/Legacy-Modus und TPM unverändert. Ist die Option verborgen oder gesperrt, schau im Gerätehandbuch nach."),
    "security_effect": (
        "Отключение Secure Boot уменьшает защиту при загрузке. Включай его обратно, только если все системы, которыми пользуешься, поддерживают загрузку с ним.",
        "Turning off Secure Boot reduces boot-time protection. Re-enable it only if all the systems you use support booting with it.",
        "Wyłączenie Secure Boot osłabia ochronę rozruchu. Włącz tę funkcję ponownie tylko wtedy, gdy wszystkie używane systemy obsługują rozruch z nią.",
        "Desactivar el Arranque seguro reduce la protección al arrancar. Vuelve a activarlo solo si todos los sistemas que usas pueden arrancar con él.",
        "Das Deaktivieren von Secure Boot verringert den Schutz beim Start. Aktiviere es erst wieder, wenn alle verwendeten Systeme damit starten können."),
    "manufacturer_hint": (
        "Ниже подсказка для семейства устройств этого ПК. Если меню выглядит иначе или флешка для другого ПК, сверь клавиши с руководством нужной модели.",
        "These are common settings for this PC’s device family. If the menu differs or the USB stick is for another PC, check that model’s manual.",
        "Poniżej typowe ustawienia rodziny tego komputera. Jeśli menu wygląda inaczej lub pendrive jest dla innego komputera, zajrzyj do instrukcji odpowiedniego modelu.",
        "Estas son opciones habituales de la familia de este equipo. Si el menú es distinto o el USB es para otro equipo, consulta el manual del modelo correspondiente.",
        "Das sind typische Einstellungen für diese Modellreihe. Weicht das Menü ab oder ist der Stick für einen anderen PC bestimmt, schau im Handbuch des jeweiligen Modells nach."),
    "official": ("Инструкция производителя", "Manufacturer’s instructions", "Instrukcja producenta", "Instrucciones del fabricante",
        "Anleitung des Herstellers"),
    "keys": ("Клавиши и меню на твоём ПК", "Keys and menus for this PC",
             "Klawisze i menu tego komputera", "Teclas y menús de este equipo",
        "Tasten und Menüs für diesen PC"),
    "generic_keys": (
        "На первом экране при включении ищи подсказки Setup и Boot Menu. Для точных клавиш открой руководство модели ПК или материнской платы.",
        "Look for Setup and Boot Menu on the first startup screen. Check the PC or motherboard manual for the exact keys.",
        "Na pierwszym ekranie po włączeniu poszukaj opisów Setup i Boot Menu. Dokładne klawisze znajdziesz w instrukcji komputera lub płyty głównej.",
        "Busca Setup y Boot Menu en la primera pantalla de encendido. Consulta las teclas exactas en el manual del equipo o de la placa.",
        "Achte beim Einschalten auf Setup und Boot Menu. Die genauen Tasten findest du im Handbuch des PCs oder Mainboards."),
    "usb_heading": ("Запусти установщик", "Start the installer", "Uruchom instalator", "Inicia el instalador",
        "Installer starten"),
    "usb_start": (
        "Оставь готовую флешку в USB-порту. Полное выключение завершает сеанс без быстрого запуска Windows. После него включи ПК и сразу открой разовое меню загрузки.",
        "Leave the written stick plugged in. A full shutdown ends the session without Windows Fast Startup. Then turn on the PC and open the one-time boot menu immediately.",
        "Zostaw nagrany pendrive podłączony. Całkowite wyłączenie zamyka sesję bez szybkiego uruchamiania Windows. Następnie włącz komputer i od razu otwórz jednorazowe menu rozruchu.",
        "Deja conectado el USB grabado. Un apagado completo cierra la sesión sin el Inicio rápido de Windows. Luego enciende el equipo y abre de inmediato el menú de arranque de una sola vez.",
        "Lass den beschriebenen Stick eingesteckt. Beim vollständigen Herunterfahren wird die Sitzung ohne Windows-Schnellstart beendet. Schalte danach den PC ein und öffne sofort das einmalige Startmenü."),
    "usb_uefi": (
        "Выбери «UEFI: название флешки» (иногда отображается только название). Дождись рабочего стола FurrOS и открой установщик.",
        "Select “UEFI: your USB drive” (some menus show just its name). Wait for the FurrOS desktop and open the installer.",
        "Wybierz pozycję „UEFI: nazwa pendrive’a” (czasami widać tylko nazwę). Poczekaj na pulpit FurrOS i otwórz instalator.",
        "Elige «UEFI: nombre del USB» (algunos menús solo muestran el nombre). Espera a que aparezca el escritorio de FurrOS y abre el instalador.",
        "Wähle „UEFI: dein USB-Stick“ (manchmal steht dort nur sein Name). Warte auf den FurrOS-Desktop und öffne den Installer."),
    "usb_legacy": (
        "Выбери флешку по названию в режиме Legacy для совместимой установки. Чтобы сохранить Windows, остановись и проверь требования к установке рядом.",
        "Select the USB drive by name in Legacy mode for a compatible installation. If you want to keep Windows, stop here and check the dual-boot requirements.",
        "W trybie Legacy wybierz pendrive według nazwy, aby uruchomić zgodną instalację. Jeśli chcesz zachować Windows, zatrzymaj się i sprawdź wymagania instalacji obok niego.",
        "Para una instalación compatible, selecciona el USB por su nombre en modo Legacy. Si quieres conservar Windows, detente aquí y comprueba los requisitos de arranque dual.",
        "Wähle für eine kompatible Installation den USB-Stick im Legacy-Modus anhand seines Namens aus. Möchtest du Windows behalten, halte hier an und prüfe die Dual-Boot-Voraussetzungen."),
    "usb_missing": (
        "Если флешки нет в меню, выключи ПК, подключи её напрямую к другому USB-порту и попробуй снова.",
        "If the stick is missing, shut down, plug it directly into another USB port and try again.",
        "Jeśli pendrive’a nie ma w menu, wyłącz komputer, podłącz go bezpośrednio do innego portu USB i spróbuj ponownie.",
        "Si el USB no aparece, apaga el equipo, conéctalo directamente a otro puerto USB e inténtalo otra vez.",
        "Fehlt der Stick, fahre den PC herunter, stecke ihn direkt in einen anderen USB-Anschluss und versuche es erneut."),
    "read": ("Я прочитал инструкцию", "I’ve read the instructions", "Instrukcja przeczytana", "He leído las instrucciones",
        "Ich habe die Anleitung gelesen"),
    "save": ("Сохранить инструкцию…", "Save instructions…", "Zapisz instrukcję…", "Guardar instrucciones…",
        "Anleitung speichern…"),
    "save_error": ("Не удалось сохранить файл.", "Could not save the file.", "Nie udało się zapisać pliku.", "No se pudo guardar el archivo.",
        "Die Datei konnte nicht gespeichert werden."),
    "continue": ("Дальше", "Continue", "Dalej", "Continuar",
        "Weiter"),
    "back": ("Назад", "Back", "Wstecz", "Atrás",
        "Zurück"),
    "close": ("Закрыть", "Close", "Zamknij", "Cerrar",
        "Schließen"),
    "actions": ("Что сделать дальше?", "What would you like to do next?", "Co chcesz teraz zrobić?", "¿Qué quieres hacer ahora?",
        "Was möchtest du als Nächstes tun?"),
    "action_hint": (
        "Оставь флешку подключённой. Сохрани файлы и закрой программы перед выключением или перезапуском. Все три варианта завершают работу Windows без быстрого запуска. Настройки гибернации и файла подкачки сохраняются.",
        "Leave the USB stick plugged in. Save your files and close your apps before shutting down or restarting. All three options close Windows without Fast Startup. Hibernation and paging settings stay unchanged.",
        "Zostaw pendrive podłączony. Przed wyłączeniem lub ponownym uruchomieniem zapisz pliki i zamknij programy. Wszystkie trzy opcje zamykają Windows bez szybkiego uruchamiania. Ustawienia hibernacji i pliku stronicowania pozostają bez zmian.",
        "Deja conectado el USB. Guarda tus archivos y cierra las aplicaciones antes de apagar o reiniciar. Las tres opciones cierran Windows sin inicio rápido. Se conservan los ajustes de hibernación y paginación.",
        "Lass den USB-Stick eingesteckt. Speichere deine Dateien und schließe alle Apps vor dem Herunterfahren oder Neustart. Alle drei Optionen beenden Windows ohne Schnellstart. Ruhezustand und Auslagerungsdatei bleiben unverändert."),
    "fw_unavailable": (
        "Прямой переход в UEFI доступен только при загрузке Windows в режиме UEFI. Можно полностью выключить ПК и открыть меню клавишей при включении.",
        "Restarting into UEFI requires Windows to be running in UEFI mode. You can fully shut down and use the startup key when you turn the PC on.",
        "Restart do UEFI wymaga, aby Windows działał w trybie UEFI. Możesz całkowicie wyłączyć komputer, a przy włączeniu użyć klawisza rozruchu.",
        "Reiniciar en UEFI requiere que Windows se haya iniciado en ese modo. Puedes apagar por completo y usar la tecla de arranque al encender el equipo.",
        "Der Neustart ins UEFI setzt voraus, dass Windows im UEFI-Modus läuft. Du kannst den PC ganz herunterfahren und beim Einschalten die entsprechende Taste drücken."),
    "firmware": ("Перезагрузиться в UEFI", "Restart into UEFI", "Uruchom ponownie do UEFI", "Reiniciar en UEFI",
        "Ins UEFI neu starten"),
    "firmware_detail": (
        "Откроются настройки UEFI. Проверь Secure Boot, затем выбери флешку через разовое меню загрузки.",
        "UEFI settings will open. Check Secure Boot, then pick the USB drive from the one-time boot menu.",
        "Otworzą się ustawienia UEFI. Sprawdź Secure Boot, a następnie wybierz pendrive w jednorazowym menu rozruchu.",
        "Se abrirá la configuración UEFI. Comprueba el Arranque seguro y elige el USB en el menú de arranque de una sola vez.",
        "Die UEFI-Einstellungen öffnen sich. Prüfe Secure Boot und wähle dann den USB-Stick im einmaligen Startmenü."),
    "startup": ("Открыть меню загрузки Windows", "Open Windows boot options",
                "Otwórz opcje rozruchu Windows", "Abrir las opciones de arranque de Windows",
        "Windows-Startoptionen öffnen"),
    "startup_detail": (
        "После перезагрузки найди «Использовать устройство» и выбери флешку, если она есть в списке.",
        "After restart, select Use a device and choose your USB stick if it appears in the list.",
        "Po restarcie wybierz Użyj urządzenia i wskaż pendrive, jeśli jest na liście.",
        "Tras reiniciar, selecciona Usar un dispositivo y elige el USB si aparece en la lista.",
        "Wähle nach dem Neustart „Ein Gerät verwenden“ und dann deinen USB-Stick, falls er angezeigt wird."),
    "shutdown": ("Полностью выключить ПК", "Shut down fully", "Całkowicie wyłącz komputer", "Apagar por completo",
        "Vollständig herunterfahren"),
    "shutdown_detail": (
        "ПК выключится без быстрого запуска. Включи его и сразу нажми клавишу меню загрузки из инструкции.",
        "The PC will shut down without Fast Startup. Turn it on and immediately press the boot-menu key from the guide.",
        "Komputer wyłączy się bez szybkiego uruchamiania. Włącz go i od razu naciśnij klawisz menu rozruchu podany w instrukcji.",
        "El equipo se apagará sin Inicio rápido. Enciéndelo y pulsa de inmediato la tecla del menú de arranque indicada en la guía.",
        "Der PC fährt ohne Schnellstart herunter. Schalte ihn ein und drücke sofort die in der Anleitung genannte Taste für das Startmenü."),
    "save_first": ("Сохрани открытые файлы перед продолжением.", "Save your open files before continuing.",
                   "Przed kontynuowaniem zapisz otwarte pliki.", "Guarda tus archivos abiertos antes de continuar.",
        "Speichere vor dem Fortfahren alle offenen Dateien."),
    "requesting": ("Жду ответа Windows…", "Waiting for Windows…", "Czekam na odpowiedź Windows…", "Esperando a Windows…",
        "Warte auf Windows…"),
    "permission": (
        "Windows требует права администратора. Повторить с запросом разрешения?",
        "Windows requires administrator permissions. Retry with a Windows permission prompt?",
        "Windows wymaga uprawnień administratora. Spróbować ponownie z monitem o uprawnienia?",
        "Windows requiere permisos de administrador. ¿Volver a intentarlo con una solicitud de permisos?",
        "Windows benötigt Administratorrechte. Erneut mit Windows-Berechtigungsabfrage versuchen?"),
    "accepted": (
        "Windows приняла команду. Если открытые программы задержат действие, следуй подсказкам Windows.",
        "Windows accepted the request. If open apps delay it, follow the Windows prompt.",
        "Windows przyjął polecenie. Jeśli otwarte aplikacje je opóźnią, postępuj według komunikatów Windows.",
        "Windows aceptó la solicitud. Si las aplicaciones abiertas la retrasan, sigue las indicaciones de Windows.",
        "Windows hat die Anfrage angenommen. Falls offene Apps den Vorgang verzögern, folge den Windows-Hinweisen."),
    "cancelled": ("Действие отменено.", "The action was cancelled.", "Działanie anulowane.", "Se canceló la acción.",
        "Vorgang abgebrochen."),
    "unavailable": (
        "Windows не смогла выполнить действие. Можно выйти из мастера и открыть меню загрузки клавишей при включении. Для полного выключения в Windows используй shutdown /s /t 0.",
        "Windows could not complete the action. You can close the wizard and use the boot-menu key at startup. For a full shutdown in Windows, use shutdown /s /t 0.",
        "Windows nie wykonał polecenia. Możesz zamknąć kreator i użyć klawisza menu rozruchu przy włączaniu. Aby całkowicie wyłączyć Windows, użyj shutdown /s /t 0.",
        "Windows no pudo completar la acción. Puedes cerrar el asistente y usar la tecla del menú de arranque al encender. Para apagar por completo en Windows, usa shutdown /s /t 0.",
        "Windows konnte den Vorgang nicht abschließen. Du kannst den Assistenten schließen und beim Einschalten die Startmenütaste drücken. Zum vollständigen Herunterfahren unter Windows verwende shutdown /s /t 0."),
    "uncertain": (
        "Windows не подтвердила результат. Проверь, что происходит, прежде чем отправлять другую команду.",
        "Windows didn’t confirm the result. Check the PC before issuing another command.",
        "Windows nie potwierdził wyniku. Sprawdź stan komputera, zanim wydasz kolejne polecenie.",
        "Windows no confirmó el resultado. Comprueba el equipo antes de iniciar otra acción.",
        "Windows hat das Ergebnis nicht bestätigt. Prüfe den PC vor dem nächsten Befehl."),
}
LANG_INDEX = {"ru": 0, "en": 1, "pl": 2, "es": 3, "de": 4}


def tr(lang, key):
    return TEXT[key][LANG_INDEX.get(lang, 1)]


# Menu names follow the firmware labels. Actual menus depend on the exact model and firmware version.
OEM = {
    "dell": ("Setup · F2 | One-Time Boot Menu · F12", "Boot Configuration / Boot → Secure Boot", (
        "https://www.dell.com/support/kbdoc/en-us/000126121/access-uefi-bios-system-setup-from-windows-on-your-dell-system",
        "https://www.dell.com/support/kbdoc/en-us/000190116/How-to-Enable-Secure-Boot-on-Your-Dell-Device")),
    "hp": ("Startup Menu · Esc → F10 (BIOS Setup) / F9 (Boot Device Options)",
           "Boot Options / Secure Boot Configuration → Secure Boot", (
               "https://support.hp.com/sk-en/document/ish_6930187-6931079-16",)),
    "lenovo": ("Boot Menu · F12 / Fn+F12", "", ("https://support.lenovo.com/us/en/solutions/ht104668",)),
    "lenovo_think": ("Setup · F1 | Boot Menu · F12 / Fn+F12", "Security → Secure Boot", (
        "https://support.lenovo.com/us/en/solutions/ht104668", "https://support.lenovo.com/gb/en/solutions/ht509044/")),
    "lenovo_idea": ("Setup · F2 / Fn+F2 | Boot Menu · F12 / Fn+F12", "", (
        "https://support.lenovo.com/au/en/solutions/ht500216", "https://support.lenovo.com/us/en/solutions/ht104668")),
    "asus": ("Setup · F2 / Del | Boot Menu · Esc (Notebook), F8 (UEFI Setup)",
             "Advanced Mode (F7) → Security / Boot → Secure Boot · Secure Boot Control = Disabled / OS Type = Other OS", (
                 "https://www.asus.com/us/support/faq/1013017/", "https://www.asus.com/support/faq/1050047/")),
    "acer": ("Setup · F2 / Del | Boot Menu · F12", "Boot / Security / Authentication → Secure Boot", (
        "https://community.acer.com/en/en/kb/articles/563-why-cant-i-get-the-f12-boot-menu-to-work-on-my-notebook-or-netbook",
        "https://community.acer.com/en/en/kb/articles/88-enable-or-disable-secure-boot-on-an-acer-notebook")),
    "msi": ("Setup · Del | Boot Menu · F11", "Security → Secure Boot", (
        "https://download-2.msi.com/archive/mnu_exe/mb/M7994v1.3.pdf#page=16", "https://www.msi.com/faq/11370")),
    "gigabyte": ("Setup · Del / F2 | Boot Menu · F12", "", (
        "https://download.gigabyte.com/FileList/Manual/mb_manual_b760-ds3h-ddr4_1101_e.pdf#page=32",)),
}
BITLOCKER = "https://support.microsoft.com/en-us/windows/security/encryption/find-your-bitlocker-recovery-key"


def instructions(lang, computer):
    def t(key):
        return escape(tr(lang, key))

    keys, secure_menu, manuals = OEM.get(computer.family, ("", "", ()))
    sources = " · ".join(f'<a href="{escape(url)}">{t("official")} {i}</a>' for i, url in enumerate(manuals, 1))
    identification = " · ".join(s for s in (computer.manufacturer, computer.model) if s)
    mode = {"legacy": "legacy", "uefi": "uefi"}.get(computer.mode, "unknown")
    parts = [f'<h3>{t("preparation")}</h3>', f'<p>{t("prepare")} <a href="{BITLOCKER}">{t("microsoft")}</a></p>']
    if identification:
        parts.append(f'<p><b>{t("model")}</b><br>{escape(identification)}</p>')
    if not computer.model:
        parts.append(f'<p>{t("manual_model")}</p>')
    parts.append(f'<p>{t(mode)}</p>')
    if mode != "legacy":
        parts.extend((f'<h3>{t("dual_heading")}</h3>', f'<p>{t("dual")}</p>'))
    parts.extend((f'<h3>{t("keys")}</h3>', f'<p>{t("manufacturer_hint") if keys else t("generic_keys")}</p>'))
    if keys:
        parts.append(f'<p><b>{escape(keys)}</b></p><p>{sources}</p>')
    if mode != "legacy":
        secure = {True: "secure_on", False: "secure_off"}.get(computer.secure_boot, "secure_unknown")
        parts.extend(("<h3>Secure Boot</h3>", f'<p>{t(secure)}</p>'))
        if computer.secure_boot is not False:
            if secure_menu:
                parts.append(f'<p><b>{escape(secure_menu)}</b></p>')
            parts.extend((f'<p>{t("secure_generic")}</p>', f'<p>{t("security_effect")}</p>'))
    usb = "usb_legacy" if mode == "legacy" else "usb_uefi"
    parts.extend((f'<h3>{t("usb_heading")}</h3>', f'<p>{t("usb_start")}</p>', f'<p>{t(usb)} {t("usb_missing")}</p>'))
    return "".join(parts)


class BootWorker(QThread):
    def __init__(self, parent, operation, *args, **kwargs):
        super().__init__(parent)
        self.operation = operation
        self.args = args
        self.kwargs = kwargs
        self.result = None

    def run(self):
        self.result = self.operation(*self.args, **self.kwargs)


class BootGuide(WorkAreaDialog):
    def __init__(self, parent, lang, allow_power=True):
        super().__init__(parent)
        self.lang = lang
        self.allow_power = allow_power
        self.computer = None
        self.power = None
        self.closing = False
        self.setWindowTitle(self.t("title"))
        self.setObjectName("bootGuide")
        self.setStyleSheet("""
            QDialog#bootGuide { background: #1E1218; }
            QTextBrowser { background: #2A1A22; border: 2px solid #0E080B; border-radius: 12px; padding: 8px; }
            QScrollBar:vertical { width: 10px; background: #1E1218; border-radius: 5px; }
            QScrollBar::handle:vertical { background: #835667; border-radius: 5px; min-height: 28px; }
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
        """)
        self.size_for_screen()

        self.pages = QStackedWidget(self)
        layout = QVBoxLayout(self)
        layout.addWidget(self.pages)
        self.pages.addWidget(self.guide_page())
        self.pages.addWidget(self.power_page())

        self.probe = BootWorker(self, boot.detect_computer)
        self.probe.finished.connect(self.probe_complete)
        self.probe.start()

    def t(self, key):
        return tr(self.lang, key)

    def title(self, key):
        title = QLabel(self.t(key))
        title.setObjectName("stage")
        title.setWordWrap(True)
        return title

    def guide_page(self):
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.addWidget(self.title("title"))
        self.guide = QTextBrowser()
        self.guide.setAccessibleName(self.t("title"))
        self.guide.setPlainText(self.t("loading"))
        self.guide.setOpenExternalLinks(True)
        self.guide.setMinimumHeight(155)
        self.guide.document().setDefaultStyleSheet("p { margin: 0 0 9px; } h3 { color: #7FF0F0; } a { color: #FF8CBE; }")
        layout.addWidget(self.guide, 1)
        self.read = QCheckBox(self.t("read"))
        self.read.setEnabled(False)
        layout.addWidget(self.read)
        row = QHBoxLayout()
        self.save = QPushButton(self.t("save"))
        self.save.setEnabled(False)
        self.save.clicked.connect(self.save_guide)
        row.addWidget(self.save)
        row.addStretch()
        close = QPushButton(self.t("close"))
        close.clicked.connect(self.reject)
        row.addWidget(close)
        self.next = QPushButton(self.t("continue"))
        self.next.setEnabled(False)
        self.read.toggled.connect(self.next.setEnabled)
        self.next.clicked.connect(self.show_actions)
        row.addWidget(self.next)
        layout.addLayout(row)
        return page

    def power_page(self):
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.addWidget(self.title("actions"))
        self.hint = QLabel()
        self.hint.setWordWrap(True)
        self.hint.setObjectName("dim")
        layout.addWidget(self.hint)
        self.actions = {}
        for action in boot.ACTIONS:
            button = QPushButton(self.t(action))
            button.setAutoDefault(False)
            button.setToolTip(self.t(action + "_detail"))
            button.clicked.connect(lambda checked=False, a=action: self.confirm_action(a))
            self.actions[action] = button
            layout.addWidget(button)
        self.status = QLabel()
        self.status.setWordWrap(True)
        self.status.setObjectName("dim")
        layout.addWidget(self.status)
        layout.addStretch()
        row = QHBoxLayout()
        self.back = QPushButton(self.t("back"))
        self.back.clicked.connect(self.show_guide)
        row.addWidget(self.back)
        row.addStretch()
        close = QPushButton(self.t("close"))
        close.clicked.connect(self.reject)
        row.addWidget(close)
        layout.addLayout(row)
        return page

    def probe_complete(self):
        if self.closing:
            super().reject()
            return
        self.computer = self.probe.result or boot.Computer()
        self.guide.setHtml(instructions(self.lang, self.computer))
        self.guide.verticalScrollBar().setValue(0)
        self.read.setEnabled(True)
        self.save.setEnabled(True)
        self.set_action_visibility()

    def set_action_visibility(self):
        mode = self.computer.mode
        for action, button in self.actions.items():
            button.setVisible(action == "shutdown" or mode == "uefi")
            button.setEnabled(self.allow_power)
        hint = self.t("action_hint")
        if mode != "uefi":
            hint += "\n\n" + self.t("fw_unavailable")
        self.hint.setText(hint)

    def show_actions(self):
        if self.computer and self.read.isChecked():
            self.guide_size = self.size()
            self.pages.setCurrentIndex(1)
            button_height = self.pages.currentWidget().sizeHint().height() + 28
            self.resize(self.width(), min(self.height(), max(self.minimumHeight(), button_height)))
            self.back.setFocus(Qt.FocusReason.OtherFocusReason)

    def show_guide(self):
        self.pages.setCurrentIndex(0)
        self.resize(self.guide_size)
        self.next.setFocus(Qt.FocusReason.OtherFocusReason)

    def save_guide(self):
        home = Path.home() / "FurrOS-USB.txt"
        path, _ = QFileDialog.getSaveFileName(self, self.t("save"), str(home), "*.txt")
        if not path:
            return
        # The text document preserves link labels but not their URLs.
        _, _, urls = OEM.get(self.computer.family, ("", "", ()))
        try:
            Path(path).write_text(self.guide.toPlainText() + "\n\n" + "\n".join((BITLOCKER, *urls)) + "\n", encoding="utf-8")
        except OSError:
            QMessageBox.warning(self, self.t("title"), self.t("save_error"))

    def confirm_action(self, action):
        if (not self.allow_power or self.power or not self.read.isChecked() or self.pages.currentIndex() != 1
                or not self.computer or (action in ("firmware", "startup") and self.computer.mode != "uefi")):
            return
        answer = QMessageBox.question(self, self.t(action), self.t("save_first") + "\n\n" + self.t(action + "_detail"),
                                      QMessageBox.Yes | QMessageBox.Cancel, QMessageBox.Cancel)
        if answer == QMessageBox.Yes:
            self.request_action(action)

    def request_action(self, action, *, elevated=False):
        for button in self.actions.values():
            button.setEnabled(False)
        self.back.setEnabled(False)
        self.status.setText(self.t("requesting"))
        self.action = action
        self.power = BootWorker(self, boot.run_power_action, action, elevated=elevated)
        self.power.finished.connect(self.power_complete)
        self.power.start()

    def power_complete(self):
        worker, self.power = self.power, None
        result = worker.result or "unavailable"
        worker.deleteLater()
        if result == "permission":
            answer = QMessageBox.question(self, self.t(self.action), self.t("permission"),
                                          QMessageBox.Yes | QMessageBox.Cancel, QMessageBox.Cancel)
            if answer == QMessageBox.Yes:
                self.request_action(self.action, elevated=True)
                return
            result = "cancelled"
        self.status.setText(self.t(result))
        self.back.setEnabled(True)
        if result not in {"accepted", "uncertain"}:
            for button in self.actions.values():
                button.setEnabled(True)

    def reject(self):
        if self.power:
            return  # The UAC prompt can be cancelled in Windows.
        if self.probe.isRunning():
            self.closing = True
            return
        super().reject()
