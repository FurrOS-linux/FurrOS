"""Polish, Spanish and German for the FurrOS Downloader window. Keys are the English texts; Russian and English live in the
code next to each other (T(ru, en)). Anything missing here is shown in English."""

LANGS = [("ru", "Русский"), ("en", "English"), ("pl", "Polski"), ("es", "Español"), ("de", "Deutsch")]

TR = {
    "Choose your FurrOS base":
        ("Wybierz bazę FurrOS",
         "Elige la base de FurrOS"),
    "Use an existing ISO…":
        ("Użyj własnego ISO…",
         "Usar una ISO existente…"),
    "Checking release availability…":
        ("Sprawdzanie dostępności wydania…",
         "Comprobando la disponibilidad de la versión…"),
    "Choose a FurrOS ISO":
        ("Wybierz obraz ISO FurrOS",
         "Elige una ISO de FurrOS"),
    "Whole disk mode erases Windows and files on the selected disk. Back up your files.":
        ("Tryb całego dysku usuwa system Windows i pliki na wybranym dysku. Zrób kopię zapasową.",
         "El modo de disco completo borra Windows y los archivos del disco seleccionado. Haz una copia de seguridad."),
    "Work saved, ready to restart":
        ("Praca zapisana, można uruchomić ponownie",
         "He guardado mi trabajo y puedo reiniciar"),
    "Start FurrOS Live":
        ("Uruchom FurrOS Live",
         "Iniciar FurrOS Live"),
    "The wizard verifies or copies the ISO in C:\\FurrOS and prepares the EFI loader. Windows partitions stay the same size.":
        ("Kreator weryfikuje lub kopiuje obraz ISO w C:\\FurrOS i przygotowuje program rozruchowy EFI. Rozmiar partycji Windows się nie zmieni.",
         "El asistente comprueba o copia la ISO en C:\\FurrOS y prepara el cargador EFI. Se mantiene el tamaño de las particiones de Windows."),
    "Prepare Live":
        ("Przygotuj Live",
         "Preparar Live"),
    "Checking boot files…":
        ("Sprawdzanie plików rozruchowych…",
         "Comprobando archivos de arranque…"),
    "Start FurrOS Live without USB":
        ("Uruchom FurrOS Live bez USB",
         "Iniciar FurrOS Live sin USB"),
    "Copy diagnostics":
        ("Kopiuj diagnostykę",
         "Copiar diagnóstico"),
    "Diagnostics copied":
        ("Skopiowano diagnostykę",
         "Diagnóstico copiado"),
    "Release channel":
        ("Kanał wydań",
         "Canal de versiones"),
    "Beginner-friendly, with long-term support.":
        ("Dla początkujących, z długim okresem wsparcia.",
         "Fácil de usar y con soporte a largo plazo."),
    "Latest packages and more control for hands-on users.":
        ("Najnowsze pakiety i większa kontrola dla zaawansowanych.",
         "Paquetes recientes y más control para usuarios avanzados."),
    "Check for downloader updates":
        ("Sprawdź aktualizacje programu",
         "Buscar actualizaciones del asistente"),
    "The downloader update failed.":
        ("Aktualizacja programu nie powiodła się.",
         "No se pudo actualizar el asistente."),
    "Partition in the FurrOS installer":
        ("Podział na partycje w instalatorze FurrOS",
         "Particiones en el instalador de FurrOS"),
    "The Live desktop starts the standard installer. Choose alongside Windows or manual partitioning. Check the disk and partitions before applying changes.":
        ("Pulpit Live uruchomi standardowy instalator. Wybierz instalację obok Windows albo ręczny podział na partycje. Przed zastosowaniem zmian sprawdź dysk i partycje.",
         "El escritorio Live abre el instalador habitual. Elige instalar junto a Windows o particionar de forma manual. Revisa el disco y las particiones antes de aplicar los cambios."),
    "Live is ready":
        ("Live jest gotowe",
         "Live está listo"),
    "Save your work. The wizard selects FurrOS for one UEFI boot.":
        ("Zapisz swoją pracę. Kreator wybierze FurrOS na jeden rozruch UEFI.",
         "Guarda tu trabajo. El asistente elegirá FurrOS para un solo arranque UEFI."),
    "Restart into FurrOS":
        ("Uruchom ponownie w FurrOS",
         "Reiniciar en FurrOS"),
    "Start Live on this PC or write a USB stick.":
        ("Uruchom Live na tym komputerze lub zapisz obraz na USB.",
         "Inicia Live en este equipo o graba la imagen en una memoria USB."),
    "Stable · {0}":
        ("Stabilny · {0}",
         "Estable · {0}"),
    "Preview · {0}":
        ("Testowy · {0}",
         "Preliminar · {0}"),
    "If you selected a different build, preparation replaces the previous Live ISO and EFI loader after verifying both files.":
        ("Po wybraniu innej kompilacji kreator zastąpi poprzedni obraz Live ISO i program rozruchowy EFI po zweryfikowaniu obu plików.",
         "Si elegiste otra compilación, el asistente sustituirá la ISO de Live y el cargador EFI anteriores después de comprobar ambos archivos."),
    "Restarting into FurrOS…":
        ("Ponowne uruchamianie w FurrOS…",
         "Reiniciando en FurrOS…"),
    "FurrOS Downloader · Stopping…":
        ("FurrOS Downloader · Zatrzymywanie…",
         "FurrOS Downloader · Deteniendo…"),
    "There is no newer downloader release.":
        ("Masz najnowszą wersję programu.",
         "Ya tienes la última versión del asistente."),
    "Checking the ISO before writing":
        ("Sprawdzanie obrazu ISO przed zapisem",
         "Comprobando la ISO antes de grabarla"),
    "For manual boot select ":
        ("Aby uruchomić ręcznie, wybierz ",
         "Para arrancar manualmente, elige "),
    "The restart into FurrOS could not be verified. Check UEFI boot order before restarting. If needed, select Windows Boot Manager in the one-time boot menu.":
        ("Nie udało się potwierdzić rozruchu FurrOS. Przed ponownym uruchomieniem sprawdź kolejność rozruchu UEFI. W razie potrzeby wybierz Windows Boot Manager w menu jednorazowego rozruchu.",
         "No se pudo confirmar el arranque en FurrOS. Antes de reiniciar, comprueba el orden de arranque UEFI. Si hace falta, elige Windows Boot Manager en el menú de arranque único."),
    "Cancelled.":
        ("Anulowano.",
         "Cancelado."),
    "Boot conditions or staged files could not be confirmed. Check compatibility and the ISO SHA-256.":
        ("Nie można potwierdzić wymagań rozruchu lub sprawdzić przygotowanych plików. Sprawdź zgodność i sumę SHA-256 obrazu ISO.",
         "No se pudieron confirmar los requisitos de arranque o los archivos preparados. Revisa la compatibilidad y la suma SHA-256 de la ISO."),
    "Recovery did not complete after an error. Return to the ISO. Contact support and check UEFI boot order before preparing Live again.":
        ("Odzyskiwanie po błędzie nie zostało zakończone. Wróć do obrazu ISO. Skontaktuj się z pomocą i sprawdź kolejność rozruchu UEFI przed ponownym przygotowaniem Live.",
         "La recuperación quedó incompleta tras un error. Vuelve a la ISO. Contacta con soporte y revisa el orden de arranque UEFI antes de volver a preparar Live."),
    "Live preparation failed. Check compatibility and that the ISO is available. You can write a USB from the previous screen.":
        ("Nie udało się przygotować Live. Sprawdź zgodność i dostępność ISO. Na poprzednim ekranie możesz zapisać obraz na USB.",
         "No se pudo preparar Live. Comprueba la compatibilidad y que la ISO esté disponible. Puedes grabar un USB desde la pantalla anterior."),
    "Waiting for administrator approval and preparing the USB drive":
        ("Oczekiwanie na zgodę administratora i przygotowanie USB",
         "Esperando la aprobación del administrador y preparando el USB"),
    "Resetting the USB partition table and retrying":
        ("Resetowanie tablicy partycji USB i ponawianie próby",
         "Restableciendo la tabla de particiones del USB para volver a intentarlo"),
    "Reopening the selected USB stick":
        ("Ponowne otwieranie wybranego nośnika USB",
         "Abriendo de nuevo el USB seleccionado"),
    "Rewriting blocks that failed verification":
        ("Ponowny zapis bloków, które nie przeszły weryfikacji",
         "Volviendo a grabar los bloques que no superaron la comprobación"),
    "Windows is waiting for the USB stick — don't unplug it":
        ("Windows czeka na USB. Nie odłączaj nośnika",
         "Windows espera al USB. No lo desconectes"),
    "This ISO needs 512-byte logical sectors. Choose a different USB drive.":
        ("Ten obraz ISO wymaga sektorów logicznych o rozmiarze 512 bajtów. Wybierz inny nośnik USB.",
         "Esta ISO requiere sectores lógicos de 512 bytes. Elige otra unidad USB."),
    "Back up important files. You need Boot from File in UEFI. If unavailable, use USB. "
    "The wizard will check the disk and ISO again and ask before copying files. "
    "Installation requires a separate confirmation in the live installer. Continue?":
        ("Utwórz kopię ważnych plików. Potrzebujesz Boot from File w UEFI. Jeśli tej opcji brak, użyj USB. "
         "Kreator ponownie sprawdzi dysk i ISO, a przed kopiowaniem zapyta o zgodę. Instalacja wymaga oddzielnego potwierdzenia w Live. Kontynuować?",
         "Guarda una copia de los archivos importantes. Necesitas Boot from File en UEFI. Si no está disponible, usa USB. "
         "Se comprobarán el disco y la ISO y se pedirá permiso antes de copiar. La instalación requiere otra confirmación en Live. ¿Continuar?"),
    r"In UEFI select Boot from File → EFI → FurrOS-Live → live.efi. Install in unallocated space alongside Windows.":
        ("W UEFI wybierz Boot from File → EFI → FurrOS-Live → live.efi. Zainstaluj na nieprzydzielonym miejscu obok Windows.",
         "En UEFI elige Boot from File → EFI → FurrOS-Live → live.efi. Instala en el espacio sin asignar junto a Windows."),
    "The image is ready!": ("Obraz jest gotowy!", "¡La imagen está lista!"),
    "Install on this PC alongside Windows": ("Zainstaluj na tym komputerze obok Windows", "Instalar en este PC junto a Windows"),
    "Install on this PC or write a USB stick.": ("Zainstaluj na tym komputerze lub zapisz na pendrivie.", "Instala en este PC o graba una memoria USB."),
    "Checking the image and preparing files…": ("Sprawdzam obraz i przygotowuję pliki…", "Verificando la imagen y preparando archivos…"),
    "Could not prepare startup. Use a USB stick.": ("Nie udało się przygotować rozruchu. Użyj pendrive’a.", "No se pudo preparar el arranque. Usa una memoria USB."),
    "Open UEFI manually.": ("Otwórz UEFI ręcznie.", "Abre UEFI manualmente."),
    "Save your work. Restart into UEFI now?": ("Zapisz pracę. Uruchomić ponownie w UEFI?", "Guarda tu trabajo. ¿Reiniciar en UEFI ahora?"),
    "Offline · Install without internet": ("Offline · Instalacja bez internetu", "Offline · Instalar sin internet"),
    "Offline · Xfce and Firefox are included. No internet required for installation.":
        ("Offline · Obraz zawiera Xfce i Firefox. Internet nie jest wymagany.", "Offline · Incluye Xfce y Firefox. No se requiere internet."),
    "Short on USB space? Uncheck for Lite. Packages download during installation.":
        ("Za mały pendrive? Odznacz, by pobrać Lite. Pakiety pobiorą się podczas instalacji.",
         "¿Falta espacio en el USB? Desmarca para Lite. Los paquetes se descargarán al instalar."),
    "Lite · Internet required to download packages during installation.":
        ("Lite · Instalacja wymaga internetu do pobrania pakietów.", "Lite · Necesitas internet para descargar paquetes al instalar."),
    "Repair FurrBoot": ("Napraw FurrBoot", "Reparar FurrBoot"),
    "FurrOS missing after a Windows update? Check the UEFI boot order.":
        ("Po aktualizacji Windows zniknął FurrOS? Sprawdź kolejność rozruchu UEFI.",
         "¿Falta FurrOS tras actualizar Windows? Comprueba el orden de arranque UEFI."),
    "USB boot instructions": ("Jak uruchomić komputer z USB", "Cómo arrancar desde USB"),
    "Open the guide before restarting.": ("Przed restartem otwórz instrukcję.", "Abre la guía antes de reiniciar."),
    "The image is ready! 🎉": ("Obraz jest gotowy! 🎉", "¡La imagen está lista! 🎉"),
    "To install, plug in a USB stick and select Write to a USB stick.":
        ("Aby zainstalować system, podłącz pendrive i wybierz opcję zapisu na USB.",
         "Para instalar, conecta una memoria USB y selecciona Grabar en un USB."),
    "Verifying the written USB stick": ("Sprawdzam zapisany pendrive", "Verificando la memoria USB grabada"),
    "The USB stick is too small for this ISO": ("Pendrive jest za mały na ten obraz ISO", "La memoria USB es demasiado pequeña para esta ISO"),
    "Windows could not list USB disks": ("Windows nie mógł wyświetlić dysków USB", "Windows no pudo enumerar las unidades USB"),
    "The USB is busy. Close its files and Explorer windows and try again.":
        ("Pendrive jest zajęty. Zamknij jego pliki i okna Eksploratora, a następnie spróbuj ponownie.",
         "La memoria USB está ocupada. Cierra sus archivos y ventanas del Explorador y vuelve a intentarlo."),
    "The administrator prompt was cancelled": ("Anulowano żądanie uprawnień administratora", "Se canceló la solicitud de permisos de administrador"),
    "Back up your important files before installing. Have an internet connection ready for Lite.":
        ("Przed instalacją zrób kopię ważnych plików. Wersja Lite wymaga połączenia z internetem.",
         "Antes de instalar, haz una copia de tus archivos importantes. Para Lite necesitas conexión a internet."),
    "When should I plug in the USB stick? After downloading the ISO is fine. Writing erases the selected stick.":
        ("Kiedy podłączyć pendrive? Możesz po pobraniu ISO. Zapis usunie z niego wszystkie dane.",
         "¿Cuándo conecto el USB? Puedes hacerlo tras descargar la ISO. La grabación borra la memoria seleccionada."),
    "How do I boot from USB? Reboot and open the boot menu, usually with F11, F12 or Esc.":
        ("Jak uruchomić komputer z USB? Uruchom go ponownie i otwórz menu rozruchu, zwykle klawiszem F11, F12 lub Esc.",
         "¿Cómo arranco desde USB? Reinicia y abre el menú de arranque, normalmente con F11, F12 o Esc."),
    "GitHub didn't accept the token: check it was copied whole and hasn't expired":
        ("GitHub nie przyjął tokenu: sprawdź, czy skopiowano go w całości i czy nie wygasł",
         "GitHub no aceptó el token: comprueba que lo copiaste entero y que no ha caducado"),
    "Build not found. If it's a private test build, a GitHub token is needed":
        ("Nie znaleziono wersji. Jeśli to prywatna wersja testowa, potrzebny jest token GitHub",
         "No se encontró la versión. Si es una versión de prueba privada, hace falta un token de GitHub"),
    "Private test build: paste your GitHub token. To make one: github.com → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token, tick “repo”, expiry 7 days. The token is not saved.":
        ("Prywatna wersja testowa: wklej swój token GitHub. Jak go utworzyć: github.com → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token, zaznacz „repo”, ważność 7 dni. Token nie jest zapisywany.",
         "Versión de prueba privada: pega tu token de GitHub. Para crearlo: github.com → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token, marca «repo», caducidad 7 días. El token no se guarda."),
    "The ISO hash doesn't match. Delete the files and download again":
        ("Suma kontrolna ISO się nie zgadza. Usuń pliki i pobierz ponownie",
         "El hash del ISO no coincide. Borra los archivos y descárgalo de nuevo"),
    "The stick is smaller than the image": ("Pendrive jest mniejszy niż obraz", "El pendrive es más pequeño que la imagen"),
    "Writing to the stick failed. Try again or another stick":
        ("Zapis na pendrive się nie udał. Spróbuj ponownie albo użyj innego pendrive'a",
         "No se pudo escribir en el pendrive. Inténtalo de nuevo o usa otro pendrive"),
    "Skip ›": ("Pomiń ›", "Saltar ›"),
    "click to continue": ("kliknij, aby kontynuować", "haz clic para continuar"),
    "Looking for the latest build…": ("Szukam najnowszej wersji…", "Buscando la última versión…"),
    "Browse…": ("Wybierz…", "Elegir…"),
    "Then write it to a USB stick": ("Potem zapisz na pendrive", "Después grabarlo en un USB"),
    "Download FurrOS": ("Pobierz FurrOS", "Descargar FurrOS"),
    "Folder for the ISO": ("Folder na ISO", "Carpeta para la ISO"),
    "Pause": ("Pauza", "Pausa"),
    "Connecting…": ("Łączę się…", "Conectando…"),
    "Downloading FurrOS": ("Pobieram FurrOS", "Descargando FurrOS"),
    "Pixie": ("Pixie", "Pixie"),
    "Lapa": ("Łapa", "Lapa"),
    "Danyok": ("Danek", "Danyok"),
    "Done! 🎉": ("Gotowe! 🎉", "¡Listo! 🎉"),
    "Open folder": ("Otwórz folder", "Abrir carpeta"),
    "Write to a USB stick": ("Zapisz na pendrive", "Grabar en un USB"),
    "Close": ("Zamknij", "Cerrar"),
    "Refresh": ("Odśwież", "Actualizar"),
    "I understand that EVERYTHING on the chosen stick will be erased":
        ("Rozumiem, że WSZYSTKO na wybranym pendrivie zostanie usunięte",
         "Entiendo que se borrará TODO en el USB elegido"),
    "Back": ("Wstecz", "Atrás"),
    "Write": ("Zapisz", "Grabar"),
    "Try again": ("Spróbuj ponownie", "Intentar de nuevo"),
    "Writing to the stick — don't unplug it": ("Zapisuję na pendrive — nie wyjmuj go", "Grabando en el USB — no lo desconectes"),
    "A fluffy Arch-based Linux distro": ("Puszysta dystrybucja Linuksa oparta na Archu", "Una distro Linux esponjosa basada en Arch"),
    "Where to save the ISO": ("Gdzie zapisać ISO", "Dónde guardar la ISO"),
    "Looking for saved downloads and checking SHA-256…":
        ("Szukam zapisanych plików i sprawdzam SHA-256…", "Buscando descargas guardadas y comprobando SHA-256…"),
    "Found the ISO. Its SHA-256 matches.":
        ("Znaleziono ISO. Suma SHA-256 jest zgodna.", "Se encontró la ISO. Su SHA-256 coincide."),
    "Use the downloaded ISO": ("Użyj pobranej ISO", "Usar la ISO descargada"),
    "Parts verified by SHA-256: {0}": ("Części sprawdzone przez SHA-256: {0}", "Partes verificadas mediante SHA-256: {0}"),
    "Saved for resuming: {0}": ("Zapisano do wznowienia: {0}", "Guardado para reanudar: {0}"),
    "Resume download": ("Wznów pobieranie", "Reanudar descarga"),
    "Download the offline installation image": ("Pobierz obraz do instalacji bez internetu", "Descargar la imagen para instalar sin conexión"),
    "The offline image includes Xfce and Firefox. The standard image downloads packages during installation.":
        ("Obraz offline zawiera Xfce i Firefoksa. Standardowy obraz pobiera pakiety podczas instalacji.",
         "La imagen sin conexión incluye Xfce y Firefox. La imagen estándar descarga los paquetes durante la instalación."),
    "The stick is ready! 🎉": ("Pendrive gotowy! 🎉", "¡El USB está listo! 🎉"),
    "Choose a USB boot device": ("Wybierz pendrive do rozruchu", "Elegir USB de arranque"),
    "Restart into UEFI": ("Uruchom ponownie do UEFI", "Reiniciar en UEFI"),
    "Restart the computer?": ("Uruchomić komputer ponownie?", "¿Reiniciar el equipo?"),
    "Save your open files.": ("Zapisz otwarte pliki.", "Guarda los archivos abiertos."),
    "After restart, choose Use a device and select your USB stick.":
        ("Po ponownym uruchomieniu wybierz „Użyj urządzenia”, a potem pendrive.",
         "Tras reiniciar, elige «Usar un dispositivo» y selecciona tu memoria USB."),
    "After restart, UEFI settings will open. Select the USB drive or change the boot order there.":
        ("Po ponownym uruchomieniu otworzą się ustawienia UEFI. Wybierz tam pendrive lub zmień kolejność rozruchu.",
         "Tras reiniciar se abrirá la configuración UEFI. Selecciona el USB o cambia el orden de arranque."),
    "Could not restart into boot options":
        ("Nie udało się uruchomić opcji rozruchu", "No se pudo reiniciar en las opciones de arranque"),
    "Restart the computer manually and select the stick in the boot menu.":
        ("Uruchom komputer ponownie i wybierz pendrive w menu rozruchu.",
         "Reinicia el equipo manualmente y selecciona el USB en el menú de arranque."),
    ("To start this PC from USB once, select the stick in the Use a device menu.<br>"
     "If USB isn't listed, restart into UEFI or select the stick in the boot menu at startup.<br>"
     "Before changing Windows partitions, shut down fully with <b>shutdown /s /t 0</b>."):
        ("Aby jednorazowo uruchomić ten komputer z pendrive'a, wybierz go w menu „Użyj urządzenia”.<br>"
         "Jeśli nie ma opcji USB, uruchom ponownie do UEFI lub wybierz pendrive w menu rozruchu przy włączaniu.<br>"
         "Przed zmianą partycji Windows wyłącz komputer całkowicie poleceniem <b>shutdown /s /t 0</b>.",
         "Para arrancar este equipo una vez desde el USB, selecciónalo en el menú «Usar un dispositivo».<br>"
         "Si no aparece el USB, reinicia en UEFI o selecciónalo en el menú de arranque al encender.<br>"
         "Antes de cambiar las particiones de Windows, apaga completamente el equipo con <b>shutdown /s /t 0</b>."),
    "Plug it in and pick it in the boot menu (F8 / F11 / F12 / Esc).":
        ("Podłącz go i wybierz w menu rozruchu (F8 / F11 / F12 / Esc).",
         "Conéctalo y elígelo en el menú de arranque (F8 / F11 / F12 / Esc)."),
    "Next: write the ISO to a USB stick — here, with Rufus (DD mode) or Ventoy — and boot from it.":
        ("Dalej: zapisz ISO na pendrive — tutaj, Rufusem (tryb DD) lub Ventoyem — i uruchom z niego komputer.",
         "Siguiente: graba la ISO en un USB — aquí, con Rufus (modo DD) o Ventoy — y arranca desde él."),
    "Only USB disks are shown here — the computer's internal disks never are.":
        ("Widać tu tylko dyski USB — wewnętrznych dysków komputera nigdy.",
         "Aquí solo aparecen discos USB — nunca los discos internos del equipo."),
    "No stick found — plug it in and press Refresh.":
        ("Nie znaleziono pendrive'a — podłącz go i naciśnij Odśwież.",
         "No se encontró ningún USB — conéctalo y pulsa Actualizar."),
    "Grr, something went wrong": ("Grr, coś poszło nie tak", "Grr, algo salió mal"),
    "Nothing downloaded is lost: next time it resumes from the same point.":
        ("Nic pobranego nie przepadnie: następnym razem pobieranie wznowi się w tym samym miejscu.",
         "No se pierde nada de lo descargado: la próxima vez continúa desde el mismo punto."),
    "On Windows write the stick with Rufus (DD mode) or Ventoy — I'll remind you at the end.":
        ("Na Windowsie zapisz pendrive Rufusem (tryb DD) lub Ventoyem — przypomnę na końcu.",
         "En Windows graba el USB con Rufus (modo DD) o Ventoy — te lo recordaré al final."),
    "Found the build! Pick a folder and press the button.":
        ("Znalazłam wersję! Wybierz folder i naciśnij przycisk.", "¡Encontré la versión! Elige una carpeta y pulsa el botón."),
    "Danyok is gluing the parts into one ISO": ("Danek skleja części w jedno ISO", "Danyok está pegando las partes en una ISO"),
    "Checking that everything arrived intact": ("Sprawdzam, czy wszystko dotarło bez błędów", "Comprobando que todo llegó intacto"),
    "Piece by piece… Lemon, don't let me down! 🍋": ("Kawałek po kawałku… Cytrynko, nie zawiedź! 🍋",
                                                    "Pieza a pieza… ¡Limón, no me falles! 🍋"),
    "Choose from 16 desktops or a text console. The options depend on the image.":
        ("Wybierz jeden z 16 pulpitów lub konsolę tekstową. Wybór zależy od obrazu.",
         "Elige uno de los 16 escritorios o una consola de texto. Las opciones dependen de la imagen."),
    "Lapa's School teaches Linux basics right after install. No boring lectures, promise.":
        ("Szkoła Łapy nauczy podstaw Linuksa zaraz po instalacji. Bez nudnych wykładów, obiecuję.",
         "La Escuela de Lapa enseña lo básico de Linux justo después de instalar. Sin clases aburridas, lo prometo."),
    "If your boot menu offers Btrfs snapshots, you can start an earlier system temporarily. Your home files stay as they are.":
        ("Jeśli w menu rozruchu są migawki Btrfs, możesz tymczasowo uruchomić starszy system. Pliki w katalogu domowym pozostaną bez zmian.",
         "Si el menú de arranque ofrece instantáneas Btrfs, puedes iniciar un sistema anterior de forma temporal. Tu carpeta personal no cambia."),
    "Live wallpapers move right on your desktop. My favourites are the Lapa ones.":
        ("Żywe tapety ruszają się na pulpicie. Moje ulubione są te z Łapą.",
         "Los fondos animados se mueven en tu escritorio. Mis favoritos son los de Lapa."),
    "FurrOS installs next to Windows: you choose the system when the computer starts.":
        ("FurrOS instaluje się obok Windowsa: system wybierasz przy włączaniu komputera.",
         "FurrOS se instala junto a Windows: eliges el sistema al encender el equipo."),
    "Graphics drivers install themselves, even for older NVIDIA GTX 10xx cards.":
        ("Sterowniki grafiki instalują się same, nawet dla starszych NVIDIA GTX 10xx.",
         "Los drivers gráficos se instalan solos, incluso para las NVIDIA GTX 10xx más antiguas."),
    "The installer speaks five languages. You can choose your system language and keyboard layout separately.":
        ("Instalator obsługuje pięć języków. Język systemu i układ klawiatury wybierzesz osobno.",
         "El instalador ofrece cinco idiomas. Puedes elegir por separado el idioma del sistema y la distribución del teclado."),
    "The boot menu depends on your firmware. On older PCs you may see GRUB instead of FurrBoot.":
        ("Menu startowe zależy od oprogramowania układowego. Na starszych komputerach zamiast FurrBoot może pojawić się GRUB.",
         "El menú de arranque depende del firmware. En equipos antiguos puede aparecer GRUB en lugar de FurrBoot."),
    "A handy way to write the stick: Rufus (DD mode) or Ventoy.":
        ("Pendrive wygodnie zapiszesz Rufusem (tryb DD) lub Ventoyem.", "Una forma cómoda de grabar el USB: Rufus (modo DD) o Ventoy."),
    "If the internet drops — no worries, the download resumes from the same point.":
        ("Jeśli internet się zerwie — spokojnie, pobieranie wznowi się w tym samym miejscu.",
         "Si se corta internet — tranquilo, la descarga continúa desde el mismo punto."),
    "Hi! I'm Lapa 🐾 We're going to download FurrOS together — it's quicker than it looks!":
        ("Cześć! Jestem Łapa 🐾 Razem pobierzemy FurrOS — to szybsze, niż się wydaje!",
         "¡Hola! Soy Lapa 🐾 Vamos a descargar FurrOS juntos — ¡es más rápido de lo que parece!"),
    "And I'm Pixie. While it downloads I'll tell you cool stuff. Or just hang out here.":
        ("A ja jestem Pixie. Gdy się pobiera, opowiem ci ciekawostki. Albo po prostu posiedzę obok.",
         "Y yo soy Pixie. Mientras se descarga te contaré cosas chulas. O simplemente me quedo por aquí."),
    "And I'll glue the image pieces into one. It's faster with a lemon, tested 🍋":
        ("A ja skleję kawałki obrazu w jeden. Z cytryną idzie szybciej, sprawdzone 🍋",
         "Y yo pegaré los trozos de la imagen en uno. Con limón va más rápido, comprobado 🍋"),
    "So, shall we? Click when you're ready!": ("No to co, ruszamy? Kliknij, gdy będziesz gotowy!",
                                               "¿Vamos? ¡Haz clic cuando estés listo!"),
    "Stopped. Start again — the download resumes from the same point":
        ("Zatrzymano. Uruchom ponownie — pobieranie wznowi się w tym samym miejscu",
         "Detenido. Empieza de nuevo — la descarga continúa desde el mismo punto"),
    "Can't reach GitHub. Check the internet": ("Brak połączenia z GitHubem. Sprawdź internet", "No se puede conectar con GitHub. Revisa internet"),
    "Build not found. It may not be published yet": ("Nie znaleziono wersji. Może jeszcze nie jest opublikowana",
                                                     "No se encontró la versión. Puede que aún no esté publicada"),
}

