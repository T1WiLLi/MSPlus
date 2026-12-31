fn main() {
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("MonitorSwitcher.ico")
        .compile()
        .expect("embed the MSPlus icon");
    println!("cargo:rerun-if-changed=MonitorSwitcher.ico");
}
