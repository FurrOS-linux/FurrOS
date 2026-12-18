"""A single Windows boot without paging. Never resume a disk write automatically."""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import furros_dl_boot as boot
import furros_dl_space as space

MEM = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management"
ONCE = r"Software\Microsoft\Windows\CurrentVersion\RunOnce"
STATE = "FurrOSPendingResizeV1"
RESTART = 3010

# Only the fixed, system-owned recovery code runs at startup. No EXE path, ISO
# path or disk operation is passed to the scheduler. Ignore later admin edits.
BASE = r"""
$ErrorActionPreference='Stop'
$mm=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management',$true)
$task='FurrOS-RestorePaging-v1'
$key='FurrOSPagingBackupV1'
"""
RESTORE = BASE + r"""
$saved=$mm.GetValue($key)
if ($null -ne $saved) {
    if ($saved.Count -ne 1 -or $saved[0] -notmatch '^(?:C|\?):\\pagefile\.sys(?: [0-9]+ [0-9]+)?$') {throw 'Invalid backup'}
    if ($mm.GetValueNames() -notcontains 'PagingFiles') {throw 'Missing paging configuration'}
    $now=$mm.GetValue('PagingFiles')
    if (!$now.Count) {
        $mm.SetValue('PagingFiles',[string[]]$saved,[Microsoft.Win32.RegistryValueKind]::MultiString)
        $mm.Flush()
        $now=$mm.GetValue('PagingFiles')
    }
    if ($now.Count -ne 1 -or $now[0] -cne $saved[0]) {throw 'Paging settings changed'}
    $mm.DeleteValue($key)
    $mm.Flush()
}
"""
CLEAN = r"""
Unregister-ScheduledTask -TaskName $task -TaskPath '\' -Confirm:$false
"""
ARM = BASE + r"""
if ($mm.GetValueNames() -contains $key -or $mm.GetValueKind('PagingFiles') -ne 'MultiString') {throw 'Pending restore'}
$old=$mm.GetValue('PagingFiles')
$active=@(Get-CimInstance Win32_PageFileUsage)
if ($old.Count -ne 1 -or $old[0] -cne 'ORIGINAL' -or $active.Count -ne 1 -or
    $active[0].Name -ne 'C:\pagefile.sys' -or $active[0].TempPageFile) {throw 'Paging changed'}
$exe=Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
$action=New-ScheduledTaskAction -Execute $exe -Argument '-NoProfile -NonInteractive -Command "RECOVERY"'
$trigger=New-ScheduledTaskTrigger -AtStartup
$settings=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
$principal=New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount
Register-ScheduledTask -TaskPath '\' -TaskName $task -Action $action -Trigger $trigger -Settings $settings -Principal $principal -ErrorAction Stop | Out-Null
try {
    $check=Get-ScheduledTask -TaskName $task -TaskPath '\'
    if ($check.State -ne 'Ready' -or $check.Actions[0].Arguments -cne $action.Arguments) {throw 'Recovery unavailable'}
    $mm.SetValue($key,[string[]]$old,[Microsoft.Win32.RegistryValueKind]::MultiString)
    $mm.Flush()
    if ($mm.GetValue($key)[0] -cne $old[0]) {throw 'Backup failed'}
    $mm.SetValue('PagingFiles',[string[]]@(),[Microsoft.Win32.RegistryValueKind]::MultiString)
    $mm.Flush()
    if ($mm.GetValue('PagingFiles').Count) {throw 'Paging still configured'}
} catch {
    RECOVER_NOW
    throw
}
"""

PROBE = r"""
$ErrorActionPreference='Stop'
$p=@(Get-CimInstance Win32_PageFileUsage)
$pc=Get-CimInstance Win32_ComputerSystem
$os=Get-CimInstance Win32_OperatingSystem
@{names=@($p | ForEach-Object {$_.Name}); temporary=[bool]$p[0].TempPageFile;
mib=[int64]$p[0].AllocatedBaseSize; boot=$os.LastBootUpTime.Ticks.ToString();
ram=$os.TotalVisibleMemorySize*1KB; auto=$pc.AutomaticManagedPagefile} | ConvertTo-Json -Compress
"""


