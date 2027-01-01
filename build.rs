//! Bäddar in programikonen i .exe-filen på Windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon-app.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon-app.ico");
        res.set("ProductName", "Easy Photo Organizer");
        res.set("FileDescription", "Easy Photo Organizer");
        res.compile().expect("kunde inte bädda in Windows-ikonen");
    }
}
