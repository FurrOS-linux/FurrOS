"""Windows-only planning and explicitly confirmed shrink of the running system volume."""
from dataclasses import dataclass
import json
import subprocess
import uuid

import furros_dl_boot as boot
import furros_dl_nousb as checks

GIB = checks.GIB
RESERVE = 20 * GIB
MIN_GIB = checks.MIN_UNALLOCATED // GIB
GPT_TAIL = 256 * 1024  # reserve the backup GPT before rounding down to MiB

DISK = r"""
$ErrorActionPreference='Stop'
$WarningPreference='SilentlyContinue'
$ProgressPreference='SilentlyContinue'
$c=Get-Partition -DriveLetter C
$d=Get-Disk -Number $c.DiskNumber
if ($d.PartitionStyle -ne 'GPT' -or !$c.IsBoot -or !$d.IsBoot -or !$d.IsSystem -or $c.IsReadOnly -or !$c.Guid -or !$d.Guid -or $d.HealthStatus -ne 'Healthy') {throw 'Unexpected Windows disk'}
$v=Get-Volume -DriveLetter C
if ($v.FileSystem -ne 'NTFS' -or $v.HealthStatus -ne 'Healthy') {throw 'Windows filesystem'}
"""
READ = DISK + r"""
$min=0
$since=Get-Date
try { $min=(Get-PartitionSupportedSize -DriveLetter C -ErrorAction Stop).SizeMin } catch {}
$blocker=''
$fresh=$false
try {
    $items=Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Microsoft-Windows-Defrag';Id=259;StartTime=$since.AddMinutes(-30)} -MaxEvents 16 -ErrorAction Stop
    foreach ($event in $items) {
        $fields=$event.Properties.Value
        if ($fields.Count -ge 3 -and $fields[1] -eq $v.Path.TrimEnd('\')) {
            $blocker=[string]$fields[2]
            $fresh=$event.TimeCreated -ge $since
            break
        }
    }
} catch {}
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$parts = @(Get-Partition -DiskNumber $d.Number | Sort-Object Offset | ForEach-Object {
    @{ offset=$_.Offset; size=$_.Size; guid=[string]$_.Guid }
})
if ($parts.Count -ne $d.NumberOfPartitions) {throw 'Partition list changed'}
@{blocker=$blocker; fresh=$fresh; parts=$parts; capacity=$d.Size; number=$d.Number; disk=[string]$d.Guid; guid=[string]$c.Guid; size=$c.Size; minimum=$min; free=$v.SizeRemaining; gap=$d.LargestFreeExtent; offset=$c.Offset} | ConvertTo-Json -Compress
"""
# On stripped Windows builds the BitLocker cmdlet and WMI provider may both be missing.
# Only accept a direct plain NTFS boot sector on the active OS disk without an FVE driver.
PLAIN = r"""
$ErrorActionPreference='Stop'
$c=Get-Partition -DriveLetter C
$d=Get-Disk -Number $c.DiskNumber
if ($d.PartitionStyle -ne 'GPT' -or !$c.IsBoot -or !$d.IsBoot -or !$d.IsSystem -or $c.IsReadOnly -or !$c.Guid -or !$d.Guid -or $d.HealthStatus -ne 'Healthy') {throw 'Unexpected Windows disk'}
if (Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Services\fvevol') {throw 'BitLocker driver'}
if (Test-Path "$env:SystemRoot\System32\drivers\fvevol.sys") {throw 'BitLocker driver'}
if (@(Get-CimInstance Win32_SystemDriver -Filter "Name='fvevol'").Count) {throw 'BitLocker active'}
$dev = [IO.File]::Open("\\.\PhysicalDrive$($d.Number)",'Open','Read','ReadWrite')
try {
  $sector=New-Object byte[] 4096
  [void]$dev.Seek($c.Offset,'Begin')
  if ($dev.Read($sector,0,4096) -ne 4096 -or [Text.Encoding]::ASCII.GetString($sector,3,8) -cne 'NTFS    ' -or [BitConverter]::ToUInt16($sector,510) -ne 0xaa55) {throw 'NTFS check failed'}
  if ([BitConverter]::ToUInt16($sector,11) -ne $d.LogicalSectorSize) {throw 'Geometry'}
  'PlainNTFS'
} finally {$dev.Dispose()}
"""
SHRINK = DISK + r"""
if ([guid]$d.Guid -ne [guid]$diskId -or [guid]$c.Guid -ne [guid]$partitionId -or
    $c.Size -ne $oldSize -or $c.Offset -ne $oldOffset -or $d.Number -ne $diskNumber -or
    $newSize -ge $c.Size -or $newSize -lt (Get-PartitionSupportedSize -DriveLetter C).SizeMin -or
    $c.Size - $newSize -lt 1GB -or $v.SizeRemaining -lt ($c.Size - $newSize + 20GB + $pagingReserve)) {throw 'Layout changed'}
Resize-Partition -InputObject $c -Size $newSize -Confirm:$false -ErrorAction Stop
"""

