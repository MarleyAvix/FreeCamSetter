// Intègre l'icône et les informations de version dans FreeCamSetter.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "FreeCamSetter")
        .set("FileDescription", "FreeCamSetter - réglages de webcam")
        .set("LegalCopyright", "Marley Avix - open source");
    // Compilation croisée depuis Linux avec MinGW
    if cfg!(unix) {
        res.set_toolkit_path("/usr/bin")
            .set_windres_path("x86_64-w64-mingw32-windres")
            .set_ar_path("x86_64-w64-mingw32-ar");
    }
    if let Err(e) = res.compile() {
        println!("cargo:warning=icône non intégrée : {e}");
    }
}
