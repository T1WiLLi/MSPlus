' Starts MonitorSwitcher.ps1 with no console window. Extra arguments (-Minimized, -DryRun) are passed on.
folder = CreateObject("Scripting.FileSystemObject").GetParentFolderName(WScript.ScriptFullName)
command = "powershell.exe -NoProfile -STA -ExecutionPolicy Bypass -File """ & folder & "\MonitorSwitcher.ps1"""
For Each argument In WScript.Arguments
    command = command & " " & argument
Next
CreateObject("WScript.Shell").Run command, 0, False