def arm_script(original):
    if not re.fullmatch(r"[Cc?]:\\pagefile\.sys(?: [0-9]{1,9} [0-9]{1,9})?", original, re.I):
        raise ValueError("Unsupported paging configuration")
    recovery = RESTORE + CLEAN
    return (ARM.replace("ORIGINAL", original).replace("RECOVER_NOW", recovery)
            .replace("RECOVERY", recovery.strip().replace("'", "''")))


def identity(plan):
    return hashlib.sha256(json.dumps(plan.identity()).encode()).hexdigest()


def settings():
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, MEM) as key:
        values, kind = winreg.QueryValueEx(key, "PagingFiles")
        if kind != winreg.REG_MULTI_SZ or len(values) != 1:
            raise ValueError("Expected one paging configuration")
        return values[0]


def probe():
    return json.loads(space.run(PROBE, timeout=15))


def eligible(original, status):
    arm_script(original)
    if (status["names"] != [r"C:\pagefile.sys"] or status["temporary"] or status["mib"] <= 0
            or status["ram"] < 7 * space.GIB or status["auto"] != original.startswith("?")):
        raise ValueError("Unsupported paging configuration")


def pending():
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, MEM) as key:
        try:
            return json.loads(winreg.QueryValueEx(key, STATE)[0])
        except FileNotFoundError:
            return None


def forget():
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, MEM, 0, winreg.KEY_SET_VALUE) as key:
        winreg.DeleteValue(key, STATE)


def resume_check(data, plan, size, status, original):
    if data["original"] != original or data["boot"] == status["boot"] or status["names"]:
        raise ValueError("Paging is still active or has not been restored")
    if data["disk"] != identity(plan) or data["size"] != size:
        raise ValueError("Disk or image changed")
    if (type(data["reserve"]) is not int or data["reserve"] <= 0
            or type(data["amount"]) is not int or data["amount"] < plan.shrink_min()):
        raise ValueError("Invalid pending request")
    return data["amount"], data["reserve"]


def cancel_request(data):
    """Undo an armed restart or retry recovery if the boot trigger failed."""
    arm_script(data["original"])
    guard = r"""
if ($mm.GetValueNames() -contains $key -and $mm.GetValue($key)[0] -cne 'ORIGINAL') {
    throw 'Backup mismatch'
}
"""
    space.run(BASE + guard.replace("ORIGINAL", data["original"]) + RESTORE, timeout=None)
    if settings() != data["original"]:
        return 2
    once(False)
    forget()
    return 0


def save_request(data):
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, MEM, 0, winreg.KEY_SET_VALUE) as key:
        winreg.SetValueEx(key, STATE, 0, winreg.REG_SZ, json.dumps(data))
        winreg.FlushKey(key)


def once(enable):
    import winreg
    command = subprocess.list2cmdline([sys.executable, "--resume-live"])
    if len(command) > 259 or "%" in command:
        raise ValueError("Invalid startup path")
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, ONCE) as key:
        if enable:
            winreg.SetValueEx(key, STATE, 0, winreg.REG_SZ, command)
        else:
            try:
                winreg.DeleteValue(key, STATE)
            except FileNotFoundError:
                pass


