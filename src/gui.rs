use crate::autostart;
use crate::camera::{self, Camera, Control, DeviceInfo};
use crate::capture::{Capture, Format, Frame};
use crate::catalog::{Kind, Tab};
use crate::profiles::{Saved, Settings, Store};
use crate::theme::{self, *};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, ImageData, Layout, Order, Rect,
    Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use std::time::Instant;
use windows::Win32::Foundation::HWND;

const PANEL_WIDTH: f32 = 380.0;

pub fn run() {
    let _gui_marker = crate::tray::mark_gui_open();
    // L'icône près de l'horloge démarre avec l'appli (une seule instance).
    autostart::start_tray_now();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FreeCamSetter")
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([980.0, 620.0])
            .with_icon(window_icon()),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "FreeCamSetter",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(App::new(cc.egui_ctx.clone())))
        }),
    );
}

fn window_icon() -> egui::IconData {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon.png")));
    let Ok(mut reader) = decoder.read_info() else {
        return egui::IconData::default();
    };
    let mut buf = vec![0; reader.output_buffer_size()];
    match reader.next_frame(&mut buf) {
        Ok(info) => egui::IconData {
            rgba: buf[..info.buffer_size()].to_vec(),
            width: info.width,
            height: info.height,
        },
        Err(_) => egui::IconData::default(),
    }
}

struct App {
    ctx: egui::Context,
    devices: Vec<DeviceInfo>,
    selected: usize,
    camera: Option<Camera>,
    controls: Vec<Control>,
    capture: Option<Capture>,
    live_tex: Option<TextureHandle>,
    last_frame: Option<Frame>,
    /// Format à reprendre après une pause (fenêtre réduite).
    paused_format: Option<Option<(u32, u32, f32)>>,
    before_tex: Option<TextureHandle>,
    want_before: bool,
    frames_seen: u32,
    baseline: Settings,
    tab: Tab,
    compare: bool,
    grid: bool,
    mirror: bool,
    split: f32,
    dragging_split: bool,
    store: Store,
    autostart: bool,
    new_profile: Option<String>,
    toast: Option<(String, Instant)>,
    message: Option<String>,
}

