//! Icône près de l'horloge (`--tray`), écrite en Win32 pur pour rester légère :
//! pas d'interface graphique ni d'OpenGL chargés, aucune vérification en boucle.
//!
//! - réapplique le profil actif au démarrage ;
//! - le réapplique quand une caméra est branchée (WM_DEVICECHANGE) ;
//! - le réapplique quand une appli commence à utiliser la caméra : Windows le
//!   note dans le registre (CapabilityAccessManager), on est prévenu par
//!   RegNotifyChangeKeyValue, sans rien vérifier en boucle ;
//! - menu : changer de profil, réappliquer, démarrage auto, ouvrir l'appli.

use crate::{autostart, camera, profiles::Store};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, INFINITE, OpenMutexW,
    SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const WM_TRAY: u32 = WM_APP + 1;
const WM_CAMERA_USED: u32 = WM_APP + 2;
const TIMER_APPLY: usize = 1;

const ID_REAPPLY: usize = 1;
const ID_AUTOSTART: usize = 2;
const ID_OPEN: usize = 3;
const ID_QUIT: usize = 4;
const ID_PROFILE_BASE: usize = 100;

static mut TASKBAR_CREATED: u32 = 0;
static mut LAST_APPLY: Option<Instant> = None;
static mut MENU_PROFILES: Vec<(String, String)> = Vec::new(); // (chemin caméra, profil)

/// Applique le profil actif de chaque caméra branchée. Renvoie un petit journal.
pub fn apply_active() -> String {
    let store = Store::load();
    let mut log = String::new();
    for dev in camera::list_devices().unwrap_or_default() {
        let Some(dp) = store.devices.get(&dev.path) else {
            continue;
        };
        let Some(name) = &dp.active else { continue };
        let Some(settings) = dp.profiles.get(name) else {
            continue;
        };
        match camera::Camera::open(&dev) {
            Ok(cam) => {
                let errs = camera::apply_settings(&cam, &cam.discover(), settings);
                log += &format!(
                    "{} : profil « {} » appliqué ({} erreur(s))\n",
                    dev.name, name, errs
                );
            }
            Err(e) => log += &format!("{} : ouverture impossible ({e})\n", dev.name),
        }
    }
    unsafe { LAST_APPLY = Some(Instant::now()) };
    log
}