# German. Keys are the same English texts as in TR; anything missing falls back to English.
TR_DE = {
    "This ISO needs 512-byte logical sectors. Choose a different USB drive.":
        "Dieses ISO benötigt logische Sektoren mit 512 Byte. Wähle einen anderen USB-Datenträger.",
    "If you selected a different build, preparation replaces the previous Live ISO and EFI loader after verifying both files.":
        "Wenn du eine andere Version gewählt hast, ersetzt der Assistent die bisherige Live-ISO und ihren EFI-Bootloader nach Prüfung beider Dateien.",
    "Back up important files. You need Boot from File in UEFI. If unavailable, use USB. The wizard will check the disk and ISO again and ask before copying files. Installation requires a separate confirmation in the live installer. Continue?":
        "Sichere wichtige Dateien. Du brauchst „Boot from File“ in UEFI. Falls nicht verfügbar, nimm einen USB-Stick. Der Assistent prüft Datenträger und ISO erneut und fragt vor dem Kopieren nach. Die Installation erfordert eine separate Bestätigung im Live-Installer. Fortfahren?",
    "In UEFI select Boot from File → EFI → FurrOS-Live → live.efi. Install in unallocated space alongside Windows.":
        "Wähle in UEFI Boot from File → EFI → FurrOS-Live → live.efi. Installiere auf nicht zugeordnetem Speicherplatz neben Windows.",
    "The image is ready!":
        "Das Abbild ist fertig!",
    "Install on this PC alongside Windows":
        "Auf diesem PC neben Windows installieren",
    "Install on this PC or write a USB stick.":
        "Auf diesem PC installieren oder einen USB-Stick beschreiben.",
    "Checking the image and preparing files…":
        "Abbild wird geprüft, Dateien werden vorbereitet…",
    "Could not prepare startup. Use a USB stick.":
        "Der Start konnte nicht vorbereitet werden. Nimm einen USB-Stick.",
    "Open UEFI manually.":
        "UEFI manuell öffnen.",
    "Save your work. Restart into UEFI now?":
        "Speichere deine Arbeit. Jetzt in UEFI neu starten?",
    "Offline · Install without internet":
        "Offline · Installation ohne Internet",
    "Offline · Xfce and Firefox are included. No internet required for installation.":
        "Offline · Xfce und Firefox sind enthalten. Für die Installation ist kein Internet nötig.",
    "Short on USB space? Uncheck for Lite. Packages download during installation.":
        "Zu wenig Platz auf dem USB-Stick? Abwählen für Lite. Die Pakete werden bei der Installation geladen.",
    "Lite · Internet required to download packages during installation.":
        "Lite · Internet nötig, um Pakete bei der Installation herunterzuladen.",
    "Repair FurrBoot":
        "FurrBoot reparieren",
    "FurrOS missing after a Windows update? Check the UEFI boot order.":
        "FurrOS nach einem Windows-Update verschwunden? Prüfe die UEFI-Bootreihenfolge.",
    "USB boot instructions":
        "Anleitung zum Booten vom USB-Stick",
    "Open the guide before restarting.":
        "Öffne die Anleitung vor dem Neustart.",
    "The image is ready! 🎉":
        "Das Abbild ist fertig! 🎉",
    "To install, plug in a USB stick and select Write to a USB stick.":
        "Stecke zum Installieren einen USB-Stick ein und wähle „Auf USB-Stick schreiben“.",
    "Verifying the written USB stick":
        "Beschriebener USB-Stick wird überprüft",
    "The USB stick is too small for this ISO":
        "Der USB-Stick ist für diese ISO zu klein",
    "Windows could not list USB disks":
        "Windows konnte die USB-Laufwerke nicht auflisten",
    "The USB is busy. Close its files and Explorer windows and try again.":
        "Der USB-Stick ist belegt. Schließe seine Dateien und Explorer-Fenster und versuche es erneut.",
    "The administrator prompt was cancelled":
        "Die Administratorabfrage wurde abgebrochen",
    "Back up your important files before installing. Have an internet connection ready for Lite.":
        "Sichere vor der Installation wichtige Dateien. Für Lite brauchst du eine Internetverbindung.",
    "When should I plug in the USB stick? After downloading the ISO is fine. Writing erases the selected stick.":
        "Wann stecke ich den USB-Stick ein? Nach dem Download der ISO ist in Ordnung. Das Schreiben löscht den gewählten Stick.",
    "How do I boot from USB? Reboot and open the boot menu, usually with F11, F12 or Esc.":
        "Wie boote ich vom USB-Stick? Starte neu und öffne das Boot-Menü, meist mit F11, F12 oder Esc.",
    "GitHub didn't accept the token: check it was copied whole and hasn't expired":
        "GitHub hat das Token nicht akzeptiert: Prüfe, ob es vollständig kopiert wurde und nicht abgelaufen ist",
    "Build not found. If it's a private test build, a GitHub token is needed":
        "Build nicht gefunden. Bei einem privaten Test-Build wird ein GitHub-Token benötigt",
    "Private test build: paste your GitHub token. To make one: github.com → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token, tick “repo”, expiry 7 days. The token is not saved.":
        "Privater Test-Build: Füge dein GitHub-Token ein. So erstellst du eines: github.com → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token, „repo“ ankreuzen, Ablauf 7 Tage. Das Token wird nicht gespeichert.",
    "The ISO hash doesn't match. Delete the files and download again":
        "Die ISO-Prüfsumme stimmt nicht. Lösche die Dateien und lade sie erneut herunter",
    "The stick is smaller than the image":
        "Der Stick ist kleiner als das Abbild",
    "Writing to the stick failed. Try again or another stick":
        "Schreiben auf den Stick fehlgeschlagen. Versuche es erneut oder nimm einen anderen Stick",
    "Skip ›":
        "Überspringen ›",
    "click to continue":
        "zum Fortfahren klicken",
    "Looking for the latest build…":
        "Suche nach dem neuesten Build…",
    "Browse…":
        "Durchsuchen…",
    "Then write it to a USB stick":
        "Danach auf einen USB-Stick schreiben",
    "Download FurrOS":
        "FurrOS herunterladen",
    "Folder for the ISO":
        "Ordner für die ISO",
    "Pause":
        "Pause",
    "Connecting…":
        "Verbinde…",
    "Downloading FurrOS":
        "FurrOS wird heruntergeladen",
    "Pixie":
        "Pixie",
    "Lapa":
        "Lapa",
    "Danyok":
        "Danyok",
    "Done! 🎉":
        "Fertig! 🎉",
    "Open folder":
        "Ordner öffnen",
    "Write to a USB stick":
        "Auf USB-Stick schreiben",
    "Close":
        "Schließen",
    "Refresh":
        "Aktualisieren",
    "I understand that EVERYTHING on the chosen stick will be erased":
        "Ich verstehe, dass ALLES auf dem gewählten Stick gelöscht wird",
    "Back":
        "Zurück",
    "Write":
        "Schreiben",
    "Try again":
        "Erneut versuchen",
    "Writing to the stick — don't unplug it":
        "Schreibe auf den Stick — nicht abziehen",
    "A fluffy Arch-based Linux distro":
        "Eine flauschige Linux-Distribution auf Arch-Basis",
    "Where to save the ISO":
        "Wo soll die ISO gespeichert werden",
    "Looking for saved downloads and checking SHA-256…":
        "Suche nach gespeicherten Downloads und prüfe SHA-256…",
    "Found the ISO. Its SHA-256 matches.":
        "ISO gefunden. Ihre SHA-256-Prüfsumme stimmt.",
    "Use the downloaded ISO":
        "Heruntergeladene ISO verwenden",
    "Parts verified by SHA-256: {0}":
        "Per SHA-256 geprüfte Teile: {0}",
    "Saved for resuming: {0}":
        "Zum Fortsetzen gespeichert: {0}",
    "Resume download":
        "Download fortsetzen",
    "Download the offline installation image":
        "Abbild für die Offline-Installation herunterladen",
    "The offline image includes Xfce and Firefox. The standard image downloads packages during installation.":
        "Das Offline-Abbild enthält Xfce und Firefox. Das Standard-Abbild lädt die Pakete während der Installation.",
    "The stick is ready! 🎉":
        "Der Stick ist bereit! 🎉",
    "Choose a USB boot device":
        "USB-Startgerät wählen",
    "Restart into UEFI":
        "In UEFI neu starten",
    "Restart the computer?":
        "Computer neu starten?",
    "Save your open files.":
        "Speichere deine geöffneten Dateien.",
    "After restart, choose Use a device and select your USB stick.":
        "Wähle nach dem Neustart „Ein Gerät verwenden“ und dann deinen USB-Stick.",
    "After restart, UEFI settings will open. Select the USB drive or change the boot order there.":
        "Nach dem Neustart öffnen sich die UEFI-Einstellungen. Wähle dort das USB-Laufwerk oder ändere die Bootreihenfolge.",
    "Could not restart into boot options":
        "Neustart in die Startoptionen nicht möglich",
    "Restart the computer manually and select the stick in the boot menu.":
        "Starte den Computer manuell neu und wähle den Stick im Boot-Menü.",
    "To start this PC from USB once, select the stick in the Use a device menu.<br>If USB isn't listed, restart into UEFI or select the stick in the boot menu at startup.<br>Before changing Windows partitions, shut down fully with <b>shutdown /s /t 0</b>.":
        "Um diesen PC einmalig vom USB-Stick zu starten, wähle den Stick im Menü „Ein Gerät verwenden“.<br>Wird USB nicht angezeigt, starte in UEFI neu oder wähle den Stick beim Einschalten im Boot-Menü.<br>Bevor du Windows-Partitionen änderst, fahre den PC vollständig herunter mit <b>shutdown /s /t 0</b>.",
    "Plug it in and pick it in the boot menu (F8 / F11 / F12 / Esc).":
        "Stecke ihn ein und wähle ihn im Boot-Menü (F8 / F11 / F12 / Esc).",
    "Next: write the ISO to a USB stick — here, with Rufus (DD mode) or Ventoy — and boot from it.":
        "Als Nächstes: Schreibe die ISO auf einen USB-Stick — hier mit Rufus (DD-Modus) oder Ventoy — und starte davon.",
    "Only USB disks are shown here — the computer's internal disks never are.":
        "Hier werden nur USB-Laufwerke angezeigt — nie die internen Laufwerke des Computers.",
    "No stick found — plug it in and press Refresh.":
        "Kein Stick gefunden — stecke ihn ein und klicke auf Aktualisieren.",
    "Grr, something went wrong":
        "Grr, da ist etwas schiefgelaufen",
    "Nothing downloaded is lost: next time it resumes from the same point.":
        "Nichts Heruntergeladenes geht verloren: Beim nächsten Mal geht es an derselben Stelle weiter.",
    "On Windows write the stick with Rufus (DD mode) or Ventoy — I'll remind you at the end.":
        "Schreibe den Stick unter Windows mit Rufus (DD-Modus) oder Ventoy — ich erinnere dich am Ende daran.",
    "Found the build! Pick a folder and press the button.":
        "Build gefunden! Wähle einen Ordner und klicke auf die Schaltfläche.",
    "Danyok is gluing the parts into one ISO":
        "Danyok klebt die Teile zu einer ISO zusammen",
    "Checking that everything arrived intact":
        "Prüfe, ob alles unversehrt angekommen ist",
    "Piece by piece… Lemon, don't let me down! 🍋":
        "Stück für Stück… Zitrone, lass mich nicht im Stich! 🍋",
    "Choose from 16 desktops or a text console. The options depend on the image.":
        "Wähle aus 16 Desktops oder einer Textkonsole. Die Auswahl hängt vom Abbild ab.",
    "Lapa's School teaches Linux basics right after install. No boring lectures, promise.":
        "Lapas Schule vermittelt Linux-Grundlagen gleich nach der Installation. Keine langweiligen Vorträge, versprochen.",
    "If your boot menu offers Btrfs snapshots, you can start an earlier system temporarily. Your home files stay as they are.":
        "Wenn das Startmenü Btrfs-Schnappschüsse anbietet, kannst du vorübergehend ein früheres System starten. Deine persönlichen Dateien bleiben dabei unverändert.",
    "Live wallpapers move right on your desktop. My favourites are the Lapa ones.":
        "Animierte Hintergrundbilder bewegen sich direkt auf deinem Desktop. Meine Favoriten sind die mit Lapa.",
    "FurrOS installs next to Windows: you choose the system when the computer starts.":
        "FurrOS wird neben Windows installiert: Du wählst das System beim Start des Computers.",
    "Graphics drivers install themselves, even for older NVIDIA GTX 10xx cards.":
        "Grafiktreiber installieren sich von selbst, sogar für ältere NVIDIA-GTX-10xx-Karten.",
    "The installer speaks five languages. You can choose your system language and keyboard layout separately.":
        "Der Installer spricht fünf Sprachen. Systemsprache und Tastaturbelegung wählst du getrennt.",
    "The boot menu depends on your firmware. On older PCs you may see GRUB instead of FurrBoot.":
        "Das Startmenü hängt von der Firmware ab. Auf älteren PCs erscheint möglicherweise GRUB statt FurrBoot.",
    "A handy way to write the stick: Rufus (DD mode) or Ventoy.":
        "Ein bequemer Weg, den Stick zu beschreiben: Rufus (DD-Modus) oder Ventoy.",
    "If the internet drops — no worries, the download resumes from the same point.":
        "Wenn das Internet abbricht — keine Sorge, der Download geht an derselben Stelle weiter.",
    "Hi! I'm Lapa 🐾 We're going to download FurrOS together — it's quicker than it looks!":
        "Hallo! Ich bin Lapa 🐾 Wir laden FurrOS gemeinsam herunter — das geht schneller, als es aussieht!",
    "And I'm Pixie. While it downloads I'll tell you cool stuff. Or just hang out here.":
        "Und ich bin Pixie. Während des Downloads erzähle ich dir coole Sachen. Oder ich hänge einfach hier ab.",
    "And I'll glue the image pieces into one. It's faster with a lemon, tested 🍋":
        "Und ich klebe die Teile des Abbilds zu einem zusammen. Mit einer Zitrone geht es schneller, getestet 🍋",
    "So, shall we? Click when you're ready!":
        "Na, legen wir los? Klicke, wenn du bereit bist!",
    "Stopped. Start again — the download resumes from the same point":
        "Angehalten. Starte erneut — der Download geht an derselben Stelle weiter",
    "Can't reach GitHub. Check the internet":
        "Keine Verbindung zu GitHub. Prüfe das Internet",
    "Build not found. It may not be published yet":
        "Build nicht gefunden. Vielleicht ist er noch nicht veröffentlicht",
    "Beginner-friendly, with long-term support.":
        "Für Einsteiger geeignet, mit Langzeitunterstützung.",
    "Boot conditions or staged files could not be confirmed. Check compatibility and the ISO SHA-256.":
        "Die Startvoraussetzungen oder die vorbereiteten Dateien konnten nicht bestätigt werden. Prüfe die Kompatibilität und die SHA-256-Prüfsumme der ISO-Datei.",
    "Cancelled.":
        "Abgebrochen.",
    "Check for downloader updates":
        "Nach Updates für den Downloader suchen",
    "Checking boot files…":
        "Startdateien werden geprüft…",
    "Checking release availability…":
        "Verfügbarkeit der Version wird geprüft…",
    "Checking the ISO before writing":
        "ISO-Datei wird vor dem Schreiben geprüft",
    "Choose a FurrOS ISO":
        "FurrOS-ISO auswählen",
    "Choose your FurrOS base":
        "Wähle die Basis für FurrOS",
    "Copy diagnostics":
        "Diagnosedaten kopieren",
    "Diagnostics copied":
        "Diagnosedaten kopiert",
    "For manual boot select ":
        "Für den manuellen Start wähle ",
    "FurrOS Downloader · Stopping…":
        "FurrOS Downloader · Wird beendet…",
    "Latest packages and more control for hands-on users.":
        "Aktuelle Pakete und mehr Kontrolle für erfahrene Nutzer.",
    "Live is ready":
        "Live-System bereit",
    "Live preparation failed. Check compatibility and that the ISO is available. You can write a USB from the previous screen.":
        "Vorbereitung fehlgeschlagen. Prüfe die Kompatibilität und die Verfügbarkeit der ISO-Datei. Im vorherigen Schritt kannst du einen USB-Stick erstellen.",
    "Partition in the FurrOS installer":
        "Im FurrOS-Installer partitionieren",
    "Prepare Live":
        "Live-System vorbereiten",
    "Preview · {0}":
        "Vorschau · {0}",
    "Recovery did not complete after an error. Return to the ISO. Contact support and check UEFI boot order before preparing Live again.":
        "Die Wiederherstellung nach einem Fehler blieb unvollständig. Kehre zur ISO-Auswahl zurück. Kontaktiere den Support und prüfe vor dem nächsten Versuch die UEFI-Startreihenfolge.",
    "Release channel":
        "Veröffentlichungskanal",
    "Reopening the selected USB stick":
        "Der ausgewählte USB-Stick wird erneut geöffnet",
    "Resetting the USB partition table and retrying":
        "Die Partitionstabelle des USB-Sticks wird zurückgesetzt und der Vorgang wiederholt",
    "Restart into FurrOS":
        "Neu starten und FurrOS laden",
    "Restarting into FurrOS…":
        "FurrOS wird neu gestartet…",
    "Rewriting blocks that failed verification":
        "Fehlerhafte Blöcke werden erneut geschrieben",
    "Save your work. The wizard selects FurrOS for one UEFI boot.":
        "Speichere deine Arbeit. Der Assistent wählt FurrOS für den nächsten UEFI-Start aus.",
    "Stable · {0}":
        "Stabil · {0}",
    "Start FurrOS Live":
        "FurrOS Live starten",
    "Start FurrOS Live without USB":
        "FurrOS Live ohne USB-Stick starten",
    "Start Live on this PC or write a USB stick.":
        "Starte das Live-System auf diesem PC oder erstelle einen USB-Stick.",
    "The Live desktop starts the standard installer. Choose alongside Windows or manual partitioning. Check the disk and partitions before applying changes.":
        "Auf dem Live-Desktop startet der normale Installer. Wähle die Installation neben Windows oder die manuelle Partitionierung. Prüfe vor dem Anwenden den Datenträger und die Partitionen.",
    "The downloader update failed.":
        "Das Update des Downloaders ist fehlgeschlagen.",
    "The restart into FurrOS could not be verified. Check UEFI boot order before restarting. If needed, select Windows Boot Manager in the one-time boot menu.":
        "Der Neustart in FurrOS konnte nicht bestätigt werden. Prüfe vor dem Neustart die UEFI-Startreihenfolge. Wähle bei Bedarf im einmaligen Startmenü den Windows Boot Manager.",
    "The wizard verifies or copies the ISO in C:\\FurrOS and prepares the EFI loader. Windows partitions stay the same size.":
        "Der Assistent prüft oder kopiert die ISO-Datei in C:\\FurrOS und bereitet den EFI-Bootloader vor. Die Größe der Windows-Partitionen bleibt unverändert.",
    "There is no newer downloader release.":
        "Der Downloader ist auf dem neuesten Stand.",
    "Use an existing ISO…":
        "Vorhandene ISO-Datei verwenden…",
    "Waiting for administrator approval and preparing the USB drive":
        "Warte auf Administratorfreigabe und bereite den USB-Stick vor",
    "Whole disk mode erases Windows and files on the selected disk. Back up your files.":
        "Die Option „Gesamter Datenträger“ löscht Windows und alle Dateien auf dem ausgewählten Datenträger. Sichere vorher deine Dateien.",
    "Windows is waiting for the USB stick — don't unplug it":
        "Windows wartet auf den USB-Stick. Zieh ihn nicht ab.",
    "Work saved, ready to restart":
        "Alles gespeichert, bereit zum Neustart",
}

# with numbers in them: "{0}" placeholders
FMT = {
    "size": {"ru": "Размер: {0} · частей: {1}", "en": "Size: {0} · parts: {1}",
             "pl": "Rozmiar: {0} · części: {1}", "es": "Tamaño: {0} · partes: {1}",
             "de": "Größe: {0} · Teile: {1}"},
    "eta": {"ru": " · осталось ~{0} мин {1:02d} с", "en": " · ~{0} min {1:02d} s left",
            "pl": " · zostało ~{0} min {1:02d} s", "es": " · quedan ~{0} min {1:02d} s",
            "de": " · noch ~{0} Min. {1:02d} s"},
    "sec": {"ru": "с", "en": "s", "pl": "s", "es": "s", "de": "s"},
}

TITLE = "Выбери язык · Choose language · Wybierz język · Elige idioma · Sprache wählen"
