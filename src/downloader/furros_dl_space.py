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
$min=$c.Size
try { $min=(Get-PartitionSupportedSize -DriveLetter C).SizeMin } catch {}
$parts = @(Get-Partition -DiskNumber $d.Number | Sort-Object Offset | ForEach-Object {
    @{ offset=$_.Offset; size=$_.Size; guid=[string]$_.Guid }
})
if ($parts.Count -ne $d.NumberOfPartitions) {throw 'Partition list changed'}
@{parts=$parts; capacity=$d.Size; number=$d.Number; disk=[string]$d.Guid; guid=[string]$c.Guid; size=$c.Size; minimum=$min; free=$v.SizeRemaining; gap=$d.LargestFreeExtent; offset=$c.Offset} | ConvertTo-Json -Compress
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
    $c.Size - $newSize -lt 1GB -or $v.SizeRemaining -lt ($c.Size - $newSize + 20GB)) {throw 'Layout changed'}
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

    def shrink_script(self, amount):
        self.validate(amount, 0)
        if not amount:
            raise ValueError("No shrink requested")
        return (f"$diskId='{uuid.UUID(self.disk)}';$partitionId='{uuid.UUID(self.guid)}';"
                f"$oldSize={self.size:d};$oldOffset={self.offset:d};$diskNumber={self.number:d};"
                f"$newSize={self.size - amount * GIB:d}\n" + SHRINK)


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


def apply(plan, amount):
    current = inspect()
    if plan.identity() != current.identity():
        raise ValueError("Disk changed")
    current.validate(amount, 0)
    if amount:
        # Never kill a running Windows storage transaction or retry it automatically.
        run(current.shrink_script(amount), timeout=None)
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


