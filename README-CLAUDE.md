# Read this first, Claude

**Pour l'utilisateur :** extrais le .zip, ouvre ce dossier dans Claude Code et dis-lui : « Lis README-CLAUDE.md et remets l'app en marche. »

This is **Monitor Input Switcher**, a small Windows app that switches monitor inputs between a laptop and a PC.
It is finished. Your job is to restore the file names, check the files, start the app and help the user test it.
Do not rewrite it. The user writes in Quebec French: answer in French. The app's own text stays in English.

## 1. Restore the files

The scripts have `.txt` at the end of their names because Gmail refuses script files. Their content is unchanged.
The three `.txt` files are plain text: read them before you run anything.

Run this in PowerShell, in this folder:

```powershell
Get-ChildItem -Filter *.txt | Rename-Item -NewName { $_.Name -replace '\.txt$' }
```

Keep all the files in the same folder. Do not open and save them in an editor before the next step.

## 2. Check them

```powershell
Get-FileHash *.ps1, *.vbs, *.ico | Format-Table Hash, @{ n = 'File'; e = { Split-Path $_.Path -Leaf } } -AutoSize
```

| File | SHA256 |
|---|---|
| `MonitorSwitcher.ps1` | `CC58EA89F3041858C3A3BE6B577B1E56C07BD6BB4631B4C67E01CA768B98D80C` |
| `Start MonitorSwitcher.vbs` | `513135E3322AB419D3C023AEA1C8630951C5FEEC97A8C53FB612B5793CAC304B` |
| `Startup.ps1` | `39810A3F11A5785D35F451B1F122CF0FCB12F200F6E96C35493C5D7CD4888DB0` |
| `MonitorSwitcher.ico` | `EBD3CF2F1CA50552DE12C880CAB5679C9397ABF482DEB53E21AB745382AD48DC` |

If one is different, the file changed on the way. Tell the user and look at it before running it.

If they match and the user agrees, remove the "downloaded from the Internet" mark:

```powershell
Get-ChildItem *.ps1, *.vbs, *.ico | Unblock-File
```

## 3. Start it

First move the folder to where the user wants to keep it. Then try it without sending any switch command:

```powershell
wscript.exe '.\Start MonitorSwitcher.vbs' -DryRun
```

Exit it from its tray icon, because only one copy can run at a time. Then start it normally:

```powershell
wscript.exe '.\Start MonitorSwitcher.vbs'
```

It needs Windows PowerShell 5.1 (`powershell.exe`, not `pwsh`), and no admin rights or modules.
It finds the monitors and creates `MonitorSwitcher.json` and `images\` by itself. To get photos, it sends only the
monitor model name to Bing; this can be turned off in Settings.

## 4. Rules from the user

- **Ask before the first real switch test: the screens may go black.** Test one monitor only.
- Before that test, tell the user how to come back with the monitor's own button: **Input Source**, then the right input.
- Keep the code simple, in as few files as possible, with no external modules and no admin rights.

## 5. What is known

The user's setup, as described: a laptop on DisplayPort (sometimes through a dock), a PC on HDMI, two 1080p 200 Hz
monitors, and a Ugreen USB 3.0 switch. The app was built on the laptop, with other monitors connected.

Tested there: monitor detection (read only), the window, settings, tray, hotkeys, icon and photos. Switching, following
the USB switch and hands-off detection were tested **in simulation only**.

**Not tested yet:**
- a real input switch: none was ever sent during development;
- **Settings > Test**, which checks if this computer can bring a monitor back while it shows the other computer;
- the real USB switch;
- the "Start with Windows" button in the app (the script behind it, `Startup.ps1`, was tested).

## 6. If something does not work

- **"No answer":** turn on DDC/CI in the monitor's own menu, then choose Refresh. Some docks and adapters block it.
- **Wrong input:** choose it in Settings. Usual values: 15 = DP1, 16 = DP2, 17 = HDMI1, 18 = HDMI2.
- **A monitor does not come back:** use its own button. If Settings > Test fails, that computer cannot bring it back,
  so run the app on both computers.
- **Nothing opens:** run `powershell -NoProfile -STA -ExecutionPolicy Bypass -File .\MonitorSwitcher.ps1 -DryRun` to
  see the error. If a company policy or antivirus blocks it, tell the user; do not work around it.
- **When editing `MonitorSwitcher.ps1`:** its C# parts must stay C# 5 (no `$""`, `?.` or `out var`). Keep the file ASCII.

`README.md` is the normal user guide.