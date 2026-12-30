# Adds Monitor Input Switcher to Windows startup for the current user, or removes it with -Remove.
param([switch]$Remove, [string]$Folder = [Environment]::GetFolderPath('Startup'))

$link = Join-Path $Folder 'Monitor Input Switcher.lnk'
if ($Remove) {
    if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link; 'Removed from Windows startup.' } else { 'It was not in Windows startup.' }
    return
}
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath = "$env:SystemRoot\System32\wscript.exe"
$shortcut.Arguments = "`"$PSScriptRoot\Start MonitorSwitcher.vbs`" -Minimized"
$shortcut.WorkingDirectory = $PSScriptRoot
$shortcut.IconLocation = "$PSScriptRoot\MonitorSwitcher.ico"
$shortcut.Save()
'Added to Windows startup. It will start in the system tray.'
