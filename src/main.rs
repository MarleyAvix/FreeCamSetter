#![windows_subsystem = "windows"]

mod autostart;
mod camera;
mod capture;
mod catalog;
mod gui;
mod profiles;
mod theme;
mod tray;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--tray") {
        // Icône près de l'horloge, sans interface graphique.
        tray::run();
    } else if args.iter().any(|a| a == "--apply") {
        // Application ponctuelle des profils, puis fermeture.
        let log = tray::apply_active();
        let _ = std::fs::create_dir_all(profiles::dir());
        let _ = std::fs::write(profiles::dir().join("dernier-demarrage.log"), log);
    } else {
        gui::run();
    }
}
