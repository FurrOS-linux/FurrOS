"""Bundle the same catalog and license as the Live build without a Python GUI dependency."""
from html import unescape
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
import json
from pathlib import Path
import re
import sys

root = Path(__file__).resolve().parents[1]
font = TTFont(root.parents[1] / "profile/airootfs/usr/share/fonts/furros/Nunito.ttf", recalcTimestamp=False)
for weight in (400, 800, 900):
    instance = instantiateVariableFont(font, {"wght": {400: 350, 800: 720, 900: 870}[weight]})
    instance.save(Path(sys.argv[1]).with_name(f"Nunito-{weight}.ttf"))
sys.path.insert(0, str(root))
import catalog as c
from terms import TERMS
from i18n import STRINGS


def text(html):
    return unescape(re.sub(r"<[^>]*>", "", re.sub(r"<br\s*/?>|</(?:p|h3|li)>", "\n", html))).strip()


pages = ["Привет", "Условия", "Проверка", "Регион", "Диск", "Оболочка", "Программы", "Оформление",
         "Аккаунт", "Итог", "Установка", "Готово"]
titles = ["Привет! Я Лапа 🐾", "Условия использования", "Проверка готовности", "Где ты живёшь?",
          "Куда ставим?", "Выбери рабочий стол", "Какие программы поставить?", "Обои и мелочи",
          "Кто ты?", "Всё проверим?", "Устанавливаю FurrOS", "Готово!"]
labels = {
    "Введи {0} для подтверждения": ["Type {0} to confirm", "Wpisz {0}, aby potwierdzić", "Escribe {0} para confirmar"],
    "Не удалось определить видеокарту": ["Could not identify the graphics card", "Nie udało się rozpoznać karty graficznej", "No se pudo identificar la tarjeta gráfica"],
    "Зеркала Arch Linux недоступны": ["Arch Linux mirrors are unavailable", "Serwery Arch Linux są niedostępne", "Los servidores de Arch Linux no están disponibles"],
    "Принять условия": ["Accept the terms", "Akceptuję warunki", "Acepto las condiciones"],
    "Обновить": ["Refresh", "Odśwież", "Actualizar"],
    "Весь диск": ["Erase disk", "Wymaż dysk", "Borrar disco"],
    "Рядом с Windows": ["Alongside Windows", "Obok Windows", "Junto a Windows"],
    "Свои разделы": ["Manual partitions", "Własne partycje", "Particiones manuales"],
    "Подтверждаю форматирование отмеченных разделов": ["Confirm formatting the listed partitions", "Potwierdzam formatowanie wskazanych partycji", "Confirmo el formateo de las particiones indicadas"],
    "Все данные на диске будут удалены": ["All data on this disk will be erased", "Wszystkie dane na dysku zostaną usunięte", "Se borrarán todos los datos del disco"],
    "Уменьшить NTFS на": ["Shrink NTFS by", "Zmniejsz NTFS o", "Reducir NTFS en"],
    "Оставить резервную копию данных перед изменением разделов": ["Back up your data before changing partitions", "Wykonaj kopię danych przed zmianą partycji", "Haz una copia de seguridad antes de modificar las particiones"],
    "Подключись к Wi-Fi или вставь кабель Ethernet. Можно продолжить без сети и установить Xfce.": [
        "Connect to Wi-Fi or plug in Ethernet. You can continue offline and install Xfce.",
        "Połącz się z Wi-Fi lub podłącz kabel Ethernet. Możesz zainstalować Xfce bez sieci.",
        "Conéctate a Wi-Fi o enchufa el cable Ethernet. Puedes instalar Xfce sin conexión."],
    "Для загрузки пакетов подключись к Wi-Fi или вставь кабель Ethernet и повтори проверку.": [
        "Connect to Wi-Fi or plug in Ethernet and check again to download packages.",
        "Aby pobrać pakiety, połącz się z Wi-Fi lub podłącz kabel Ethernet i ponów test.",
        "Para descargar paquetes, conéctate a Wi-Fi o enchufa el cable Ethernet y repite la prueba."],
    "Локальная установка без сети": ["Offline installation", "Instalacja offline", "Instalación sin conexión"],
    "Дополнения требуют сети": ["Extras require a connection", "Dodatki wymagają połączenia", "Los extras requieren conexión"],
    "Доступно": ["Available", "Dostępne", "Disponible"],
    "Пароль LUKS": ["LUKS passphrase", "Hasło LUKS", "Contraseña LUKS"],
    "Повторить пароль": ["Repeat password", "Powtórz hasło", "Repetir contraseña"],
    "Логин": ["Username", "Login", "Usuario"],
    "Имя": ["Name", "Imię", "Nombre"],
    "Имя компьютера": ["Hostname", "Nazwa komputera", "Nombre del equipo"],
    "Пароль": ["Password", "Hasło", "Contraseña"],
    "Вход без пароля": ["Sign in automatically", "Automatyczne logowanie", "Inicio automático"],
    "Заблокировать root": ["Lock root", "Zablokuj root", "Bloquear root"],
    "Пароль не короче 8 символов": ["Use at least 8 characters", "Co najmniej 8 znaków", "Al menos 8 caracteres"],
    "Установка остановлена": ["Installation stopped", "Instalacja zatrzymana", "Instalación detenida"],
    "Прервать установку": ["Abort installation", "Przerwij instalację", "Detener instalación"],
    "Перезагрузить": ["Restart", "Uruchom ponownie", "Reiniciar"],
    "Проверочный режим": ["Simulation", "Symulacja", "Simulación"],
    "Сеть": ["Network", "Sieć", "Red"],
    "Часовой пояс": ["Time zone", "Strefa czasowa", "Zona horaria"],
    "Раскладки": ["Layouts", "Układy", "Distribuciones"],
    "Нет подходящих дисков": ["No suitable disks", "Brak odpowiednich dysków", "No hay discos adecuados"],
    "Отключи Secure Boot": ["Disable Secure Boot", "Wyłącz Secure Boot", "Desactiva Secure Boot"],
    "Живые обои": ["Animated wallpapers", "Animowane tapety", "Fondos animados"],
    "Возможны вспышки": ["Flashing images", "Migające obrazy", "Imágenes parpadeantes"],
    "Нет": ["None", "Brak", "Ninguno"],
    "Пропустить": ["Skip", "Pomiń", "Omitir"],
    "Выйти": ["Exit", "Wyjdź", "Salir"],
    "Назад": ["Back", "Wstecz", "Atrás"],
    "Далее": ["Next", "Dalej", "Siguiente"],
    "Установить FurrOS": ["Install FurrOS", "Zainstaluj FurrOS", "Instalar FurrOS"],
}
for key, words in labels.items():
    STRINGS.setdefault(key, dict(zip(("en", "pl", "es"), words)))