impl App {
    fn new(ctx: egui::Context) -> Self {
        let mut app = Self {
            ctx,
            devices: Vec::new(),
            selected: 0,
            camera: None,
            controls: Vec::new(),
            capture: None,
            live_tex: None,
            last_frame: None,
            paused_format: None,
            before_tex: None,
            want_before: true,
            frames_seen: 0,
            baseline: Settings::new(),
            tab: Tab::Image,
            compare: true,
            grid: false,
            mirror: false,
            split: 0.5,
            dragging_split: false,
            store: Store::load(),
            autostart: {
                autostart::migrate();
                autostart::is_enabled()
            },
            new_profile: None,
            toast: None,
            message: None,
        };
        app.refresh_devices();
        app
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn refresh_devices(&mut self) {
        let previous = self.devices.get(self.selected).map(|d| d.path.clone());
        self.devices = camera::list_devices().unwrap_or_default();
        let wanted = previous.or_else(|| self.store.last_device.clone());
        self.selected = wanted
            .and_then(|p| self.devices.iter().position(|d| d.path == p))
            .or_else(|| {
                self.devices
                    .iter()
                    .position(|d| d.short_id() != "virtuelle")
            })
            .unwrap_or(0);
        self.open_selected();
    }

    fn open_selected(&mut self) {
        self.capture = None;
        self.camera = None;
        self.controls.clear();
        self.live_tex = None;
        self.before_tex = None;
        self.last_frame = None;
        self.message = None;
        let Some(info) = self.devices.get(self.selected).cloned() else {
            self.message = Some(
                "Aucune caméra détectée. Branche une webcam puis clique sur « Actualiser ».".into(),
            );
            return;
        };
        match Camera::open(&info) {
            Ok(cam) => {
                self.controls = cam.discover();
                self.camera = Some(cam);
            }
            Err(e) => self.message = Some(format!("Impossible d'ouvrir la caméra : {e}")),
        }
        self.baseline = self.snapshot();
        self.want_before = true;
        self.start_capture(None);
    }

    fn start_capture(&mut self, wanted: Option<(u32, u32, f32)>) {
        self.capture = None;
        let Some(info) = self.devices.get(self.selected) else {
            return;
        };
        if info.path.starts_with("name:") {
            self.message = Some("Aperçu indisponible pour cette caméra virtuelle.".into());
            return;
        }
        self.frames_seen = 0;
        let ctx = self.ctx.clone();
        self.capture = Some(Capture::start(info.path.clone(), wanted, move || {
            ctx.request_repaint()
        }));
    }

    fn reread(&mut self) {
        if let Some(cam) = &self.camera {
            for c in &mut self.controls {
                if let Some((v, f)) = cam.get(c.source, c.id) {
                    c.value = v;
                    c.auto = f & camera::FLAG_AUTO != 0;
                }
            }
        }
    }

    fn snapshot(&self) -> Settings {
        self.controls
            .iter()
            .map(|c| {
                (
                    c.key(),
                    Saved {
                        value: c.value,
                        auto: c.auto,
                    },
                )
            })
            .collect()
    }

    fn apply(&mut self, settings: &Settings) -> usize {
        let errs = match &self.camera {
            Some(cam) => camera::apply_settings(cam, &self.controls, settings),
            None => 0,
        };
        self.reread();
        errs
    }

    /// Vrai si les réglages affichés diffèrent du profil actif (ou de l'état « Avant »).
    fn is_dirty(&self) -> bool {
        let reference = self
            .device()
            .and_then(|d| {
                let p = self.store.devices.get(&d.path)?;
                p.profiles.get(p.active.as_ref()?).cloned()
            })
            .unwrap_or_else(|| self.baseline.clone());
        self.controls.iter().any(|c| match reference.get(&c.key()) {
            Some(s) => s.auto != c.auto || (!c.auto && s.value != c.value),
            None => false,
        })
    }

    fn device(&self) -> Option<DeviceInfo> {
        self.devices.get(self.selected).cloned()
    }

    fn active_profile(&self) -> Option<String> {
        let d = self.device()?;
        self.store.devices.get(&d.path)?.active.clone()
    }

    fn profile_names(&self) -> Vec<String> {
        self.device()
            .and_then(|d| {
                self.store
                    .devices
                    .get(&d.path)
                    .map(|p| p.profiles.keys().cloned().collect())
            })
            .unwrap_or_default()
    }

    fn save_into(&mut self, name: &str) {
        let Some(d) = self.device() else { return };
        let snap = self.snapshot();
        let dp = self.store.device_mut(&d.path, &d.name);
        dp.profiles.insert(name.to_string(), snap.clone());
        dp.active = Some(name.to_string());
        match self.store.save() {
            Ok(()) => {
                self.baseline = snap;
                self.want_before = true;
                self.toast(format!("Enregistré dans « {name} »"));
            }
            Err(e) => self.toast(format!("Erreur d'enregistrement : {e}")),
        }
    }

    fn use_profile(&mut self, name: &str) {
        let Some(d) = self.device() else { return };
        let Some(settings) = self
            .store
            .devices
            .get(&d.path)
            .and_then(|p| p.profiles.get(name))
            .cloned()
        else {
            return;
        };
        let errs = self.apply(&settings);
        self.store.device_mut(&d.path, &d.name).active = Some(name.to_string());
        let _ = self.store.save();
        self.toast(if errs == 0 {
            format!("Profil « {name} » appliqué")
        } else {
            format!("Profil « {name} » appliqué ({errs} réglage(s) refusé(s))")
        });
    }

    fn delete_profile(&mut self, name: &str) {
        let Some(d) = self.device() else { return };
        let dp = self.store.device_mut(&d.path, &d.name);
        dp.profiles.remove(name);
        if dp.active.as_deref() == Some(name) {
            dp.active = None;
        }
        let _ = self.store.save();
        self.toast(format!("Profil « {name} » supprimé"));
    }

    fn take_photo(&mut self) {
        let Some(f) = &self.last_frame else {
            self.toast("Pas d'image à enregistrer");
            return;
        };
        let res = (|| -> Result<std::path::PathBuf, String> {
            let base = std::env::var_os("USERPROFILE").ok_or("profil introuvable")?;
            let dir = std::path::PathBuf::from(base)
                .join("Pictures")
                .join("FreeCamSetter");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let name = format!(
                "FreeCamSetter_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.png",
                t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
            );
            let path = dir.join(name);
            let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            let [fw, fh] = f.size;
            let rgba: Vec<u8> = f
                .pixels
                .iter()
                .flat_map(|c| [c.r(), c.g(), c.b(), 255])
                .collect();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), fw as u32, fh as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().map_err(|e| e.to_string())?;
            w.write_image_data(&rgba).map_err(|e| e.to_string())?;
            Ok(path)
        })();
        match res {
            Ok(_) => self.toast("Photo enregistrée dans Images\\FreeCamSetter"),
            Err(e) => self.toast(format!("Photo impossible : {e}")),
        }
    }