def choose(plan, size, lang):
    from PySide6.QtWidgets import (QApplication, QDialog, QLabel, QPushButton, QRadioButton,
                                   QSpinBox, QVBoxLayout, QCheckBox, QMessageBox)
    app = QApplication.instance() or QApplication([])
    app.setApplicationName("FurrOS")
    ru = lang == "ru"
    def t(a, b):
        return a if ru else b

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

    label(t("Установка рядом с Windows", "Install alongside Windows")).setStyleSheet("font-size:21px;font-weight:bold")
    label(t(f"Диск {plan.number}  ·  C: {plan.size/GIB:.1f} ГиБ  ·  свободно {plan.free/GIB:.1f} ГиБ",
            f"Disk {plan.number}  ·  C: {plan.size/GIB:.1f} GiB  ·  {plan.free/GIB:.1f} GiB free"))
    gap = QRadioButton(t(f"Использовать неразмеченное место ({plan.gap/GIB:.1f} ГиБ)",
                         f"Use unallocated space ({plan.gap/GIB:.1f} GiB)"))
    shrink = QRadioButton(t("Уменьшить C: средствами Windows", "Shrink C: using Windows"))
    limit = plan.limit(size)
    gap.setEnabled(plan.can_use_gap())
    minimum = plan.shrink_min()
    shrink.setEnabled(limit >= minimum)
    layout.addWidget(gap)
    layout.addWidget(shrink)
    amount = QSpinBox()
    amount.setRange(minimum, max(minimum, limit))
    amount.setValue(min(32, max(MIN_GIB, limit)))
    amount.setSuffix(t(" ГиБ", " GiB"))
    layout.addWidget(amount)
    summary = label("")
    label(t("Windows уменьшает том с конца. Файл подкачки или теневые копии могут ограничить размер даже при большом объёме свободного места. Оставим Windows минимум 20 ГиБ свободными при сжатии.",
            "Windows shrinks from the end. Paging files or shadow copies can limit the amount. We reserve 20 GiB of free space for Windows when shrinking."))
    if plan.size - plan.minimum < plan.free - RESERVE - size:
        help_button = QPushButton(t(f"Нужно больше {limit} ГиБ?", f"Need more than {limit} GiB?"))
        help_button.setAutoDefault(False)
        layout.addWidget(help_button)

        def explain():
            reason = (t("По последнему отчёту Windows сжатию мешал файл подкачки на C:.",
                        "Windows last reported a paging file on C: blocking the shrink.")
                      if pagefile_limit() else
                      t("Точная причина ограничения неизвестна.", "The exact cause is unknown."))
            message = reason + t(
                "\n\nСохрани резервную копию. Если неразмеченного места мало, загрузи FurrOS с флешки в UEFI "
                "и выбери «Рядом с Windows». Если Live предложит уменьшить раздел, проверь доступный размер и план. "
                "Не выбирай «Весь диск».\n\nБез флешки можно временно перенести подкачку на другой внутренний том "
                "с достаточным местом. Запиши исходные настройки. В разделе «Дополнительно» → «Виртуальная память» "
                "сначала задай размер по выбору системы на другом томе. Не оставляй ПК без подкачки. "
                "После переноса перезагрузи Windows и заново открой мастер. После разметки верни настройки и перезагрузи Windows."
                "\n\nОткрыть параметры быстродействия? Мастер закроет текущий план без изменений.",
                "\n\nMake a backup. If unallocated space is insufficient, boot the USB in UEFI mode and choose Install alongside Windows. "
                "If Live offers resizing, review the size and plan. Avoid the whole-disk option."
                "\n\nWithout USB you can temporarily move paging to another internal volume with enough space. "
                "Record your settings. Under Advanced → Virtual memory, enable system-managed paging on the other volume first. "
                "Keep paging enabled. Restart Windows after moving and reopen the wizard. Restore settings and restart after partitioning."
                "\n\nOpen Performance Options and discard this plan?")
            if QMessageBox.question(dialog, "FurrOS", message, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) == QMessageBox.Yes:
                try:
                    subprocess.Popen([str(boot.system_directory() / "SystemPropertiesPerformance.exe")])
                except OSError:
                    QMessageBox.warning(dialog, "FurrOS", t("Не удалось открыть параметры.", "Could not open settings."))
                else:
                    dialog.reject()
        help_button.clicked.connect(explain)
    label(t("Загрузчик займёт меньше 1 МиБ в EFI/FurrOS-Live. Образ останется в C:\\FurrOS. "
            "Для запуска нужен Boot from File в UEFI. Разделы Linux создаст Live-установщик после отдельного подтверждения.",
            "The loader uses less than 1 MiB in EFI/FurrOS-Live. The ISO stays in C:\\FurrOS. "
            "UEFI Boot from File is required. The live installer creates Linux partitions after separate confirmation."))
    backup = QCheckBox(t("Важные файлы сохранены отдельно, питание подключено", "I backed up my files and connected power"))
    layout.addWidget(backup)
    go = QPushButton()
    go.setAutoDefault(False)
    layout.addWidget(go)
    cancel = QPushButton(t("Отмена", "Cancel"))
    cancel.setDefault(True)
    cancel.clicked.connect(dialog.reject)
    layout.addWidget(cancel)
    def update():
        resize = shrink.isChecked()
        amount.setEnabled(resize)
        if resize:
            remaining = plan.size / GIB - amount.value()
            summary.setText(t(f"После уменьшения C: останется {remaining:.1f} ГиБ. Доступно для выделения до {limit} ГиБ.",
                              f"C: will be {remaining:.1f} GiB. You can allocate up to {limit} GiB."))
        elif gap.isChecked():
            summary.setText(t("Размер разделов Windows сохранится.", "Windows partitions will keep their sizes."))
        else:
            summary.setText(t("Нужно минимум 24 ГиБ непрерывного места. Windows не разрешает освободить столько сейчас.",
                              "At least 24 GiB of contiguous space is needed. Windows cannot free that much now."))
        if resize or gap.isChecked():
            start, length = plan.extent(amount.value() if resize else 0)
            summary.setText(summary.text() + t(
                f"\nFurrOS займёт крупнейшую область {length/GIB:.2f} ГиБ с отметки {start/GIB:.2f} ГиБ.",
                f"\nFurrOS will use the largest gap of {length/GIB:.2f} GiB starting at {start/GIB:.2f} GiB."))
        go.setEnabled(backup.isChecked() and (resize or gap.isChecked()))
        go.setText(t("Проверить план", "Review plan"))
    def confirm():
        n = amount.value() if shrink.isChecked() else 0
        plan.validate(n, size)
        text = (t(f"Уменьшить C: на диске {plan.number} на {n} ГиБ? Изменение сохранится даже при отмене установки.",
                  f"Shrink C: on disk {plan.number} by {n} GiB? This change persists if you cancel installation.")
                if n else t("Оставить размеры разделов без изменений?", "Keep partition sizes unchanged?"))
        text += t("\nСкопировать ISO на C: и загрузчик в EFI?", "\nCopy the ISO to C: and the loader to EFI?")
        if QMessageBox.question(dialog, "FurrOS", text, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) == QMessageBox.Yes:
            dialog.accept()
    for signal in (gap.toggled, shrink.toggled, amount.valueChanged, backup.toggled):
        signal.connect(update)
    if gap.isEnabled():
        gap.setChecked(True)
    update()
    go.clicked.connect(confirm)
    if dialog.exec() == QDialog.Accepted:
        return amount.value() if shrink.isChecked() else 0
    return None