screens = {'mood': ['wave',
          'hoodie',
          'timer',
          'hoodie',
          'grr',
          'wave',
          'hoodie',
          'wave',
          'hoodie',
          'grr',
          'timer',
          'wave'],
 'subtitle': ['',
              'Прочитай, пожалуйста. Тут коротко и по делу',
              'Смотрю, подходит ли компьютер для FurrOS',
              'Часовой пояс и раскладки клавиатуры',
              'Выбери, как ставить FurrOS, и диск',
              'Это то, как будет выглядеть и ощущаться система. Все варианты оформлены в стиле '
              'FurrOS',
              'Отметь всё, что пригодится. Потом можно доставить что угодно через терминал или '
              'магазин',
              'Выбери обои. Их можно поменять в любой момент',
              'Создадим твой аккаунт',
              'Последний шанс что-то поменять',
              'Можно расслабиться: я всё сделаю сама',
              ''],
 'tip': ['Я буду рядом всю установку и подскажу, если что-то непонятно. Наведи мышку на любой '
         'пункт, чтобы узнать больше!',
         'Главное: FurrOS бесплатная, без гарантий, слежки нет, а арт принадлежит его авторам и '
         'только для личного использования.',
         'Красный пункт останавливает установку, жёлтый просто предупреждает. Если нет интернета, '
         'подключись через значок сети в углу экрана.',
         'Проверь часовой пояс. Первая раскладка в списке станет основной.',
         'Грр! В режиме «Весь диск» всё, что на нём есть, исчезнет. Чтобы оставить Windows, выбери '
         '«Рядом с Windows».',
         'Если сомневаешься, бери KDE Plasma: она самая дружелюбная. Хочешь что-то экзотическое? '
         'Hyprland с анимациями просто огонь 🔥',
         'Программы из официальных репозиториев можно поставить позже через pacman. Для пакетов '
         'AUR нужна отдельная сборка.',
         'Обои с моими портретами самые лучшие, я проверяла 😌 А анимированные двигаются прямо на '
         'рабочем столе!',
         'Пароль понадобится для входа и для команд с sudo. Придумай такой, который не забудешь, '
         'но который не угадает соседский кот.',
         'Посмотри внимательно, особенно на диск. После нажатия «Установить» назад дороги нет!',
         '',
         '']}
data = dict(**screens, pages=pages, titles=titles, languages=c.LANGUAGES, strings=STRINGS, terms={k: text(v.replace("<b>", "**").replace("</b>", "**")) for k,v in TERMS.items()},
            slides=c.SLIDES, steps=c.INSTALL_STEPS, tiling=sorted(c.TILING), desktops=c.DESKTOPS, apps=c.APP_BUNDLES, kernels=c.KERNELS, locales=c.LOCALES, keyboards=c.KEYBOARDS,
            toggles=c.LAYOUT_TOGGLES, wallpapers=c.WALLPAPERS, animated=c.ANIMATED, video=sorted(c.VIDEO_DESKTOPS),
            min_password=c.MIN_PASSWORD_LENGTH, linux_parts=sorted(c.LINUX_PARTITIONS),
            version=(root.parents[1] / "VERSION").read_text().strip())
Path(sys.argv[1]).write_text(json.dumps(data, ensure_ascii=False, default=sorted), encoding="utf-8")