    fn pump_frames(&mut self) {
        let Some(cap) = &self.capture else { return };
        let frame = cap.take_frame();
        if let Some(f) = frame {
            self.frames_seen += 1;
            // Certaines webcams reprennent leurs réglages par défaut quand le flux
            // démarre : on réapplique ceux affichés une fois le flux lancé.
            if self.frames_seen == 5 {
                let current = self.snapshot();
                self.apply(&current);
            }
            // On attend que l'exposition auto se stabilise avant de figer l'image « Avant ».
            if self.want_before && self.frames_seen >= 20 {
                self.before_tex = Some(self.ctx.load_texture(
                    "before",
                    ImageData::Color(f.clone()),
                    TextureOptions::LINEAR,
                ));
                self.want_before = false;
            }
            match &mut self.live_tex {
                Some(t) => t.set(ImageData::Color(f.clone()), TextureOptions::LINEAR),
                None => {
                    self.live_tex = Some(self.ctx.load_texture(
                        "live",
                        ImageData::Color(f.clone()),
                        TextureOptions::LINEAR,
                    ))
                }
            }
            self.last_frame = Some(f);
        }
    }

    // ------------------------------------------------------------------ aperçu

    fn preview(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let resp = ui.allocate_rect(full, Sense::click_and_drag());
        let painter = ui.painter_at(full);

        let Some(live) = &self.live_tex else {
            let msg = self
                .capture
                .as_ref()
                .and_then(|c| c.error())
                .or_else(|| self.message.clone())
                .unwrap_or_else(|| "Démarrage de la caméra…".into());
            painter.text(
                full.center(),
                Align2::CENTER_CENTER,
                msg,
                regular(16.0),
                TEXT_DIM,
            );
            return;
        };

        // Image ajustée au cadre, sans déformation
        let [w, h] = live.size();
        let aspect = w as f32 / h.max(1) as f32;
        let mut size = full.size();
        if size.x / size.y > aspect {
            size.x = size.y * aspect;
        } else {
            size.y = size.x / aspect;
        }
        let img = Rect::from_center_size(full.center(), size);
        let (u0, u1) = if self.mirror { (1.0, 0.0) } else { (0.0, 1.0) };
        let lerp_u = |t: f32| u0 + (u1 - u0) * t;

        let compare = self.compare && self.before_tex.is_some();
        let sx = img.left() + self.split * img.width();
        if compare {
            let before = self.before_tex.as_ref().unwrap();
            let left = Rect::from_min_max(img.min, pos2(sx, img.max.y));
            let right = Rect::from_min_max(pos2(sx, img.min.y), img.max);
            painter.image(
                before.id(),
                left,
                Rect::from_min_max(pos2(lerp_u(0.0), 0.0), pos2(lerp_u(self.split), 1.0)),
                Color32::WHITE,
            );
            painter.image(
                live.id(),
                right,
                Rect::from_min_max(pos2(lerp_u(self.split), 0.0), pos2(lerp_u(1.0), 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.image(
                live.id(),
                img,
                Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0)),
                Color32::WHITE,
            );
        }

        if self.grid {
            let st = Stroke::new(1.0_f32, Color32::from_white_alpha(70));
            for i in 1..3 {
                let x = img.left() + img.width() * i as f32 / 3.0;
                let y = img.top() + img.height() * i as f32 / 3.0;
                painter.line_segment([pos2(x, img.top()), pos2(x, img.bottom())], st);
                painter.line_segment([pos2(img.left(), y), pos2(img.right(), y)], st);
            }
        }

        if compare {
            painter.line_segment(
                [pos2(sx, full.top()), pos2(sx, full.bottom())],
                Stroke::new(2.0_f32, Color32::WHITE),
            );
            let y = full.top() + 140.0;
            let tag = |text: &str, right_of_line: bool, fill: Color32, fg: Color32| {
                let g = painter.layout_no_wrap(text.to_string(), regular(15.0), fg);
                let sz = g.size() + vec2(20.0, 12.0);
                let min = if right_of_line {
                    pos2(sx + 4.0, y)
                } else {
                    pos2(sx - 4.0 - sz.x, y)
                };
                let r = Rect::from_min_size(min, sz);
                painter.rect_filled(r, CornerRadius::same(7), fill);
                painter.galley(r.min + vec2(10.0, 6.0), g, fg);
            };
            tag("Avant", false, SURFACE, TEXT);
            tag("Après", true, ACCENT, ON_ACCENT);

            // Glisser la ligne de séparation
            let near = resp
                .hover_pos()
                .map(|p| (p.x - sx).abs() < 14.0)
                .unwrap_or(false);
            if near || self.dragging_split {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if resp.drag_started() && near {
                self.dragging_split = true;
            }
            if self.dragging_split {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.split = ((p.x - img.left()) / img.width()).clamp(0.0, 1.0);
                }
                if resp.drag_stopped() || !resp.dragged() {
                    self.dragging_split = resp.dragged();
                }
            }
        }

        self.overlays(ui, full);
    }

    fn overlays(&mut self, ui: &mut Ui, full: Rect) {
        let ctx = ui.ctx().clone();

        // Barre du haut : logo, caméra, format
        egui::Area::new(Id::new("top-left"))
            .order(Order::Foreground)
            .fixed_pos(full.min + vec2(24.0, 24.0))
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    floating().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            theme::logo(ui);
                            ui.label(egui::RichText::new("FreeCamSetter").font(semibold(17.0)));
                            ui.add_space(4.0);
                            let (r, _) = ui.allocate_exact_size(vec2(1.0, 24.0), Sense::hover());
                            ui.painter().rect_filled(r, 0.0, BORDER);
                            ui.add_space(4.0);
                            self.device_picker(ui);
                        });
                    });
                    ui.add_space(12.0);
                    if self.capture.as_ref().and_then(|c| c.current()).is_some() {
                        floating().show(ui, |ui| self.format_picker(ui));
                    }
                });
            });

        // Séparation (en haut à droite)
        if self.compare && self.before_tex.is_some() {
            egui::Area::new(Id::new("top-right"))
                .order(Order::Foreground)
                .fixed_pos(full.right_top() + vec2(-24.0, 24.0))
                .pivot(Align2::RIGHT_TOP)
                .show(&ctx, |ui| {
                    floating().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Séparation").color(TEXT_DIM));
                            ui.add_space(8.0);
                            ui.allocate_ui(vec2(220.0, 22.0), |ui| {
                                let mut v = (self.split * 1000.0) as i32;
                                if theme::slider(ui, &mut v, 0, 1000, 1, 500, true) {
                                    self.split = v as f32 / 1000.0;
                                }
                            });
                        });
                    });
                });
        }

        // Outils (en bas à gauche)
        egui::Area::new(Id::new("bottom-left"))
            .order(Order::Foreground)
            .fixed_pos(full.left_bottom() + vec2(24.0, -24.0))
            .pivot(Align2::LEFT_BOTTOM)
            .show(&ctx, |ui| {
                floating()
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if pill(ui, "Avant / après", self.compare, true, regular(16.0))
                                .on_hover_text("Comparer avec l'état au dernier enregistrement")
                                .clicked()
                            {
                                self.compare = !self.compare;
                            }
                            if pill(ui, "Grille", self.grid, false, regular(16.0)).clicked() {
                                self.grid = !self.grid;
                            }
                            if pill(ui, "Miroir", self.mirror, false, regular(16.0)).clicked() {
                                self.mirror = !self.mirror;
                            }
                            if theme::camera_button(ui).clicked() {
                                self.take_photo();
                            }
                        });
                    });
            });

        // Statistiques (en bas à droite)
        if let Some(cap) = &self.capture {
            let (fps, ms) = cap.stats();
            if fps > 0.0 {
                let txt = format!(
                    "{} ips · {:.0} ms",
                    format!("{:.2}", fps).replace('.', ","),
                    ms
                );
                egui::Area::new(Id::new("bottom-right"))
                    .order(Order::Foreground)
                    .fixed_pos(full.right_bottom() + vec2(-24.0, -24.0))
                    .pivot(Align2::RIGHT_BOTTOM)
                    .interactable(false)
                    .show(&ctx, |ui| {
                        floating()
                            .inner_margin(egui::Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(txt).font(mono(15.0)).color(TEXT_DIM));
                            });
                    });
            }
        }

        // Notification
        if let Some((msg, at)) = &self.toast {
            let age = at.elapsed().as_secs_f32();
            if age > 2.6 {
                self.toast = None;
            } else {
                let alpha = (1.0 - ((age - 2.2) / 0.4).max(0.0)).clamp(0.0, 1.0);
                let msg = msg.clone();
                egui::Area::new(Id::new("toast"))
                    .order(Order::Tooltip)
                    .fixed_pos(full.center_bottom() + vec2(0.0, -96.0))
                    .pivot(Align2::CENTER_BOTTOM)
                    .interactable(false)
                    .show(&ctx, |ui| {
                        ui.set_opacity(alpha);
                        floating().fill(SURFACE_HI).show(ui, |ui| ui.label(msg));
                    });
                ctx.request_repaint();
            }
        }
    }

    fn device_picker(&mut self, ui: &mut Ui) {
        let (name, sub) = match self.device() {
            Some(d) => (d.name.clone(), d.short_id()),
            None => ("Aucune caméra".into(), String::new()),
        };
        let resp = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(egui::RichText::new(&name).font(regular(16.0)));
                if !sub.is_empty() {
                    ui.label(egui::RichText::new(&sub).font(mono(14.0)).color(TEXT_DIM));
                }
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
                theme::chevron(ui, r.center(), TEXT_DIM);
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let id = Id::new("device-menu");
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let mut pick = None;
        let mut refresh = false;
        egui::popup_below_widget(
            ui,
            id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(300.0);
                for (i, d) in self.devices.iter().enumerate() {
                    let label = format!("{}   {}", d.name, d.short_id());
                    if ui.selectable_label(i == self.selected, label).clicked() {
                        pick = Some(i);
                    }
                }
                ui.separator();
                if ui.selectable_label(false, "Actualiser la liste").clicked() {
                    refresh = true;
                }
            },
        );
        if let Some(i) = pick
            && i != self.selected
        {
            self.selected = i;
            self.store.last_device = self.devices.get(i).map(|d| d.path.clone());
            let _ = self.store.save();
            self.open_selected();
        }
        if refresh {
            self.refresh_devices();
        }
    }

    fn format_picker(&mut self, ui: &mut Ui) {
        let Some(cap) = &self.capture else { return };
        let Some(cur) = cap.current() else { return };
        let formats = cap.formats();
        let resp = ui
            .label(egui::RichText::new(cur.label()).font(mono(15.0)))
            .interact(Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Changer la résolution de l'aperçu");
        let id = Id::new("format-menu");
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let mut pick: Option<Format> = None;
        egui::popup_below_widget(
            ui,
            id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(260.0);
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for f in &formats {
                            let text = egui::RichText::new(format!("{}   {}", f.label(), f.codec))
                                .font(mono(14.0));
                            if ui.selectable_label(*f == cur, text).clicked() {
                                pick = Some(f.clone());
                            }
                        }
                    });
            },
        );
        if let Some(f) = pick {
            self.want_before = self.before_tex.is_none();
            self.live_tex = None;
            self.start_capture(Some((f.width, f.height, f.fps)));
        }
    }

    // --------------------------------------------------------------- panneau

    fn panel(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let bw = (w - 12.0) / 2.0;
            let has_cam = self.camera.is_some();
            if big_button(ui, "Réinitialiser", BtnStyle::Outline, bw, has_cam)
                .on_hover_text("Revenir à l'état « Avant »")
                .clicked()
            {
                let base = self.baseline.clone();
                self.apply(&base);
                self.toast("Réglages réinitialisés");
            }
            let dirty = has_cam && self.is_dirty();
            let resp = big_button(ui, "Enregistrer", BtnStyle::Accent, bw, has_cam);
            if dirty {
                // Pastille « modifications non enregistrées »
                let r = resp.rect;
                ui.painter()
                    .circle_filled(pos2(r.right() - 14.0, r.top() + 14.0), 4.0, ON_ACCENT);
            }
            let resp = if dirty {
                resp.on_hover_text("Modifications non enregistrées (Ctrl+S)")
            } else {
                resp
            };
            if resp.clicked()
                || (has_cam
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)))
            {
                let name = self
                    .active_profile()
                    .unwrap_or_else(|| "Mon réglage".into());
                self.save_into(&name);
            }
        });
        ui.add_space(20.0);
        self.tabs(ui);
        ui.add_space(8.0);

        egui::TopBottomPanel::bottom("profiles")
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 16,
                bottom: 0,
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| self.profiles(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(12.0);
                        self.controls_ui(ui);
                        if self.tab == Tab::Avance {
                            self.system_ui(ui);
                        }
                        ui.add_space(12.0);
                    });
            });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), SUNKEN);
        let inner = rect.shrink(5.0);
        let tw = inner.width() / 3.0;
        for (i, t) in Tab::ALL.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(inner.left() + tw * i as f32, inner.top()),
                vec2(tw, inner.height()),
            );
            let resp = ui
                .interact(r, Id::new(("tab", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                self.tab = *t;
            }
            let on = self.tab == *t;
            if on {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(9), SURFACE_HI);
            }
            let col = if on || resp.hovered() { TEXT } else { TEXT_DIM };
            let font = if on { semibold(16.0) } else { regular(16.0) };
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, t.title(), font, col);
        }
    }

    fn controls_ui(&mut self, ui: &mut Ui) {
        if self.camera.is_none() {
            return;
        }
        let idx: Vec<usize> = (0..self.controls.len())
            .filter(|&i| self.controls[i].tab == self.tab)
            .collect();
        if idx.is_empty() && self.tab != Tab::Avance {
            ui.label(
                egui::RichText::new("Cette caméra ne propose aucun réglage dans cet onglet.")
                    .color(TEXT_DIM),
            );
            return;
        }
        let mut sections: Vec<&'static str> = Vec::new();
        for &i in &idx {
            if !sections.contains(&self.controls[i].section) {
                sections.push(self.controls[i].section);
            }
        }
        let mut errors: Vec<String> = Vec::new();
        let mut reread = false;
        let cam = self.camera.as_ref().unwrap();

        for (si, sec) in sections.iter().enumerate() {
            if si > 0 {
                ui.add_space(14.0);
            }
            let in_sec: Vec<usize> = idx
                .iter()
                .copied()
                .filter(|&i| self.controls[i].section == *sec)
                .collect();
            // En-tête + interrupteurs « auto » de la section
            ui.horizontal(|ui| {
                theme::section_title(ui, sec);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for &i in in_sec.iter().rev() {
                        let c = &mut self.controls[i];
                        if c.can_auto && matches!(c.kind, Kind::Slider) {
                            if theme::switch(ui, &mut c.auto) {
                                if cam.set(c.source, c.id, c.value, c.auto).is_err() {
                                    errors.push(c.label.clone());
                                }
                                reread = true;
                            }
                            ui.label(
                                egui::RichText::new(format!("{} auto", c.label))
                                    .font(regular(14.0))
                                    .color(TEXT_DIM),
                            );
                            ui.add_space(6.0);
                        }
                    }
                });
            });
            ui.add_space(10.0);

            for &i in &in_sec {
                let c = &mut self.controls[i];
                let mut changed = false;
                match c.kind {
                    Kind::Slider => {
                        let enabled = !c.auto && c.can_manual;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&c.label)
                                    .font(regular(16.0))
                                    .color(if enabled { TEXT } else { TEXT_DIM }),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let txt = if c.auto {
                                    "auto".to_string()
                                } else {
                                    c.value.to_string()
                                };
                                ui.label(
                                    egui::RichText::new(txt).font(mono(15.0)).color(if enabled {
                                        ACCENT
                                    } else {
                                        TEXT_DIM
                                    }),
                                );
                            });
                        });
                        ui.add_space(2.0);
                        changed = theme::slider(
                            ui,
                            &mut c.value,
                            c.min,
                            c.max,
                            c.step,
                            c.default,
                            enabled,
                        );
                        ui.add_space(16.0);
                    }
                    Kind::Toggle => {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&c.label).font(regular(16.0)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = c.value != c.min;
                                if theme::switch(ui, &mut on) {
                                    c.value = if on { c.max } else { c.min };
                                    changed = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                    }
                    Kind::Choice(opts) => {
                        ui.label(egui::RichText::new(&c.label).font(regular(16.0)));
                        ui.add_space(4.0);
                        egui::Frame::new()
                            .fill(SUNKEN)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::same(4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for (v, l) in
                                        opts.iter().filter(|(v, _)| *v >= c.min && *v <= c.max)
                                    {
                                        if pill(ui, l, c.value == *v, false, mono(14.0)).clicked()
                                            && c.value != *v
                                        {
                                            c.value = *v;
                                            changed = true;
                                        }
                                    }
                                });
                            });
                        ui.add_space(14.0);
                    }
                }
                if changed && cam.set(c.source, c.id, c.value, c.auto).is_err() {
                    errors.push(c.label.clone());
                }
            }
        }
        if !errors.is_empty() {
            self.toast(format!("Refusé par la caméra : {}", errors.join(", ")));
        }
        if reread {
            self.reread();
        }
    }

    fn system_ui(&mut self, ui: &mut Ui) {
        ui.add_space(14.0);
        theme::section_title(ui, "Système");
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Démarrer avec Windows").font(regular(15.0)));
                ui.label(
                    egui::RichText::new("Icône près de l'horloge : garde tes réglages")
                        .font(regular(13.0))
                        .color(TEXT_DIM),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::switch(ui, &mut self.autostart) {
                    match autostart::set_enabled(self.autostart) {
                        Ok(()) if self.autostart => {
                            autostart::start_tray_now();
                            self.toast("Icône ajoutée près de l'horloge");
                        }
                        Ok(()) => {}
                        Err(e) => {
                            self.autostart = autostart::is_enabled();
                            self.toast(format!("Démarrage auto : {e}"));
                        }
                    }
                }
            });
        });
        ui.add_space(14.0);
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let bw = (w - 12.0) / 2.0;
            if big_button(
                ui,
                "Valeurs d'usine",
                BtnStyle::Outline,
                bw,
                self.camera.is_some(),
            )
            .clicked()
            {
                let defaults: Settings = self
                    .controls
                    .iter()
                    .map(|c| {
                        (
                            c.key(),
                            Saved {
                                value: c.default,
                                auto: c.can_auto,
                            },
                        )
                    })
                    .collect();
                self.apply(&defaults);
                self.toast("Valeurs d'usine rétablies");
            }
            if big_button(
                ui,
                "Réglages du pilote",
                BtnStyle::Outline,
                bw,
                self.camera.is_some(),
            )
            .on_hover_text("Fenêtre du fabricant : options propres à la marque")
            .clicked()
            {
                if let Some(cam) = &self.camera
                    && let Err(e) = cam.open_driver_pages(HWND::default())
                {
                    self.toast(format!("Pas de réglages pilote : {e}"));
                }
                self.reread();
            }
        });
    }

    fn profiles(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, BORDER);
        ui.add_space(16.0);
        theme::section_title(ui, "Profils");
        ui.add_space(10.0);
        let names = self.profile_names();
        let active = self.active_profile();
        let mut use_p = None;
        let mut del = None;
        let mut update = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for n in &names {
                let on = active.as_deref() == Some(n.as_str());
                let font = regular(16.0);
                let g = ui.painter().layout_no_wrap(n.clone(), font.clone(), TEXT);
                let (rect, resp) =
                    ui.allocate_exact_size(g.size() + vec2(36.0, 20.0), Sense::click());
                let col = if on { ACCENT } else { TEXT };
                let stroke = if on {
                    Stroke::new(1.5_f32, ACCENT)
                } else {
                    Stroke::new(1.0_f32, BORDER)
                };
                if resp.hovered() && !on {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(20),
                        SURFACE_HI.gamma_multiply(0.5),
                    );
                }
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(20),
                    stroke,
                    egui::StrokeKind::Inside,
                );
                ui.painter()
                    .text(rect.center(), Align2::CENTER_CENTER, n, font, col);
                let resp = resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Clic : appliquer · clic droit : options");
                if resp.clicked() {
                    use_p = Some(n.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button("Remplacer par les réglages actuels").clicked() {
                        update = Some(n.clone());
                        ui.close_menu();
                    }
                    if ui.button("Supprimer").clicked() {
                        del = Some(n.clone());
                        ui.close_menu();
                    }
                });
            }

            match &mut self.new_profile {
                Some(text) => {
                    let resp = ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text("Nom du profil")
                            .desired_width(150.0)
                            .font(regular(16.0))
                            .margin(vec2(12.0, 10.0)),
                    );
                    resp.request_focus();
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if esc {
                        self.new_profile = None;
                    } else if enter || resp.lost_focus() {
                        let name = text.trim().to_string();
                        self.new_profile = None;
                        if !name.is_empty() && enter {
                            update = Some(name);
                        }
                    }
                }
                None => {
                    let font = regular(16.0);
                    let g = ui
                        .painter()
                        .layout_no_wrap("+ Nouveau".into(), font.clone(), TEXT);
                    let (rect, resp) =
                        ui.allocate_exact_size(g.size() + vec2(36.0, 20.0), Sense::click());
                    let col = if resp.hovered() { TEXT } else { TEXT_DIM };
                    theme::dashed_round_rect(
                        ui,
                        rect.shrink(0.5),
                        20.0_f32.min(rect.height() / 2.0),
                        Stroke::new(1.0_f32, col),
                    );
                    ui.painter()
                        .text(rect.center(), Align2::CENTER_CENTER, "+ Nouveau", font, col);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
                        && self.camera.is_some()
                    {
                        self.new_profile = Some(String::new());
                    }
                }
            }
        });
        if let Some(n) = use_p {
            self.use_profile(&n);
        }
        if let Some(n) = update {
            self.save_into(&n);
        }
        if let Some(n) = del {
            self.delete_profile(&n);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Fenêtre réduite : on coupe l'aperçu (0 % de processeur), on le relance au retour.
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        if minimized && self.capture.is_some() {
            self.paused_format = Some(
                self.capture
                    .as_ref()
                    .and_then(|c| c.current())
                    .map(|f| (f.width, f.height, f.fps)),
            );
            self.capture = None;
            return;
        }
        if !minimized && let Some(fmt) = self.paused_format.take() {
            self.start_capture(fmt);
        }
        self.pump_frames();

        egui::SidePanel::right("panel")
            .exact_width(PANEL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(ctx, |ui| self.panel(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PREVIEW_BG))
            .show(ctx, |ui| self.preview(ui));
    }
}
