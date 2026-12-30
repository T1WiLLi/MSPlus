# MSPlus

MSPlus switches the input of external monitors between computers over DDC/CI. Use the desktop window, the system tray or menu bar, global shortcuts, or a learned USB switch.

## Install and open

Download the package for your computer from [Releases](https://github.com/T1WiLLi/MSPlus/releases).

- **Windows x64** — put `MSPlus-windows-x64.exe` where you want to keep it and open it. The executable is portable.
- **macOS 11 or later** — open `MSPlus-macos-universal.dmg` and drag MSPlus into Applications. The universal build supports Intel and Apple Silicon. macOS can block downloaded builds that lack Developer ID signing and notarization.

Open **Settings** to select the inputs and identify this computer. Common values are 15 and 16 for DisplayPort, 17 and 18 for HDMI, and 27 for USB-C. Set the values your monitor reports, since they can vary by model and connection. The **Re-detect inputs** button rebuilds the visible monitors’ mappings.

Click a monitor to switch it individually. Click a computer to switch all reachable monitors. Windows uses **Ctrl + Left Alt + 1/2** and macOS uses **Control + Option + 1/2**. Closing the window sends MSPlus to the tray or menu bar when available. Choose **Exit** there to quit.

To follow a USB switch, open **Settings**, choose **Learn USB switch**, and press its physical button once the app prompts you. Repeat on both computers and set **This computer is** on each. Start at login is optional.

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

[Build and release](.github/workflows/build-release.yml) builds a portable Windows executable and a universal macOS disk image. Pull requests and pushes to `main` provide both packages as Actions artifacts.

For a release, update the version in `Cargo.toml` and regenerate `Cargo.lock`. Once that commit is on `main`, push a matching tag such as `v0.2.0`. After both builds pass, Actions attaches the packages to a **draft GitHub release**. Review the draft and publish it from GitHub.

Windows builds currently ship without Authenticode signing. macOS builds use ad-hoc signing by default. To enable Developer ID signing and notarization for tagged builds, configure the repository secrets `APPLE_CERTIFICATE_BASE64`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, and `APPLE_APP_PASSWORD`.