def start(plan, source, size, amount, lang):
    from PySide6.QtWidgets import QApplication, QMessageBox
    app = QApplication.instance() or QApplication([])
    ru = lang == "ru"
    from furros_downloader_gui import apply_theme
    apply_theme(QApplication.instance())
    try:
        original, status = settings(), probe()
        eligible(original, status)
        if pending() is not None or not space.pagefile_limit():
            raise ValueError("No matching pagefile limit")
        if not plan.limit(size) < amount <= plan.request_limit(size):
            raise ValueError("Invalid request")
        # Never budget space temporarily released by the missing page file.
        reserve = max(status["mib"], int(original.split()[-1]) if " " in original else 0) * space.checks.MIB
        data = dict(original=original, disk=identity(plan), amount=amount, size=size,
                    source=str(source), lang=lang, boot=status["boot"], reserve=reserve)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        QMessageBox.warning(None, "FurrOS", "Не удалось подтвердить ограничение подкачки или безопасное восстановление. Используй флешку."
                            if ru else "Cannot confirm a paging limit or safe recovery. Use USB.")
        return 1223
    msg = (f"Запрошено {amount} ГиБ. Сейчас Windows разрешает {plan.limit(size)} ГиБ.\n\n"
           "На один запуск Windows отключить подкачку? При нехватке памяти программы могут закрыться, "
           "а аварийный дамп может не сохраниться. Сохрани файлы и закрой остальные программы.\n\n"
           "При запуске Windows задание планировщика вернёт исходные параметры даже при отмене. "
           "Подкачка заработает после следующего перезапуска Windows. После входа мастер предложит "
           "проверить размер заново. Разметка потребует отдельного подтверждения."
           if ru else f"Requested {amount} GiB. Windows currently allows {plan.limit(size)} GiB.\n\n"
           "Disable paging for one Windows boot? Apps may close under memory pressure and crash dumps "
           "may be lost. Save files and close other applications.\n\nA startup task restores your settings "
           "even if you cancel. Paging resumes on the following Windows boot. The wizard will reopen "
           "at sign-in. Resizing requires separate confirmation.")
    if QMessageBox.question(None, "FurrOS", msg, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) != QMessageBox.Yes:
        return 1223
    current = space.inspect()
    if (pending() is not None or current.identity() != plan.identity()
            or not current.limit(size) < amount <= current.request_limit(size)):
        return 2
    save_request(data)
    try:
        once(True)
        space.run(arm_script(original), timeout=None)
    except (OSError, subprocess.SubprocessError, ValueError):
        try:
            once(False)
            if settings() == original:
                forget()
        finally:
            QMessageBox.critical(None, "FurrOS", "Подготовка прервана. Проверь виртуальную память в параметрах быстродействия Windows."
                                 if ru else "Preparation failed. Check virtual memory in Windows Performance Options.")
        return 2
    return RESTART


def resume_dialog(app, ru):
    from PySide6.QtWidgets import QMessageBox
    from furros_dl_live import launch
    data = pending()
    if not data:
        return
    ru = data["lang"] == "ru"
    try:
        same_boot = data["boot"] == probe()["boot"]
        if same_boot or settings() != data["original"]:
            raise ValueError("Restart pending or settings changed")
    except (OSError, ValueError, subprocess.SubprocessError):
        prompt = ("Ожидается перезапуск или восстановление подкачки. Отменить план и вернуть исходные настройки сейчас?"
                  if ru else "Restart or paging recovery pending. Cancel the plan and restore settings now?")
        if QMessageBox.question(None, "FurrOS", prompt, QMessageBox.Yes | QMessageBox.No, QMessageBox.No) == QMessageBox.Yes:
            if launch(None, data["lang"], resume=True, cancel=True) == 0:
                QMessageBox.information(None, "FurrOS", "Параметры восстановлены. Перезапусти Windows."
                                        if ru else "Settings restored. Restart Windows.")
            else:
                QMessageBox.critical(None, "FurrOS", "Проверь виртуальную память в параметрах быстродействия Windows."
                                     if ru else "Check virtual memory in Windows Performance Options.")
        return
    message = (f"Параметры подкачки восстановлены. Запрошено {data['amount']} ГиБ. Проверить план? "
               "После завершения или отмены перезапусти Windows для включения подкачки."
               if ru else f"Paging settings restored. Requested {data['amount']} GiB. Review the plan? "
               "Restart Windows after completion or cancellation to activate paging.")
    proceed = QMessageBox.question(None, "FurrOS", message, QMessageBox.Yes | QMessageBox.No, QMessageBox.No)
    code = launch(Path(data["source"]), data["lang"], resume=True, cancel=proceed != QMessageBox.Yes)
    if code == 0 and proceed == QMessageBox.Yes:
        msg = ("В UEFI выбери Boot from File → EFI → FurrOS-Live → live.efi. Подкачка включится при следующем запуске Windows."
               if ru else "In UEFI choose Boot from File → EFI → FurrOS-Live → live.efi. Paging resumes on the next Windows boot.")
    else:
        msg = ("Подготовка не завершена. Перезапусти Windows для включения подкачки. Перед повтором проверь разметку."
               if ru else "Preparation incomplete. Restart Windows to activate paging. Check partition sizes before retrying.")
    QMessageBox.information(None, "FurrOS", msg)
