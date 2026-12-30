# Monitor Input Switcher

Switches the input of your monitors (DisplayPort / HDMI) with DDC/CI, from a small window, the system tray or two
hotkeys. It needs only Windows PowerShell 5.1: no install, no modules, no admin rights.

## Start

If you got this as a .zip: right-click the .zip, choose **Properties**, check **Unblock** if it is there, then extract it.
Put the folder where you want to keep it, on each computer.

Double-click **`Start MonitorSwitcher.vbs`**. Closing the window keeps the app in the system tray; right-click the
tray icon to switch or exit.

The window shows your desk: your monitors from left to right, the two computers below, and a moving cable from the
computer each monitor is showing. Hold the mouse over an **i** for details.

| Action | In the window | Hotkey |
|---|---|---|
| Laptop (DisplayPort) on every monitor | Click the laptop | Ctrl+Alt+1 |
| PC (HDMI) on every monitor | Click the PC | Ctrl+Alt+2 |
| One monitor only, to the other computer | Click its picture | |

Use the **left** Alt key. Right Alt is AltGr on some keyboards (AltGr+2 types `@` in Canadian French), so the app
leaves it alone.

## Setup is automatic

At the first start the app finds each external monitor, reads which inputs it has and picks one DisplayPort and one
HDMI input. To choose others, open **Settings**, pick an input from the list (or type its number) and choose **Save**.
**Re-detect** sets up the monitors shown again from zero.

The usual values are 15 = DP1, 16 = DP2, 17 = HDMI1 and 18 = HDMI2.

Settings are saved in `MonitorSwitcher.json`, next to the script. They are kept per computer, so you can copy the folder
to your PC and your laptops. Run the app on every computer you want to switch from.

## Monitor photos

The app looks for a photo of each monitor on the web, once per model, and keeps it in the `images` folder. It sends only
the model name, such as "DELL P2722H", to Bing. The photo is a best guess: in Settings, click it to try another one, or
replace the file in `images` with your own picture of the same name. Turn off **Monitor photos from the web** to stop the
searches; without a photo, the app draws the monitor.

## Direct cable or dock

Both work: computer to monitor, and computer to dock to monitor. A monitor keeps its settings when you move between
the two. Some docks and adapters block DDC/CI; the monitor then says "no answer".

## USB switch (optional)

The monitors can follow the button of a USB switch, such as a Ugreen one. In **Settings**, turn on **Follow a USB
switch**, then press its button once so the app learns its devices. Turn it off at any time; the app remembers the
switch. Use **Set up again** if you move it to another USB port. Check that **This computer is** shows the right button.

Do this on both computers. The computer that loses the USB devices switches the monitors to the other one.

## Hands-off detected

Keep the app running on both computers. The two apps do not talk to each other: each one notices when the monitors or
the USB switch move without its own command, and says **Hands-off detected**. It re-reads the inputs about every 5
seconds. It cannot tell if the app is really running on the other computer.

## Coming back

A computer can bring a monitor back only if the monitor still listens to it while showing another input. To check, use
**Settings > Test** on one monitor. The result stays in its **i**, and a warning shows under it if it cannot be done.

If a screen stays black, use the button or joystick on the monitor: open **Input Source** and choose your input.

## Problems

- **No answer or failed:** turn on DDC/CI in the monitor's own menu, then choose Refresh.
- **Not reachable from this computer:** Windows no longer sees the monitor. Use the monitor's own button.
- **Hotkey already used:** another program has it. The buttons and the tray menu still work.

## Windows startup (optional)

Turn on **Start with Windows** in Settings, once this folder is where you want to keep it. The same thing from a
terminal in this folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\Startup.ps1
```

```powershell
powershell -ExecutionPolicy Bypass -File .\Startup.ps1 -Remove
```
To try the app without sending any switch command, run `MonitorSwitcher.ps1 -DryRun`.
