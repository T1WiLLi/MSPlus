# MSPlus

MSPlus switches the input of external monitors between computers over DDC/CI. Use the desktop window, the system tray or menu bar, global shortcuts, or a learned USB switch.

## Install and open

Download the package for your computer from [Releases](https://github.com/T1WiLLi/MSPlus/releases).

- **Windows x64** — put `MSPlus-windows-x64.exe` where you want to keep it and open it. The executable is portable.
- **macOS 11 or later** — open `MSPlus-macos-universal.dmg` and drag MSPlus into Applications. The universal build supports Intel and Apple Silicon. macOS can block downloaded builds that lack Developer ID signing and notarization.

Add sources in **Settings > Devices** and identify this computer. With the external displays showing this computer, choose **Auto-configure** on the desk. It matches displays reported by the system with the active DDC/CI input read from each display. It updates the local device’s binding and clears any conflicting binding on the same port. **Refresh** only detects the current state.

In **Settings > Display bindings**, pick a monitor and choose a port or leave a device unbound. Each display can have a different set of devices and input numbers. Typical values are 15 and 16 for DisplayPort, 17 and 18 for HDMI, and 27 for USB-C. Check the monitor’s own menu and reported input, since numbering can vary.

Use a display’s source menu to switch it individually, or choose a device under **Switch all bound displays**. In **Settings > Devices**, assign either shortcut to any device. Windows uses **Ctrl + Left Alt + 1/2** and macOS uses **Control + Option + 1/2**. Closing the window sends MSPlus to the tray or menu bar when available. Choose **Exit** there to quit.

The **Desk** shows the desktop positions and orientations reported by Windows or macOS. Drag a display to move it. Select it and click its rotate handle to turn it 90°, or choose an exact orientation from its context menu. Drag the background to orbit or hold Shift to pan. Choose a device beside **Presets**, then save the layout under a name. Each device can have several named presets. Use **Apply to this computer** to preview the local OS arrangement and confirm within 15 seconds. On macOS, set the matching rotation in Displays settings before applying. MSPlus stores presets on the computer where you save them. **Settings** can restore this computer’s last applied layout when its displays return.

To follow a USB switch, select what should happen when the USB devices leave in **Settings > General**, enable USB following, and save. Press the physical button when prompted to learn the switch. Repeat on the other computer and set **This computer** on each installation. Start at login is optional.

If a monitor does not answer, enable DDC/CI in its on-screen menu and refresh. Docks, adapters, and some ports can block DDC/CI. **Test return** checks whether a monitor can be switched back from the other input. If a screen goes black, use the monitor’s own **Input Source** menu to return.

## Simulation and migration

Use `--dry-run` to run read-only monitor detection and simulate switching. Simulation keeps its own settings. In PowerShell, for example:

```powershell
.\MSPlus-windows-x64.exe --dry-run
```

On Windows, MSPlus imports the old `MonitorSwitcher.json` when creating its first settings file if the old file is in the working directory or beside the executable. For a different location, pass `--import-legacy <path>` on first launch. Quit the PowerShell version before using the Rust version, and disable the old Start with Windows shortcut if you enabled it. MSPlus writes new settings and photo files to your user profile. You can enable photo search in Settings. Search requests contain the monitor model name with generic product-photo terms.

## Development

The interface and app logic are Rust. `src/platform/` contains the Windows Monitor Configuration API and macOS DDC backends, USB enumeration, and login integration. The DDC worker serializes monitor operations. The UI, settings, photos, tray and hotkeys, and USB-switch state have separate modules.

```shell
cargo fmt --all --check
cargo test --locked
cargo run --locked -- --dry-run
```

Windows and macOS are the native targets for monitor control. WSL or Docker can run the unit tests without installing Rust on Windows. A Linux build can preview the interface. The hardware tests need the corresponding host OS and an external monitor.

## Releases

[Release MSPlus](.github/workflows/build-release.yml) builds a portable Windows executable and a universal macOS disk image. The workflow runs only when dispatched by a maintainer.

For a release, update the version in `Cargo.toml` and regenerate `Cargo.lock`. Once that commit is on `main`, push a matching tag such as `v0.2.0`. Open **Actions > Release MSPlus > Run workflow**, select `main` and enter the tag. The workflow builds the tagged commit and attaches both packages to a **draft GitHub release** for review.

Windows builds currently ship without Authenticode signing. macOS builds use ad-hoc signing by default. To enable Developer ID signing and notarization for tagged builds, configure the repository secrets `APPLE_CERTIFICATE_BASE64`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, and `APPLE_APP_PASSWORD`.
