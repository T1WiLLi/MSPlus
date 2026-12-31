#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod ddc;
mod desktop;
mod model;
mod photos;
mod platform;
mod scene;
mod ui;
mod usb;

use eframe::egui;
use fs2::FileExt;
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
};

#[derive(Default)]
struct Options {
    dry_run: bool,
    minimized: bool,
    legacy: Option<PathBuf>,
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("MSPlus: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut options = Options::default();
    let mut arguments = env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--dry-run") => options.dry_run = true,
            Some("--minimized") => options.minimized = true,
            Some("--import-legacy") => {
                options.legacy = Some(
                    arguments
                        .next()
                        .ok_or("--import-legacy requires a JSON file path")?
                        .into(),
                )
            }
            Some("--version" | "-V") => {
                println!("MSPlus {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!(
                    "MSPlus [--dry-run] [--minimized] [--import-legacy <MonitorSwitcher.json>]"
                );
                return Ok(());
            }
            _ => return Err(format!("Unknown argument: {}", argument.to_string_lossy())),
        }
    }
    if options.legacy.is_none() && cfg!(windows) {
        options.legacy = [
            env::current_dir().ok(),
            env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(ToOwned::to_owned)),
        ]
        .into_iter()
        .flatten()
        .map(|folder| folder.join("MonitorSwitcher.json"))
        .find(|path| path.is_file());
    }

    let root = config::directory(false)?;
    fs::create_dir_all(&root).map_err(|err| err.to_string())?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(root.join("instance.lock"))
        .map_err(|err| err.to_string())?;
    let activate = root.join("show-window");
    if let Err(err) = FileExt::try_lock_exclusive(&lock) {
        if err.kind() == io::ErrorKind::WouldBlock || err.raw_os_error() == Some(33) {
            return fs::write(activate, b"open").map_err(|err| err.to_string());
        }
        return Err(err.to_string());
    }
    let _ = fs::remove_file(&activate);
    let data = config::directory(options.dry_run)?;
    fs::create_dir_all(&data).map_err(|err| err.to_string())?;
    let settings = data.join("settings.json");
    let (mut settings_data, warning) =
        match config::Settings::load(&settings, options.legacy.as_deref()) {
            Ok(loaded) => (loaded, None),
            Err(err) if settings.is_file() => {
                let mut backup = tempfile::Builder::new()
                    .prefix("settings-invalid-")
                    .suffix(".json")
                    .tempfile_in(&data)
                    .map_err(|err| err.to_string())?;
                let mut source = fs::File::open(&settings).map_err(|err| err.to_string())?;
                io::copy(&mut source, &mut backup).map_err(|err| err.to_string())?;
                backup.flush().map_err(|err| err.to_string())?;
                let (_, path) = backup.keep().map_err(|err| err.to_string())?;
                (
                    config::Settings::default(),
                    Some(format!(
                        "Could not read settings ({err}). Backup: {}",
                        path.display()
                    )),
                )
            }
            Err(err) => (
                config::Settings::default(),
                Some(format!("Could not import settings: {err}")),
            ),
        };
    let host = platform::host_name();
    if settings_data.devices.is_empty() {
        settings_data.upgrade(&host, platform::suggested_legacy());
    } else {
        settings_data.upgrade(&host, model::Computer::Pc);
    }
    let icon = icon_data();
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1030.0, 750.0])
            .with_min_inner_size([570.0, 440.0])
            .with_decorations(false)
            .with_icon(icon.clone()),
        centered: true,
        ..Default::default()
    };
    let title = if options.dry_run {
        "Monitor Input Switcher (dry run)"
    } else {
        "Monitor Input Switcher"
    };
    eframe::run_native(
        title,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                options,
                icon,
                activate,
                settings,
                settings_data,
                warning,
            )))
        }),
    )
    .map_err(|err| err.to_string())
}

fn icon_data() -> egui::IconData {
    let decoded = image::load_from_memory_with_format(
        include_bytes!("../MonitorSwitcher.ico"),
        image::ImageFormat::Ico,
    )
    .expect("the embedded MonitorSwitcher icon must be valid");
    let icon = decoded
        .resize_exact(48, 48, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    }
}