/// Vrai si la fenêtre de réglages est ouverte : on la laisse gérer la caméra.
fn gui_is_open() -> bool {
    unsafe {
        match OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("Local\\FreeCamSetterGui"),
        ) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// Marque la fenêtre de réglages comme ouverte (à garder tant qu'elle vit).
pub fn mark_gui_open() -> Option<windows::Win32::Foundation::HANDLE> {
    unsafe { CreateMutexW(None, false, w!("Local\\FreeCamSetterGui")).ok() }
}

fn trim_memory() {
    // Rend au système la mémoire inutilisée : l'icône reste à ~1-2 Mo.
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

pub fn run() {
    unsafe {
        // Une seule icône à la fois
        let _mutex = CreateMutexW(None, true, w!("Local\\FreeCamSetterTray"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("FreeCamSetterTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        TASKBAR_CREATED = RegisterWindowMessageW(w!("TaskbarCreated"));
        // Fenêtre cachée (jamais affichée) qui reçoit les messages de l'icône
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("FreeCamSetter"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };

        add_icon(hwnd);
        let _ = apply_active();
        watch_camera_usage(hwnd);
        trim_memory();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        remove_icon(hwnd);
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let size = GetSystemMetrics(SM_CXSMICON);
        // Icône intégrée au .exe (ressource n°1), sinon icône Windows par défaut
        nid.hIcon = LoadImageW(
            Some(hinst.into()),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
    }
    let tip = tooltip();
    let wide: Vec<u16> = tip.encode_utf16().take(nid.szTip.len() - 1).collect();
    nid.szTip[..wide.len()].copy_from_slice(&wide);
    nid
}

fn tooltip() -> String {
    let store = Store::load();
    let actives: Vec<String> = store
        .devices
        .values()
        .filter_map(|d| d.active.clone())
        .collect();
    if actives.is_empty() {
        "FreeCamSetter".into()
    } else {
        format!("FreeCamSetter · {}", actives.join(", "))
    }
}

fn add_icon(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &icon_data(hwnd));
    }
}
fn refresh_icon(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &icon_data(hwnd));
    }
}
fn remove_icon(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
    }
}

/// Thread qui dort jusqu'à ce que Windows note un usage de la caméra.
fn watch_camera_usage(hwnd: HWND) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        let path = w!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam"
        );
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_NOTIFY, &mut key).is_err() {
            return;
        }
        let Ok(event) = CreateEventW(None, false, false, PCWSTR::null()) else {
            return;
        };
        loop {
            let r = RegNotifyChangeKeyValue(
                key,
                true,
                REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                Some(event),
                true,
            );
            if r.is_err() {
                return;
            }
            WaitForSingleObject(event, INFINITE);
            let _ = PostMessageW(
                Some(HWND(hwnd_raw as *mut _)),
                WM_CAMERA_USED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

fn schedule_apply(hwnd: HWND, delay_ms: u32) {
    unsafe {
        SetTimer(Some(hwnd), TIMER_APPLY, delay_ms, None);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                let ev = (lp.0 & 0xffff) as u32;
                if ev == WM_LBUTTONDBLCLK {
                    open_app();
                } else if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                    show_menu(hwnd);
                }
                LRESULT(0)
            }
            WM_CAMERA_USED => {
                // Une appli vient d'ouvrir (ou de fermer) la caméra : on laisse le
                // flux démarrer puis on réapplique. On ignore nos propres échos.
                let recent = LAST_APPLY
                    .map(|t| t.elapsed() < Duration::from_secs(4))
                    .unwrap_or(false);
                if !recent {
                    schedule_apply(hwnd, 1500);
                }
                LRESULT(0)
            }
            WM_DEVICECHANGE => {
                // Caméra branchée / débranchée : on attend qu'elle soit prête.
                if wp.0 as u32 == 0x0007 {
                    // DBT_DEVNODES_CHANGED
                    schedule_apply(hwnd, 2500);
                }
                LRESULT(1)
            }
            WM_TIMER if wp.0 == TIMER_APPLY => {
                let _ = KillTimer(Some(hwnd), TIMER_APPLY);
                if !gui_is_open() {
                    let _ = apply_active();
                }
                trim_memory();
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ if msg == TASKBAR_CREATED && msg != 0 => {
                // L'Explorateur a redémarré : on remet l'icône.
                add_icon(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn open_app() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |flags: MENU_ITEM_FLAGS, id: usize, text: &str| {
            let t = HSTRING::from(text);
            let _ = AppendMenuW(menu, flags, id, PCWSTR(t.as_ptr()));
        };

        let store = Store::load();
        let devices = camera::list_devices().unwrap_or_default();
        let profiles = &mut *std::ptr::addr_of_mut!(MENU_PROFILES);
        profiles.clear();
        for dev in &devices {
            let Some(dp) = store.devices.get(&dev.path) else {
                continue;
            };
            if dp.profiles.is_empty() {
                continue;
            }
            add(MF_STRING | MF_GRAYED, 0, &dev.name);
            for name in dp.profiles.keys() {
                let checked = if dp.active.as_deref() == Some(name.as_str()) {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                add(
                    MF_STRING | checked,
                    ID_PROFILE_BASE + profiles.len(),
                    &format!("    {name}"),
                );
                profiles.push((dev.path.clone(), name.clone()));
            }
            add(MF_SEPARATOR, 0, "");
        }
        if profiles.is_empty() {
            add(MF_STRING | MF_GRAYED, 0, "Aucun profil enregistré");
            add(MF_SEPARATOR, 0, "");
        }
        add(MF_STRING, ID_REAPPLY, "Réappliquer maintenant");
        let auto = if autostart::is_enabled() {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        add(MF_STRING | auto, ID_AUTOSTART, "Démarrer avec Windows");
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, ID_OPEN, "Ouvrir FreeCamSetter");
        add(MF_STRING, ID_QUIT, "Quitter");
        let _ = SetMenuDefaultItem(menu, ID_OPEN as u32, 0);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
        .0 as usize;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        match cmd {
            0 => {}
            ID_REAPPLY => {
                let _ = apply_active();
            }
            ID_AUTOSTART => {
                let _ = autostart::set_enabled(!autostart::is_enabled());
            }
            ID_OPEN => open_app(),
            ID_QUIT => {
                let _ = DestroyWindow(hwnd);
            }
            id if id >= ID_PROFILE_BASE => {
                if let Some((path, name)) = profiles.get(id - ID_PROFILE_BASE).cloned() {
                    let mut store = Store::load();
                    if let Some(dp) = store.devices.get_mut(&path) {
                        dp.active = Some(name);
                        let _ = store.save();
                    }
                    let _ = apply_active();
                    refresh_icon(hwnd);
                }
            }
            _ => {}
        }
        trim_memory();
    }
}