def run(script, timeout=100):
    return subprocess.run(boot.powershell(boot.system_directory(), script), capture_output=True,
                          check=True, timeout=timeout, creationflags=subprocess.CREATE_NO_WINDOW,
                          encoding="utf-8", errors="replace").stdout.strip()


def allowed(report, *, preview=False):
    for item in report.checks:
        if item.state == "pass" or item.key == "unallocated":
            continue
        if item.key == "encryption" and item.state == "unknown":
            if preview or run(PLAIN) == "PlainNTFS":
                continue
        if preview and item.state == "unknown" and not report.elevated:
            continue
        return False
    return bool(report.checks)


@dataclass(frozen=True)
class Layout:
    number: int
    disk: str
    guid: str
    size: int
    minimum: int
    free: int
    gap: int
    offset: int

    # Each entry contains the byte offset, length and unique partition GUID.
    parts: tuple
    capacity: int
    blocker: str = ""
    fresh: bool = False

    def extent(self, amount=0):
        """Conservative MiB boundaries, matching Live's first largest aligned gap."""
        align = checks.MIB
        cursor = align
        selected = (0, 0)
        seen = False
        for start, length, guid in self.parts:
            if start < cursor or length <= 0 or start + length > self.capacity:
                raise ValueError("Inconsistent partition bounds")
            left = (cursor + align - 1) // align * align
            gap = start // align * align - left
            if gap > selected[1]:
                selected = (left, gap)
            cursor = start + length
            if guid == self.guid:
                if seen or start != self.offset or length != self.size or amount * GIB >= length:
                    raise ValueError("Windows partition changed")
                cursor -= amount * GIB
                seen = True
        if not seen:
            raise ValueError("Missing Windows partition")
        left = (cursor + align - 1) // align * align
        tail = (self.capacity - GPT_TAIL) // align * align - left
        if tail > selected[1]:
            selected = (left, tail)
        return selected

    def can_use_gap(self):
        return min(self.gap, self.extent()[1]) >= checks.MIN_UNALLOCATED

    def shrink_min(self):
        # Never shrink C: if Live could choose an unrelated larger region.
        end = self.offset + self.size
        boundary = next((p[0] for p in self.parts if p[0] >= end), self.capacity - GPT_TAIL)
        adjacent = (boundary // checks.MIB - (end + checks.MIB - 1) // checks.MIB) * checks.MIB
        required = max(checks.MIN_UNALLOCATED, self.gap + 2 * checks.MIB) - adjacent
        return max(1, (required + GIB - 1) // GIB)

    def identity(self):
        return self.number, self.disk, self.guid, self.offset, self.size, self.gap, self.parts, self.capacity

    def limit(self, staging):
        if not 0 < self.minimum <= self.size or self.free > self.size:
            return 0
        return max(0, min(self.size - self.minimum, self.free - RESERVE - staging) // GIB)

    def request_limit(self, staging):
        # A request is only a target for another Windows boot, never write authorization.
        return max(0, (self.free - RESERVE - staging) // GIB)

    def validate(self, amount, staging):
        if type(amount) is not int:
            raise ValueError("Invalid size")
        if amount == 0 and self.can_use_gap():
            return
        if not self.shrink_min() <= amount <= self.limit(staging):
            raise ValueError("Invalid shrink amount")
        start, length = self.extent(amount)
        expected = self.offset + self.size - amount * GIB
        if not expected <= start < expected + checks.MIB or length < checks.MIN_UNALLOCATED:
            raise ValueError("Not enough contiguous space")

    def shrink_script(self, amount, reserve=0):
        self.validate(amount, reserve)
        if not amount:
            raise ValueError("No shrink requested")
        return (f"$diskId='{uuid.UUID(self.disk)}';$partitionId='{uuid.UUID(self.guid)}';"
                f"$oldSize={self.size:d};$oldOffset={self.offset:d};$diskNumber={self.number:d};"
                f"$pagingReserve={reserve:d};$newSize={self.size - amount * GIB:d}\n" + SHRINK)


def inspect():
    data = json.loads(run(READ))
    data["parts"] = tuple((p["offset"], p["size"], str(uuid.UUID(p["guid"]))) for p in data["parts"])
    data["guid"] = str(uuid.UUID(data["guid"]))
    state = Layout(**data)
    state.extent()
    if any(type(n) is not int or n < 0 for n in
           (state.size, state.minimum, state.number, state.free, state.offset, state.gap)):
        raise ValueError("Invalid layout")
    return state


def blocker_hint(path, ru):
    if not path:
        return ""
    name = path.split(":", 1)[0].split("\\")[-1][:80]
    key = name.casefold()
    if key.endswith(".evtx"):
        ru_msg, en_msg = "Журнал Windows. Не очищай его. Для большего сжатия используй загрузочную флешку.", "Windows log. Keep it intact. Use a bootable USB for a larger offline shrink."
    elif key in ("pagefile.sys", "swapfile.sys"):
        ru_msg, en_msg = "Подкачка Windows. Во время работы системы переместить её нельзя.", "Windows paging file. It cannot be moved while in use."
    elif key == "hiberfil.sys":
        ru_msg, en_msg = "Файл гибернации. Консолидация его не переместит.", "Hibernation file. Consolidation cannot move it."
    elif "\\system volume information\\" in path.casefold():
        name = "System Volume Information"
        ru_msg, en_msg = "Системные данные. Точки восстановления сохранятся.", "System data. Restore points will be preserved."
    elif key.startswith("$"):
        ru_msg, en_msg = "Метаданные NTFS. Может потребоваться сжатие вне Windows.", "NTFS metadata. Offline shrinking may be needed."
    elif "\\_mei" in path.casefold():
        ru_msg, en_msg = "Временные файлы. Закрой другие копии мастера и повтори проверку.", "Temporary files. Close other wizard instances and check again."
    else:
        ru_msg, en_msg = "Закрой приложение, которое использует файл, и повтори проверку.", "Close the app using this file and check again."
    return name + " · " + (ru_msg if ru else en_msg)


# The elevated process gets a fixed command. No event data or external paths are executed.
CONSOLIDATE = r"""
$ErrorActionPreference='Stop'
$tool=Join-Path ([Environment]::SystemDirectory) 'defrag.exe'
try {
    $job=Start-Process -FilePath $tool -ArgumentList 'C:','/X' -Verb RunAs -WindowStyle Hidden -Wait -PassThru
    exit $job.ExitCode
} catch {
    if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.InnerException.NativeErrorCode -eq 1223) {exit 1223}
    exit 1
}
"""


def consolidate(plan):
    try:
        current = inspect()
        if (current.identity() != plan.identity() or not current.minimum
                or current.free < RESERVE or current.free * 100 < current.size * 15):
            return 414
        return subprocess.run(boot.powershell(boot.system_directory(), CONSOLIDATE),
                              creationflags=subprocess.CREATE_NO_WINDOW).returncode
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError):
        return 1


def apply(plan, amount, reserve=0):
    current = inspect()
    if plan.identity() != current.identity():
        raise ValueError("Disk changed")
    current.validate(amount, reserve)
    if amount:
        # Never kill a running Windows storage transaction or retry it automatically.
        run(current.shrink_script(amount, reserve), timeout=None)
        result = inspect()
        if (result.guid != plan.guid or result.disk != plan.disk or result.size != plan.size - amount * GIB
                or result.offset != plan.offset or result.number != plan.number
                or result.parts != tuple((start, length - (amount * GIB if guid == plan.guid else 0), guid)
                                         for start, length, guid in plan.parts)
                or not result.can_use_gap() or result.extent() != plan.extent(amount)):
            raise ValueError("Unexpected result")


PAGEFILE = r"""
$ErrorActionPreference='Stop'
$v=Get-Volume -DriveLetter C
$events=Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Microsoft-Windows-Defrag';Id=259;StartTime=(Get-Date).AddHours(-1)} -MaxEvents 16 -ErrorAction SilentlyContinue
foreach ($e in $events) {
    $fields=$e.Properties.Value
    if ($fields.Count -ge 3 -and $fields[1] -eq $v.Path.TrimEnd('\')) {
        if ($fields[2] -like '\pagefile.sys:*' -and (Get-CimInstance Win32_PageFileUsage | Where-Object Name -eq 'C:\pagefile.sys')) { 'pagefile' }
        break
    }
}
"""


def pagefile_limit():
    try:
        return run(PAGEFILE, timeout=6) == "pagefile"
    except (OSError, subprocess.SubprocessError):
        return False


def choose(plan, size, lang, requested=None, can_retry=False, offline=False):
    from PySide6.QtWidgets import (QApplication, QDialog, QLabel, QPushButton, QRadioButton,
                                   QSpinBox, QVBoxLayout, QCheckBox, QMessageBox)
    app = QApplication.instance() or QApplication([])
    from furros_downloader_gui import apply_theme
    apply_theme(app)
    app.setApplicationName("FurrOS")
    ru = lang == "ru"
    def t(a, b, de):
        return a if ru else de if lang == "de" else b

    dialog = QDialog()
    dialog.setWindowTitle("FurrOS")
    dialog.setMinimumWidth(560)
    dialog.setStyleSheet("""
        QDialog {background:#26161e}
        QLabel,QRadioButton,QCheckBox,QSpinBox {color:#fff2f3;font-size:15px;padding:4px}
        QSpinBox {background:#422933;border:1px solid #eb89ac;border-radius:6px}
        QPushButton {background:#ff96c6;color:#24141c;font-weight:bold;padding:10px;border-radius:8px}
        QPushButton:disabled,QRadioButton:disabled {background:#38252e;color:#b29ea8}
    """)
    layout = QVBoxLayout(dialog)
    layout.setSpacing(10)
    def label(text):
        w = QLabel(text)
        w.setWordWrap(True)
        layout.addWidget(w)
        return w

    label(t("Установка рядом с Windows", "Install alongside Windows",
            "Neben Windows installieren")).setStyleSheet("font-size:21px;font-weight:bold")
    label(t(f"Диск {plan.number}  ·  C: {plan.size/GIB:.1f} ГиБ  ·  свободно {plan.free/GIB:.1f} ГиБ",
            f"Disk {plan.number}  ·  C: {plan.size/GIB:.1f} GiB  ·  {plan.free/GIB:.1f} GiB free",
            f"Datenträger {plan.number}  ·  C: {plan.size/GIB:.1f} GiB  ·  {plan.free/GIB:.1f} GiB frei"))
    gap = QRadioButton(t(f"Использовать неразмеченное место ({plan.gap/GIB:.1f} ГиБ)",
                         f"Use unallocated space ({plan.gap/GIB:.1f} GiB)",
                         f"Nicht zugeordneten Speicherplatz verwenden ({plan.gap/GIB:.1f} GiB)"))
    shrink = QRadioButton(t("Уменьшить C: средствами Windows", "Shrink C: using Windows",
                            "C: mit Windows verkleinern"))
    limit = plan.limit(size)
    gap.setEnabled(plan.can_use_gap())
    minimum = plan.shrink_min()
    if offline:
        shrink.setText(t("Выбрать размер для проверки в FurrOS Live", "Request a size for FurrOS Live",
                         "Gewünschte Größe für FurrOS Live angeben"))
        minimum = 24
        limit = plan.request_limit(size)
    ceiling = plan.request_limit(size) if can_retry and requested is None else limit
    shrink.setEnabled(ceiling >= minimum)
    layout.addWidget(gap)
    layout.addWidget(shrink)
    amount = QSpinBox()
    if requested is not None:
        ceiling = max(ceiling, requested)
    amount.setRange(minimum, max(minimum, ceiling))
    amount.setValue(requested if requested is not None else min(32, max(minimum, limit)))
    amount.setSuffix(t(" ГиБ", " GiB",
                       " GiB"))
    layout.addWidget(amount)
    summary = label("")
    if offline:
        label(t("Сейчас мастер только скопирует образ и загрузчик. После загрузки в память Live проверит NTFS. Подтверди выбранный размер после проверки. Оставь место для подкачки и обновлений Windows.",
                "Only the ISO and loader will be copied now. Live will check NTFS after booting to RAM. Confirm the selected size after verification. Allow space for Windows paging and updates.",
                "Jetzt werden nur die ISO-Datei und der Bootloader kopiert. Nach dem Start im Arbeitsspeicher prüft das Live-System NTFS. Bestätige danach die gewünschte Größe. Lass Platz für Auslagerungsdatei und Windows-Updates."))
    else:
        label(t("Windows уменьшает том с конца. Файл подкачки или теневые копии могут ограничить размер даже при большом объёме свободного места. Оставим Windows минимум 20 ГиБ свободными при сжатии.",
            "Windows shrinks from the end. Paging files or shadow copies can limit the amount. We reserve 20 GiB of free space for Windows when shrinking.",
                "Windows verkleinert das Volume vom Ende her. Auslagerungsdateien oder Schattenkopien können die Verkleinerung begrenzen. Wir lassen mindestens 20 GiB für Windows frei."))
    if can_retry and ceiling > limit:
        label(t(f"Можно запросить больше {limit} ГиБ. Если мешает подкачка, мастер предложит перезапуск. Точный предел станет известен после проверки.",
                f"You can request more than {limit} GiB. If paging is the blocker, restart to check the actual limit.",
                f"Du kannst mehr als {limit} GiB anfordern. Falls die Auslagerungsdatei die Größe begrenzt, starte zur Prüfung des tatsächlichen Limits neu."))
    if requested is not None:
        label(t(f"Запрошено {requested} ГиБ. После перезапуска доступно до {limit} ГиБ. Изменить размер можно только вручную.",
                f"Requested {requested} GiB. Up to {limit} GiB available after restart. Only you can change the request.",
                f"Angefordert wurden {requested} GiB. Nach dem Neustart sind bis zu {limit} GiB verfügbar. Nur du kannst die gewünschte Größe ändern."))
    label(t("Загрузчик займёт меньше 1 МиБ в EFI/FurrOS-Live. Образ останется в C:\\FurrOS. "
            "Ручной запуск через Boot from File в UEFI. Разделы Linux создаст Live-установщик после отдельного подтверждения.",
            "The loader uses less than 1 MiB in EFI/FurrOS-Live. The ISO stays in C:\\FurrOS. "
            "Manual boot uses UEFI Boot from File. The live installer creates Linux partitions after separate confirmation.",
            "Der Bootloader belegt weniger als 1 MiB in EFI/FurrOS-Live. Die ISO-Datei bleibt in C:\\FurrOS. Wähle für den manuellen Start „Boot from File“ im UEFI. Der Live-Installer erstellt Linux-Partitionen erst nach gesonderter Bestätigung."))
    backup = QCheckBox(t("Важные файлы сохранены отдельно, питание подключено", "I backed up my files and connected power",
                         "Ich habe meine Dateien gesichert und das Netzteil angeschlossen"))
    layout.addWidget(backup)
    go = QPushButton()
    go.setAutoDefault(False)
    layout.addWidget(go)
    cancel = QPushButton(t("Отмена", "Cancel",
                           "Abbrechen"))
    cancel.setDefault(True)
    cancel.clicked.connect(dialog.reject)
    layout.addWidget(cancel)
    def update():
        resize = shrink.isChecked()
        amount.setEnabled(resize)
        if offline:
            summary.setText(t(f"Запрос на уменьшение C: на {amount.value()} ГиБ. Предварительный максимум {limit} ГиБ. Точный предел определит Live.",
                              f"Request to shrink C: by {amount.value()} GiB. Estimated maximum {limit} GiB. Live will check the actual limit.",
                              f"C: soll um {amount.value()} GiB verkleinert werden. Geschätztes Maximum: {limit} GiB. Das Live-System prüft das tatsächliche Limit."))
            go.setEnabled(backup.isChecked() and resize and minimum <= amount.value() <= limit)
            go.setText(t("Подготовить установку", "Prepare Live boot",
                         "Live-Start vorbereiten"))
            return
        if resize and amount.value() > limit:
            retry = can_retry and requested is None
            summary.setText(t(f"Сейчас доступно до {limit} ГиБ. Раздел пока не изменится.",
                              f"Up to {limit} GiB available now. No resize will occur yet.",
                              f"Derzeit sind bis zu {limit} GiB verfügbar. Die Größe wird noch nicht geändert."))
            go.setEnabled(backup.isChecked() and retry)
            go.setText(t("Проверить подкачку", "Check paging",
                         "Auslagerungsdatei prüfen") if retry else t("Выбери меньший размер", "Choose a smaller size",
                                                                                                "Kleinere Größe wählen"))
            return
        if resize:
            remaining = plan.size / GIB - amount.value()
            summary.setText(t(f"После уменьшения C: останется {remaining:.1f} ГиБ. Доступно для выделения до {limit} ГиБ.",
                              f"C: will be {remaining:.1f} GiB. You can allocate up to {limit} GiB.",
                              f"C: wird {remaining:.1f} GiB groß sein. Du kannst bis zu {limit} GiB zuweisen."))
        elif gap.isChecked():
            summary.setText(t("Размер разделов Windows сохранится.", "Windows partitions will keep their sizes.",
                              "Die Windows-Partitionen behalten ihre Größe."))
        else:
            summary.setText(t("Нужно минимум 24 ГиБ непрерывного места. Windows не разрешает освободить столько сейчас.",
                              "At least 24 GiB of contiguous space is needed. Windows cannot free that much now.",
                              "Mindestens 24 GiB zusammenhängender Speicherplatz erforderlich. Windows kann derzeit nicht so viel freigeben."))
        if resize or gap.isChecked():
            start, length = plan.extent(amount.value() if resize else 0)
            summary.setText(summary.text() + t(
                f"\nFurrOS займёт крупнейшую область {length/GIB:.2f} ГиБ с отметки {start/GIB:.2f} ГиБ.",
                f"\nFurrOS will use the largest gap of {length/GIB:.2f} GiB starting at {start/GIB:.2f} GiB.",
                                               f"\nFurrOS belegt den größten freien Bereich von {length/GIB:.2f} GiB ab {start/GIB:.2f} GiB."))
        go.setEnabled(backup.isChecked() and (resize or gap.isChecked()))
        go.setText(t("Проверить план", "Review plan",
                     "Plan prüfen"))
    def confirm():
        n = amount.value() if shrink.isChecked() else 0
        if offline:
            prompt = t(f"Скопировать ISO на C: и загрузчик в EFI? В Live будет предложено освободить {n} ГиБ. Сейчас разделы не изменятся.",
                       f"Copy the ISO to C: and loader to EFI? Live will offer to release {n} GiB. No partitions will be resized now.",
                       f"ISO-Datei auf C: und Bootloader auf die EFI-Partition kopieren? Das Live-System wird anbieten, {n} GiB freizugeben. Jetzt werden keine Partitionen verkleinert.")
            if go.isEnabled() and QMessageBox.question(dialog, "FurrOS", prompt, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) == QMessageBox.Yes:
                dialog.accept()
            return
        if n > limit:
            if can_retry and requested is None and n <= ceiling and backup.isChecked():
                dialog.accept()
            return
        plan.validate(n, size)
        text = (t(f"Уменьшить C: на диске {plan.number} на {n} ГиБ? Изменение сохранится даже при отмене установки.",
                  f"Shrink C: on disk {plan.number} by {n} GiB? This change persists if you cancel installation.",
                  f"C: auf Datenträger {plan.number} um {n} GiB verkleinern? Diese Änderung bleibt auch beim Abbruch der Installation bestehen.")
                if n else t("Оставить размеры разделов без изменений?", "Keep partition sizes unchanged?",
                            "Partitionsgrößen unverändert lassen?"))
        text += t("\nСкопировать ISO на C: и загрузчик в EFI?", "\nCopy the ISO to C: and the loader to EFI?",
                  "\nISO-Datei auf C: und Bootloader auf die EFI-Partition kopieren?")
        if QMessageBox.question(dialog, "FurrOS", text, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) == QMessageBox.Yes:
            dialog.accept()
    for signal in (gap.toggled, shrink.toggled, amount.valueChanged, backup.toggled):
        signal.connect(update)
    if requested is not None:
        if shrink.isEnabled():
            shrink.setChecked(True)
    elif gap.isEnabled():
        gap.setChecked(True)
    elif shrink.isEnabled():
        shrink.setChecked(True)
    update()
    go.clicked.connect(confirm)
    if dialog.exec() == QDialog.Accepted:
        return amount.value() if shrink.isChecked() else 0
    return None
