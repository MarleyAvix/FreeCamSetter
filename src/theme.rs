//! Couleurs, polices et composants dessinés sur mesure.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

pub const PREVIEW_BG: Color32 = Color32::from_rgb(0x3a, 0x3d, 0x45);
pub const PANEL: Color32 = Color32::from_rgb(0x17, 0x19, 0x1d);
pub const SURFACE: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x21);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x2b, 0x2e, 0x34);
pub const SUNKEN: Color32 = Color32::from_rgb(0x11, 0x13, 0x16);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x33, 0x3a);
pub const TRACK: Color32 = Color32::from_rgb(0x2c, 0x2f, 0x35);
pub const TEXT: Color32 = Color32::from_rgb(0xe9, 0xea, 0xec);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8c, 0x90, 0x99);
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0xb2, 0x24);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x1f, 0x16, 0x05);

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter_400Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-sb".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter_600SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/JetBrainsMono_400Regular.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["inter".into(), "mono".into()],
    );
    fonts
        .families
        .insert(FontFamily::Monospace, vec!["mono".into(), "inter".into()]);
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        vec!["inter-sb".into(), "inter".into()],
    );
    ctx.set_fonts(fonts);

    ctx.style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles = [
            (Small, regular(12.0)),
            (Body, regular(15.0)),
            (Button, regular(15.0)),
            (Heading, semibold(18.0)),
            (Monospace, mono(14.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 8.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = PANEL;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0_f32, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = SUNKEN;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.linear_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
        v.hyperlink_color = ACCENT;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(8);
        }
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.inactive.bg_fill = SURFACE_HI;
        v.widgets.hovered.weak_bg_fill = SURFACE_HI;
        v.widgets.hovered.bg_fill = SURFACE_HI;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.weak_bg_fill = BORDER;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        v.popup_shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(90),
        };
    });
}

/// Cadre arrondi des barres flottantes sur l'aperçu.
pub fn floating() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE.gamma_multiply(0.96))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(16, 10))
}

fn text_size(ui: &Ui, text: &str, font: &FontId) -> Vec2 {
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_string(), font.clone(), TEXT)
            .size()
    })
}

/// Bouton « pastille » (barres d'outils, onglets…).
pub fn pill(ui: &mut Ui, text: &str, on: bool, accent: bool, font: FontId) -> Response {
    let size = text_size(ui, text, &font) + vec2(28.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (bg, fg) = match (on, accent) {
        (true, true) => (ACCENT, ON_ACCENT),
        (true, false) => (SURFACE_HI, TEXT),
        (false, _) if resp.hovered() => (SURFACE_HI.gamma_multiply(0.6), TEXT),
        _ => (Color32::TRANSPARENT, TEXT),
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub enum BtnStyle {
    Accent,
    Outline,
}

pub fn big_button(ui: &mut Ui, text: &str, style: BtnStyle, width: f32, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 44.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let p = ui.painter();
    match style {
        BtnStyle::Accent => {
            let fill = if !enabled {
                ACCENT.gamma_multiply(0.4)
            } else if hovered {
                ACCENT.gamma_multiply(1.08)
            } else {
                ACCENT
            };
            p.rect_filled(rect, CornerRadius::same(10), fill);
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                semibold(16.0),
                ON_ACCENT,
            );
        }
        BtnStyle::Outline => {
            if hovered {
                p.rect_filled(rect, CornerRadius::same(10), SURFACE_HI.gamma_multiply(0.5));
            }
            p.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                regular(16.0),
                if enabled { TEXT } else { TEXT_DIM },
            );
        }
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Curseur orange. Double-clic = valeur d'usine. Renvoie true si la valeur a changé.
pub fn slider(
    ui: &mut Ui,
    value: &mut i32,
    min: i32,
    max: i32,
    step: i32,
    default: i32,
    enabled: bool,
) -> bool {
    let width = ui.available_width();
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), sense);
    let knob_r = 9.0;
    let left = rect.left() + knob_r;
    let right = rect.right() - knob_r;
    let span = (max - min).max(1) as f32;
    let old = *value;

    if enabled {
        if resp.double_clicked() {
            *value = default;
        } else if let Some(p) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.clicked())
        {
            let t = ((p.x - left) / (right - left)).clamp(0.0, 1.0);
            let raw = min as f32 + t * span;
            let step = step.max(1) as f32;
            let snapped = (((raw - min as f32) / step).round() * step) as i32 + min;
            *value = snapped.clamp(min, max);
        }
    }

    let t = (*value - min) as f32 / span;
    let x = left + t * (right - left);
    let cy = rect.center().y;
    let p = ui.painter();
    let track = Rect::from_min_max(pos2(left, cy - 3.0), pos2(right, cy + 3.0));
    p.rect_filled(track, CornerRadius::same(3), TRACK);
    p.rect_stroke(
        track,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, BORDER.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    let col = if enabled {
        ACCENT
    } else {
        TEXT_DIM.gamma_multiply(0.6)
    };
    p.rect_filled(
        Rect::from_min_max(track.min, pos2(x, track.max.y)),
        CornerRadius::same(3),
        col,
    );
    let r = if enabled && (resp.hovered() || resp.dragged()) {
        knob_r + 1.5
    } else {
        knob_r
    };
    p.circle_filled(pos2(x, cy), r, col);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    *value != old
}

/// Interrupteur on/off.
pub fn switch(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let p = ui.painter();
    let bg = if *on { ACCENT } else { TRACK };
    p.rect_filled(rect, CornerRadius::same(10), bg);
    if !*on {
        p.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, BORDER),
            StrokeKind::Inside,
        );
    }
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    p.circle_filled(
        pos2(x, rect.center().y),
        7.0,
        if *on { ON_ACCENT } else { TEXT_DIM },
    );
    let clicked = resp.clicked();
    resp.on_hover_cursor(CursorIcon::PointingHand);
    clicked
}

/// Titre de section en petites capitales espacées.
pub fn section_title(ui: &mut Ui, text: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: semibold(12.5),
            color: TEXT_DIM,
            extra_letter_spacing: 1.2,
            ..Default::default()
        },
    );
    ui.label(job);
}

/// Contour en pointillés d'un rectangle arrondi.
pub fn dashed_round_rect(ui: &Ui, rect: Rect, r: f32, stroke: Stroke) {
    let mut pts = Vec::new();
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=8 {
            let a = (start + i as f32 * 90.0 / 8.0).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts.push(pts[0]);
    ui.painter()
        .extend(Shape::dashed_line(&pts, stroke, 4.0, 3.0));
}

/// Logo : anneau + point + socle (webcam stylisée).
pub fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let c = rect.center() - vec2(0.0, 2.0);
    let p = ui.painter();
    p.circle_stroke(c, 8.0, Stroke::new(2.2_f32, ACCENT));
    p.circle_filled(c, 3.0, ACCENT);
    p.line_segment(
        [
            pos2(c.x - 5.0, rect.bottom() - 1.0),
            pos2(c.x + 5.0, rect.bottom() - 1.0),
        ],
        Stroke::new(2.2_f32, ACCENT),
    );
}

/// Petit chevron vers le bas.
pub fn chevron(ui: &Ui, center: Pos2, color: Color32) {
    let s = 4.0;
    ui.painter().line(
        vec![
            center + vec2(-s, -s / 2.0),
            center + vec2(0.0, s / 2.0),
            center + vec2(s, -s / 2.0),
        ],
        Stroke::new(1.6_f32, color),
    );
}

/// Bouton icône appareil photo.
pub fn camera_button(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 38.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), SURFACE_HI.gamma_multiply(0.6));
    }
    let c = rect.center();
    let body = Rect::from_center_size(c + vec2(0.0, 1.5), vec2(20.0, 14.0));
    let st = Stroke::new(1.7_f32, TEXT);
    p.rect_stroke(body, CornerRadius::same(3), st, StrokeKind::Middle);
    p.line(
        vec![
            pos2(c.x - 4.5, body.top()),
            pos2(c.x - 3.0, body.top() - 3.0),
            pos2(c.x + 3.0, body.top() - 3.0),
            pos2(c.x + 4.5, body.top()),
        ],
        st,
    );
    p.circle_stroke(body.center(), 3.8, st);
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Prendre une photo")
}
