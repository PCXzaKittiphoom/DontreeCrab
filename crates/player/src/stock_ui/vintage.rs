//! Hardware-style faceplates for the Vintage Pack 1 plug-ins.
//!
//! Every faceplate is painted on a fixed 520-unit design canvas and scaled to
//! the editor width, so controls line up like a real rack unit instead of a
//! generic parameter grid. The layouts follow the classic hardware each
//! parody model references: a reel-to-reel deck, a 500-series tube module,
//! an optical leveling amplifier, a FET peak limiter, a VCA bus compressor
//! and a chrome spring-reverb tank unit.

use super::*;

const DESIGN_W: f32 = 520.0;

// ---------------------------------------------------------------------------
// Shared theme, nameplate and preset strip
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct HwTheme {
    pub(super) plate: Color32,
    pub(super) plate_dark: Color32,
    pub(super) text: Color32,
    pub(super) muted: Color32,
    pub(super) accent: Color32,
    pub(super) bezel: Color32,
}

pub(super) fn hw_theme(id: &str) -> HwTheme {
    match id {
        "dc-tape" => HwTheme {
            plate: Color32::from_rgb(36, 34, 31),
            plate_dark: Color32::from_rgb(26, 24, 22),
            text: Color32::from_rgb(242, 234, 216),
            muted: Color32::from_rgb(208, 198, 178),
            accent: Color32::from_rgb(208, 170, 92),
            bezel: Color32::from_rgb(112, 102, 82),
        },
        "dc-valve" => HwTheme {
            plate: Color32::from_rgb(30, 24, 20),
            plate_dark: Color32::from_rgb(22, 17, 14),
            text: Color32::from_rgb(240, 232, 216),
            muted: Color32::from_rgb(206, 192, 170),
            accent: Color32::from_rgb(214, 142, 78),
            bezel: Color32::from_rgb(116, 94, 68),
        },
        "dc-opto" => HwTheme {
            plate: Color32::from_rgb(38, 38, 37),
            plate_dark: Color32::from_rgb(28, 28, 27),
            text: Color32::from_rgb(244, 242, 236),
            muted: Color32::from_rgb(212, 210, 202),
            accent: Color32::from_rgb(198, 58, 48),
            bezel: Color32::from_rgb(112, 112, 108),
        },
        "dc-fet" => HwTheme {
            plate: Color32::from_rgb(32, 32, 32),
            plate_dark: Color32::from_rgb(22, 22, 22),
            text: Color32::from_rgb(244, 244, 240),
            muted: Color32::from_rgb(210, 210, 204),
            accent: Color32::from_rgb(208, 76, 60),
            bezel: Color32::from_rgb(96, 96, 92),
        },
        "dc-bus-comp" => HwTheme {
            plate: Color32::from_rgb(52, 52, 52),
            plate_dark: Color32::from_rgb(38, 38, 38),
            text: Color32::from_rgb(246, 246, 244),
            muted: Color32::from_rgb(218, 218, 214),
            accent: Color32::from_rgb(232, 220, 154),
            bezel: Color32::from_rgb(124, 124, 120),
        },
        _ => HwTheme {
            plate: Color32::from_rgb(42, 32, 23),
            plate_dark: Color32::from_rgb(31, 23, 16),
            text: Color32::from_rgb(242, 232, 214),
            muted: Color32::from_rgb(214, 198, 176),
            accent: Color32::from_rgb(224, 160, 80),
            bezel: Color32::from_rgb(124, 102, 80),
        },
    }
}

pub(super) fn hw_theme_button(
    ui: &mut egui::Ui,
    text: &str,
    size: egui::Vec2,
    theme: HwTheme,
    primary: bool,
) -> egui::Response {
    hw_theme_button_y(ui, text, size, theme, primary, 0.0)
}

fn hw_theme_button_y(
    ui: &mut egui::Ui,
    text: &str,
    size: egui::Vec2,
    theme: HwTheme,
    primary: bool,
    offset_y: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let rect = rect.translate(egui::vec2(0.0, offset_y));
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if primary {
        if pressed {
            dim(theme.accent, 0.82)
        } else {
            theme.accent
        }
    } else if pressed {
        Color32::from_rgb(64, 59, 52)
    } else if hovered {
        Color32::from_rgb(54, 50, 45)
    } else {
        Color32::from_rgb(38, 35, 31)
    };
    let text_color = if primary {
        Color32::from_rgb(22, 18, 12)
    } else {
        Color32::from_rgb(238, 232, 220)
    };
    let border = if primary {
        theme.accent
    } else if hovered {
        dim(theme.accent, 0.85)
    } else {
        theme.bezel
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.5),
        text_color,
    );
    response
}

fn hw_theme_toggle(ui: &mut egui::Ui, text: &str, active: bool, theme: HwTheme) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(23.0, 23.0), egui::Sense::click());
    let hovered = response.hovered();
    let fill = if active {
        theme.accent
    } else if hovered {
        Color32::from_rgb(54, 50, 45)
    } else {
        Color32::from_rgb(38, 35, 31)
    };
    let text_color = if active {
        Color32::from_rgb(22, 18, 12)
    } else {
        Color32::from_rgb(238, 232, 220)
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, fill);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(
            1.0,
            if active {
                theme.accent
            } else if hovered {
                dim(theme.accent, 0.8)
            } else {
                theme.bezel
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.5),
        text_color,
    );
    response
}

pub(super) fn hw_nameplate(
    ui: &mut egui::Ui,
    w: &StockEditorWindow,
    info: &'static StockPluginInfo,
    theme: HwTheme,
    width: f32,
) {
    let desc_text = tr(info.description);
    let desc_galley = ui.painter().layout(
        desc_text,
        FontId::proportional(10.0),
        theme.muted,
        (width - 168.0).max(120.0),
    );
    let height = (29.0 + desc_galley.size().y + 4.0).max(44.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, theme.plate);
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, theme.bezel),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect.shrink(1.5),
        5.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
        egui::StrokeKind::Inside,
    );
    let badge = egui::pos2(rect.left() + 24.0, rect.top() + 22.0);
    painter.circle_filled(badge, 15.5, theme.accent);
    painter.circle_stroke(badge, 15.5, Stroke::new(1.2, theme.bezel));
    let (badge_text, badge_size) = match info.category {
        "Studio" => ("DCS", 9.5),
        "Pedal" => ("DCGP", 8.0),
        "Amp" | "Cab" => ("DCAMP", 7.2),
        _ => ("DC", 11.5),
    };
    painter.text(
        badge,
        Align2::CENTER_CENTER,
        badge_text,
        FontId::proportional(badge_size),
        Color32::from_rgb(26, 20, 14),
    );
    let text_left = rect.left() + 48.0;
    let name_galley =
        painter.layout_no_wrap(info.name.to_owned(), FontId::proportional(15.0), theme.text);
    let name_width = name_galley.size().x;
    painter.galley(
        egui::pos2(text_left, rect.top() + 7.0),
        name_galley,
        theme.text,
    );
    let category = tr(info.category);
    let cat_galley = painter.layout_no_wrap(category, FontId::proportional(9.0), theme.accent);
    let pill_width = cat_galley.size().x + 16.0;
    let pill = Rect::from_min_size(
        egui::pos2(text_left + name_width + 8.0, rect.top() + 8.0),
        egui::vec2(pill_width, 17.0),
    );
    painter.rect_filled(pill, 8.5, dim(theme.accent, 0.22));
    painter.rect_stroke(
        pill,
        8.5,
        Stroke::new(1.0, dim(theme.accent, 0.85)),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(
            pill.center().x - cat_galley.size().x * 0.5,
            pill.center().y - cat_galley.size().y * 0.5,
        ),
        cat_galley,
        theme.accent,
    );
    painter.galley(
        egui::pos2(text_left, rect.top() + 26.0),
        desc_galley,
        theme.muted,
    );
    let right = rect.right() - 12.0;
    painter.text(
        egui::pos2(right, rect.top() + 13.0),
        Align2::RIGHT_CENTER,
        &w.location,
        FontId::proportional(9.0),
        theme.muted,
    );
    painter.text(
        egui::pos2(right - 11.0, rect.top() + 30.0),
        Align2::RIGHT_CENTER,
        "DontreeCrab",
        FontId::proportional(9.0),
        theme.accent,
    );
    let dot = egui::pos2(right - 4.0, rect.top() + 30.0);
    painter.circle_filled(dot, 4.0, Color32::from_rgba_unmultiplied(255, 118, 58, 55));
    painter.circle_filled(dot, 2.4, Color32::from_rgb(255, 96, 52));
    painter.circle_filled(
        dot + egui::vec2(-0.7, -0.7),
        0.85,
        Color32::from_rgb(255, 230, 196),
    );
}

pub(super) fn vintage_preset_strip(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    theme: HwTheme,
    width: f32,
) {
    egui::Frame::NONE
        .fill(theme.plate_dark)
        .stroke(Stroke::new(1.0, theme.bezel))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_width((width - 16.0).max(120.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (label_rect, _) =
                    ui.allocate_exact_size(egui::vec2(44.0, 22.0), egui::Sense::hover());
                ui.painter().text(
                    egui::pos2(label_rect.left(), label_rect.center().y + 1.0),
                    Align2::LEFT_CENTER,
                    tr("Preset"),
                    FontId::proportional(10.0),
                    theme.text,
                );
                if hw_theme_button_y(ui, "<", egui::vec2(23.0, 22.0), theme, false, 4.0).clicked() {
                    step_preset(w, info, -1);
                }
                let current = w
                    .selected_preset
                    .and_then(|index| w.presets.get(index))
                    .map(|preset| tr(&preset.name))
                    .unwrap_or_else(|| tr("Custom"));
                let names: Vec<String> = w.presets.iter().map(|preset| tr(&preset.name)).collect();
                let mut chosen: Option<usize> = None;
                egui::ComboBox::from_id_salt("vintage_preset")
                    .width(152.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (index, name) in names.iter().enumerate() {
                            if ui
                                .selectable_label(w.selected_preset == Some(index), name)
                                .clicked()
                            {
                                chosen = Some(index);
                            }
                        }
                    });
                if let Some(index) = chosen {
                    apply_preset(w, info, index);
                }
                if hw_theme_button(ui, ">", egui::vec2(23.0, 22.0), theme, false).clicked() {
                    step_preset(w, info, 1);
                }
                if hw_theme_button(ui, &tr("Reset"), egui::vec2(52.0, 22.0), theme, false).clicked()
                {
                    w.selected_preset = None;
                    w.preset_name.clear();
                    w.values = stock::default_values(info);
                    w.message = None;
                    apply_plugin_values(w);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let b_response = hw_theme_toggle(ui, "B", w.ab_active == 1, theme);
                    if b_response.clicked() {
                        switch_ab(w, 1);
                    }
                    b_response.on_hover_text(tr("Compare A/B"));
                    let a_response = hw_theme_toggle(ui, "A", w.ab_active == 0, theme);
                    if a_response.clicked() {
                        switch_ab(w, 0);
                    }
                    a_response.on_hover_text(tr("Compare A/B"));
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let name_width = (ui.available_width() - 100.0).max(120.0);
                ui.add_sized(
                    [name_width, 22.0],
                    egui::TextEdit::singleline(&mut w.preset_name)
                        .hint_text(tr("Preset name"))
                        .font(FontId::proportional(10.5)),
                );
                if hw_theme_button(ui, &tr("Save preset"), egui::vec2(90.0, 22.0), theme, true)
                    .clicked()
                {
                    let typed = w.preset_name.trim().to_owned();
                    let name = w
                        .presets
                        .iter()
                        .find(|preset| tr(&preset.name).eq_ignore_ascii_case(&typed))
                        .map(|preset| preset.name.clone())
                        .unwrap_or(typed);
                    if name.is_empty() {
                        w.message = Some((tr("Enter a preset name."), true));
                    } else {
                        match stock::save_preset(info.id, &name, &w.values) {
                            Ok(presets) => {
                                w.presets = presets;
                                w.selected_preset = w
                                    .presets
                                    .iter()
                                    .position(|preset| preset.name.eq_ignore_ascii_case(&name));
                                w.preset_name = w
                                    .selected_preset
                                    .and_then(|index| w.presets.get(index))
                                    .map(|preset| tr(&preset.name))
                                    .unwrap_or(name);
                                w.message = Some((tr("Preset saved."), false));
                            }
                            Err(_) => {
                                w.message = Some((tr("Could not save preset."), true));
                            }
                        }
                    }
                }
            });
            if let Some((message, is_error)) = &w.message {
                ui.add_space(3.0);
                ui.label(RichText::new(message).size(9.5).color(if *is_error {
                    Color32::from_rgb(235, 120, 100)
                } else {
                    theme.accent
                }));
            }
        });
}

// ---------------------------------------------------------------------------
// Canvas + drawing primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct HwCanvas {
    pub(super) ox: f32,
    pub(super) oy: f32,
    pub(super) scale: f32,
    font_boost: f32,
    min_font: f32,
    stroke_boost: f32,
}

impl HwCanvas {
    fn new(rect: Rect) -> Self {
        Self::with_boost(rect, 1.52, 10.0, 1.22)
    }

    fn new_studio(rect: Rect) -> Self {
        Self::with_boost(rect, 1.34, 8.0, 1.18)
    }

    fn with_boost(rect: Rect, font_boost: f32, min_font: f32, stroke_boost: f32) -> Self {
        Self {
            ox: rect.left(),
            oy: rect.top(),
            scale: rect.width() / DESIGN_W,
            font_boost,
            min_font,
            stroke_boost,
        }
    }

    pub(super) fn p(&self, x: f32, y: f32) -> Pos2 {
        egui::pos2(self.ox + x * self.scale, self.oy + y * self.scale)
    }

    pub(super) fn s(&self, value: f32) -> f32 {
        value * self.scale
    }

    pub(super) fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), egui::vec2(self.s(w), self.s(h)))
    }

    pub(super) fn font(&self, size: f32) -> FontId {
        FontId::proportional((size * self.scale * self.font_boost).max(self.min_font))
    }

    /// Smaller font for meter scales and knob tick labels so the boosted
    /// faceplate labels do not crowd the instrument markings.
    pub(super) fn font_small(&self, size: f32) -> FontId {
        FontId::proportional((size * self.scale * 1.34).max(7.5))
    }

    pub(super) fn stroke(&self, width: f32) -> f32 {
        (width * self.scale * self.stroke_boost).max(1.0)
    }
}

pub(super) fn hw_begin_face(
    ui: &mut egui::Ui,
    width: f32,
    design_height: f32,
) -> (Rect, HwCanvas, egui::Painter) {
    hw_begin_face_with(ui, width, design_height, false)
}

pub(super) fn hw_begin_face_studio(
    ui: &mut egui::Ui,
    width: f32,
    design_height: f32,
) -> (Rect, HwCanvas, egui::Painter) {
    hw_begin_face_with(ui, width, design_height, true)
}

fn hw_begin_face_with(
    ui: &mut egui::Ui,
    width: f32,
    design_height: f32,
    studio: bool,
) -> (Rect, HwCanvas, egui::Painter) {
    let height = design_height * width / DESIGN_W;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let canvas = if studio {
        HwCanvas::new_studio(rect)
    } else {
        HwCanvas::new(rect)
    };
    let painter = ui.painter_at(rect);
    (rect, canvas, painter)
}

pub(super) fn hw_hash(index: u32) -> f32 {
    let mut x = index.wrapping_mul(2_654_435_761) ^ 0x9e37_79b9;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    (x & 0xffff) as f32 / 65535.0
}

pub(super) fn hw_box(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    fill: Color32,
    stroke: Option<(Color32, f32)>,
) -> Rect {
    let rect = c.rect(x, y, w, h);
    painter.rect_filled(rect, c.s(radius), fill);
    if let Some((color, width)) = stroke {
        painter.rect_stroke(
            rect,
            c.s(radius),
            Stroke::new(c.stroke(width), color),
            egui::StrokeKind::Inside,
        );
    }
    rect
}

pub(super) fn hw_outline(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: Color32,
    width: f32,
) {
    let rect = c.rect(x, y, w, h);
    painter.rect_stroke(
        rect,
        c.s(radius),
        Stroke::new(c.stroke(width), color),
        egui::StrokeKind::Inside,
    );
}

pub(super) fn hw_line(
    painter: &egui::Painter,
    c: HwCanvas,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    color: Color32,
) {
    painter.line_segment(
        [c.p(x1, y1), c.p(x2, y2)],
        Stroke::new(c.stroke(width), color),
    );
}

pub(super) fn hw_label(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
) {
    painter.text(c.p(x, y), align, text, c.font(size), color);
}

pub(super) fn hw_screw(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    radius: f32,
    color: Color32,
    slot: Color32,
    angle: f32,
) {
    let center = c.p(x, y);
    let r = c.s(radius);
    painter.circle_filled(center, r, color);
    painter.circle_stroke(center, r, Stroke::new(c.stroke(0.8), dim(color, 0.45)));
    painter.circle_filled(
        center + egui::vec2(-r * 0.25, -r * 0.28),
        r * 0.35,
        Color32::from_rgba_unmultiplied(255, 255, 255, 38),
    );
    let dir = egui::vec2(angle.cos(), angle.sin()) * (r * 0.78);
    painter.line_segment(
        [center - dir, center + dir],
        Stroke::new(c.stroke(1.0), slot),
    );
}

fn hw_wood_fill(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    base: Color32,
    dark: Color32,
    vertical: bool,
) {
    hw_box(painter, c, x, y, w, h, 0.0, base, None);
    let count = if vertical { 26 } else { 18 };
    for index in 0..count {
        let t = (index as f32 + 0.5) / count as f32;
        let jitter = (hw_hash(index as u32 + 11) - 0.5) * 2.0;
        let color = if index % 4 == 0 {
            dark
        } else if index % 3 == 0 {
            Color32::from_rgba_unmultiplied(255, 214, 164, 13)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 16)
        };
        if vertical {
            let gx = x + t * w + jitter;
            hw_line(painter, c, gx, y, gx + jitter * 1.4, y + h, 1.0, color);
        } else {
            let gy = y + t * h + jitter;
            hw_line(painter, c, x, gy, x + w, gy + jitter * 1.4, 1.0, color);
        }
    }
}

pub(super) fn hw_brushed(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    base: Color32,
    horizontal: bool,
    count: usize,
    alpha: u8,
) {
    hw_box(painter, c, x, y, w, h, 0.0, base, None);
    for index in 0..count {
        let t = (index as f32 + 0.5) / count.max(1) as f32;
        let color = if index % 3 == 0 {
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
        };
        if horizontal {
            let gy = y + t * h;
            hw_line(painter, c, x, gy, x + w, gy, 1.0, color);
        } else {
            let gx = x + t * w;
            hw_line(painter, c, gx, y, gx, y + h, 1.0, color);
        }
    }
}

fn hw_rot_rounded_rect(
    painter: &egui::Painter,
    center: Pos2,
    half_w: f32,
    half_h: f32,
    radius: f32,
    angle: f32,
    fill: Color32,
    stroke: Stroke,
) {
    let arcs = [
        (
            -1.0f32,
            -1.0f32,
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ),
        (
            1.0,
            -1.0,
            1.5 * std::f32::consts::PI,
            2.0 * std::f32::consts::PI,
        ),
        (1.0, 1.0, 0.0, 0.5 * std::f32::consts::PI),
        (-1.0, 1.0, 0.5 * std::f32::consts::PI, std::f32::consts::PI),
    ];
    let mut points = Vec::with_capacity(20);
    let (sin, cos) = angle.sin_cos();
    for &(sx, sy, start, end) in &arcs {
        let ccx = sx * (half_w - radius);
        let ccy = sy * (half_h - radius);
        for step in 0..=4 {
            let a = start + (end - start) * step as f32 / 4.0;
            let lx = ccx + a.cos() * radius;
            let ly = ccy + a.sin() * radius;
            points.push(center + egui::vec2(lx * cos - ly * sin, lx * sin + ly * cos));
        }
    }
    painter.add(egui::Shape::convex_polygon(points, fill, stroke));
}

pub(super) fn hw_apply_value(
    w: &mut StockEditorWindow,
    info: &StockPluginInfo,
    index: usize,
    value: f32,
) -> bool {
    let param = &info.params[index];
    let current = w.values.get(index).copied().unwrap_or(param.default);
    let clamped = param.clamp(value);
    if (current - clamped).abs() < 1e-5 {
        return false;
    }
    if let Some(slot) = w.values.get_mut(index) {
        *slot = clamped;
    }
    w.selected_preset = None;
    w.message = None;
    apply_plugin_values(w);
    true
}

pub(super) fn hw_update_vu(ui: &egui::Ui, w: &mut StockEditorWindow) -> (f32, f32) {
    let (out_l, out_r) = w
        .plugin
        .as_ref()
        .map_or((0.0, 0.0), |plugin| plugin.output_meter());
    let now = ui.input(|input| input.time);
    let dt = if w.vu_time <= 0.0 {
        0.016
    } else {
        (now - w.vu_time).clamp(0.0, 0.1)
    };
    w.vu_time = now;
    let alpha = (1.0 - (-dt / 0.3).exp()) as f32;
    w.vu_l += alpha * (out_l.clamp(0.0, 2.0) - w.vu_l);
    w.vu_r += alpha * (out_r.clamp(0.0, 2.0) - w.vu_r);
    (w.vu_l, w.vu_r)
}

// ---------------------------------------------------------------------------
// Knobs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KnobKind {
    RevoxSilver,
    BlackBakelite,
    SslGrey,
    FetSilver,
    RedBakelite,
}

pub(super) struct KnobOpts<'a> {
    pub(super) index: usize,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) radius: f32,
    pub(super) scale_radius: f32,
    pub(super) kind: KnobKind,
    pub(super) tick_count: usize,
    pub(super) dots: bool,
    pub(super) scale_labels: &'a [(f32, &'a str)],
    pub(super) label: Option<&'a str>,
    pub(super) label_x: Option<f32>,
    pub(super) label_y: Option<f32>,
    pub(super) label_size: f32,
    pub(super) tick_color: Color32,
    pub(super) label_color: Color32,
    pub(super) pointer_color: Color32,
    pub(super) value_color: Color32,
}

impl<'a> KnobOpts<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        index: usize,
        x: f32,
        y: f32,
        radius: f32,
        scale_radius: f32,
        kind: KnobKind,
        tick_color: Color32,
        label_color: Color32,
        pointer_color: Color32,
    ) -> Self {
        Self {
            index,
            x,
            y,
            radius,
            scale_radius,
            kind,
            tick_count: 10,
            dots: false,
            scale_labels: &[],
            label: None,
            label_x: None,
            label_y: None,
            label_size: 7.2,
            tick_color,
            label_color,
            pointer_color,
            value_color: label_color,
        }
    }
}

fn hw_wheel_notches(ui: &egui::Ui) -> f32 {
    ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / 50.0,
                    egui::MouseWheelUnit::Page => delta.y,
                }),
                _ => None,
            })
            .sum()
    })
}

#[allow(clippy::too_many_arguments)]
fn hw_paint_knob(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    radius: f32,
    scale_radius: f32,
    kind: KnobKind,
    norm: f32,
    tick_count: usize,
    dots: bool,
    scale_labels: &[(f32, &str)],
    label: &str,
    label_x: f32,
    label_y: f32,
    label_size: f32,
    tick_color: Color32,
    label_color: Color32,
    pointer_color: Color32,
    _hover_text: Option<&str>,
    _value_color: Color32,
    hovered: bool,
) {
    let center = c.p(x, y);
    let r = c.s(radius);
    let sr = c.s(scale_radius);
    let start = 0.75 * std::f32::consts::PI;
    let sweep = 1.5 * std::f32::consts::PI;
    let norm = norm.clamp(0.0, 1.0);

    let ticks = tick_count.max(1);
    for index in 0..=ticks {
        let t = index as f32 / ticks as f32;
        let angle = start + sweep * t;
        let dir = egui::vec2(angle.cos(), angle.sin());
        if dots {
            painter.circle_filled(center + dir * sr, c.s(1.8), tick_color);
        } else {
            let major = index % 5 == 0;
            let inner = sr - c.s(if major { 4.2 } else { 2.4 });
            let outer = sr + c.s(if major { 1.6 } else { 0.4 });
            painter.line_segment(
                [center + dir * inner, center + dir * outer],
                Stroke::new(c.stroke(if major { 1.3 } else { 0.9 }), tick_color),
            );
        }
    }
    for &(t, text) in scale_labels {
        let angle = start + sweep * t.clamp(0.0, 1.0);
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.text(
            center + dir * (sr + c.s(8.0)),
            Align2::CENTER_CENTER,
            text,
            c.font_small((label_size * 0.86).max(5.0)),
            tick_color,
        );
    }

    // Knob shadow and body.
    painter.circle_filled(
        center + egui::vec2(c.s(2.0), c.s(2.8)),
        r + c.s(1.6),
        Color32::from_rgba_unmultiplied(0, 0, 0, 88),
    );
    match kind {
        KnobKind::RevoxSilver => {
            painter.circle_filled(center, r, Color32::from_rgb(32, 32, 30));
            painter.circle_stroke(
                center,
                r,
                Stroke::new(c.stroke(1.2), Color32::from_rgb(112, 110, 104)),
            );
            for flute in 0..28 {
                let angle = flute as f32 * std::f32::consts::TAU / 28.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * (r * 0.84), center + dir * (r * 0.98)],
                    Stroke::new(c.stroke(0.8), Color32::from_rgb(62, 61, 58)),
                );
            }
            painter.circle_filled(center, r * 0.82, Color32::from_rgb(190, 190, 184));
            painter.circle_stroke(
                center,
                r * 0.82,
                Stroke::new(c.stroke(1.0), Color32::from_rgb(228, 228, 222)),
            );
            painter.circle_filled(
                center + egui::vec2(-r * 0.18, -r * 0.22),
                r * 0.36,
                Color32::from_rgba_unmultiplied(255, 255, 255, 34),
            );
            let angle = start + sweep * norm;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * (r * 0.12), center + dir * (r * 0.74)],
                Stroke::new(c.stroke(2.2), pointer_color),
            );
            painter.circle_filled(center, r * 0.13, Color32::from_rgb(24, 24, 22));
        }
        KnobKind::BlackBakelite => {
            painter.circle_filled(center, r, Color32::from_rgb(20, 20, 19));
            painter.circle_stroke(
                center,
                r,
                Stroke::new(c.stroke(1.1), Color32::from_rgb(72, 70, 66)),
            );
            for flute in 0..24 {
                let angle = flute as f32 * std::f32::consts::TAU / 24.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * (r * 0.84), center + dir * (r * 0.98)],
                    Stroke::new(c.stroke(0.8), Color32::from_rgb(42, 41, 39)),
                );
            }
            painter.circle_filled(center, r * 0.80, Color32::from_rgb(31, 30, 29));
            painter.circle_stroke(
                center,
                r * 0.80,
                Stroke::new(c.stroke(0.9), Color32::from_rgb(58, 56, 52)),
            );
            painter.circle_filled(
                center + egui::vec2(-r * 0.22, -r * 0.25),
                r * 0.34,
                Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            );
            let angle = start + sweep * norm;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * (r * 0.16), center + dir * (r * 0.80)],
                Stroke::new(c.stroke(2.0), pointer_color),
            );
            painter.circle_filled(center, r * 0.12, Color32::from_rgb(12, 12, 12));
        }
        KnobKind::SslGrey => {
            painter.circle_filled(center, r, Color32::from_rgb(120, 120, 118));
            painter.circle_stroke(
                center,
                r,
                Stroke::new(c.stroke(1.2), Color32::from_rgb(184, 184, 180)),
            );
            for flute in 0..24 {
                let angle = flute as f32 * std::f32::consts::TAU / 24.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * (r * 0.84), center + dir * (r * 0.98)],
                    Stroke::new(c.stroke(0.8), Color32::from_rgb(96, 96, 94)),
                );
            }
            painter.circle_filled(center, r * 0.80, Color32::from_rgb(150, 150, 147));
            painter.circle_stroke(
                center,
                r * 0.80,
                Stroke::new(c.stroke(0.9), Color32::from_rgb(194, 194, 190)),
            );
            painter.circle_filled(
                center + egui::vec2(-r * 0.20, -r * 0.24),
                r * 0.36,
                Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            );
            let angle = start + sweep * norm;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * (r * 0.10), center + dir * (r * 0.80)],
                Stroke::new(c.stroke(2.3), pointer_color),
            );
            painter.circle_filled(center, r * 0.13, Color32::from_rgb(72, 72, 70));
            painter.circle_filled(center, r * 0.055, Color32::from_rgb(220, 220, 216));
        }
        KnobKind::FetSilver => {
            painter.circle_filled(center, r, Color32::from_rgb(18, 18, 18));
            painter.circle_stroke(
                center,
                r,
                Stroke::new(c.stroke(1.2), Color32::from_rgb(62, 62, 60)),
            );
            for flute in 0..28 {
                let angle = flute as f32 * std::f32::consts::TAU / 28.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * (r * 0.80), center + dir * (r * 0.98)],
                    Stroke::new(c.stroke(0.8), Color32::from_rgb(34, 34, 33)),
                );
            }
            let cap = r * 0.58;
            painter.circle_filled(center, cap, Color32::from_rgb(190, 190, 185));
            painter.circle_stroke(
                center,
                cap,
                Stroke::new(c.stroke(1.1), Color32::from_rgb(226, 226, 220)),
            );
            painter.circle_filled(
                center + egui::vec2(-cap * 0.24, -cap * 0.28),
                cap * 0.38,
                Color32::from_rgba_unmultiplied(255, 255, 255, 46),
            );
            let angle = start + sweep * norm;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * (cap * 0.10), center + dir * (r * 0.78)],
                Stroke::new(c.stroke(2.0), pointer_color),
            );
            painter.circle_filled(center, cap * 0.20, Color32::from_rgb(42, 42, 40));
            painter.circle_filled(
                center + egui::vec2(-cap * 0.06, -cap * 0.06),
                cap * 0.07,
                Color32::from_rgb(214, 214, 208),
            );
        }
        KnobKind::RedBakelite => {
            painter.circle_filled(center, r, Color32::from_rgb(116, 26, 22));
            painter.circle_stroke(
                center,
                r,
                Stroke::new(c.stroke(1.1), Color32::from_rgb(190, 70, 56)),
            );
            for flute in 0..24 {
                let angle = flute as f32 * std::f32::consts::TAU / 24.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * (r * 0.84), center + dir * (r * 0.98)],
                    Stroke::new(c.stroke(0.8), Color32::from_rgb(84, 18, 16)),
                );
            }
            painter.circle_filled(center, r * 0.78, Color32::from_rgb(156, 36, 28));
            painter.circle_stroke(
                center,
                r * 0.78,
                Stroke::new(c.stroke(0.9), Color32::from_rgb(210, 88, 70)),
            );
            painter.circle_filled(
                center + egui::vec2(-r * 0.22, -r * 0.25),
                r * 0.34,
                Color32::from_rgba_unmultiplied(255, 220, 200, 28),
            );
            let angle = start + sweep * norm;
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [center + dir * (r * 0.16), center + dir * (r * 0.80)],
                Stroke::new(c.stroke(2.1), pointer_color),
            );
            painter.circle_filled(center, r * 0.14, Color32::from_rgb(214, 214, 208));
            painter.circle_filled(
                center + egui::vec2(-r * 0.04, -r * 0.04),
                r * 0.06,
                Color32::from_rgb(90, 20, 16),
            );
        }
    }
    if hovered {
        painter.circle_stroke(
            center,
            r + c.s(2.0),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 70),
            ),
        );
    }

    let lx = label_x;
    painter.text(
        c.p(lx, label_y),
        Align2::CENTER_CENTER,
        label,
        c.font(label_size),
        label_color,
    );
}

pub(super) fn hw_knob_widget(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    opts: &KnobOpts,
) {
    let param = &info.params[opts.index];
    let mut value = w.values.get(opts.index).copied().unwrap_or(param.default);
    let count = param.options.len();
    let is_choice = param.is_choice();
    let hit = opts.scale_radius.max(opts.radius) + 4.0;
    let hit_rect = c.rect(opts.x - hit, opts.y - hit, hit * 2.0, hit * 2.0);
    let id = ui
        .scope_id()
        .with(("vknob", info.id, opts.index, opts.x as i32, opts.y as i32));
    let response = ui.interact(hit_rect, id, egui::Sense::click_and_drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let mut new_value = value;
    let mut changed = false;
    if is_choice {
        let drag_id = id.with("drag");
        if response.drag_started() {
            ui.memory_mut(|memory| {
                memory
                    .data
                    .insert_temp(drag_id, value.round().max(0.0) as usize);
            });
        }
        if response.dragged() {
            let start: usize = ui
                .memory(|memory| memory.data.get_temp(drag_id))
                .unwrap_or_else(|| value.round().max(0.0) as usize);
            let delta = response.drag_delta().y;
            let steps = (-delta / c.s(14.0)).round() as i32;
            let index = (start as i32 + steps).rem_euclid(count.max(1) as i32) as f32;
            if (index - value).abs() > 0.001 {
                new_value = index;
                changed = true;
            }
        }
        if response.hovered() {
            let notches = hw_wheel_notches(ui);
            if notches != 0.0 {
                let current = value.round().max(0.0) as i32;
                let direction = if notches > 0.0 { 1 } else { -1 };
                let index = (current + direction).rem_euclid(count.max(1) as i32) as f32;
                if (index - value).abs() > 0.001 {
                    new_value = index;
                    changed = true;
                }
            }
        }
        if response.clicked() && !response.dragged() {
            let current = value.round().max(0.0) as i32;
            let index = (current + 1).rem_euclid(count.max(1) as i32) as f32;
            if (index - value).abs() > 0.001 {
                new_value = index;
                changed = true;
            }
        }
    } else {
        if response.dragged() {
            let delta = ui.input(|input| input.pointer.delta());
            if delta.y != 0.0 {
                let fine = ui.input(|input| input.modifiers.shift);
                let sensitivity = if fine { 0.0015 } else { 0.005 };
                let norm = (param_norm(param, value) - delta.y * sensitivity).clamp(0.0, 1.0);
                new_value = norm_param(param, norm);
                changed = true;
            }
        }
        if response.hovered() {
            let notches = hw_wheel_notches(ui);
            if notches != 0.0 {
                let fine = ui.input(|input| input.modifiers.shift);
                let step = if fine { 0.006 } else { 0.025 };
                let norm = (param_norm(param, value) + notches * step).clamp(0.0, 1.0);
                new_value = norm_param(param, norm);
                changed = true;
            }
        }
    }
    if response.double_clicked() {
        new_value = param.default;
        changed = true;
    }
    if changed {
        let clamped = param.clamp(new_value);
        if let Some(slot) = w.values.get_mut(opts.index) {
            *slot = clamped;
        }
        w.selected_preset = None;
        w.message = None;
        apply_plugin_values(w);
        value = clamped;
    }

    let label_text = opts.label.map(tr).unwrap_or_else(|| tr(param.name));
    let value_text = format_stock_value(param, value);
    let hovered = response.hovered() || response.dragged();
    if hovered {
        response
            .clone()
            .on_hover_text(format!("{label_text}: {value_text}"));
    }
    let norm = if is_choice && count > 1 {
        value.round().clamp(0.0, (count - 1) as f32) / (count - 1) as f32
    } else {
        param_norm(param, value)
    };
    let label_x = opts.label_x.unwrap_or(opts.x);
    let label_y = opts.label_y.unwrap_or(opts.y + opts.scale_radius + 11.0);
    hw_paint_knob(
        painter,
        c,
        opts.x,
        opts.y,
        opts.radius,
        opts.scale_radius,
        opts.kind,
        norm,
        opts.tick_count,
        opts.dots,
        opts.scale_labels,
        &label_text,
        label_x,
        label_y,
        opts.label_size,
        opts.tick_color,
        opts.label_color,
        opts.pointer_color,
        if hovered { Some(&value_text) } else { None },
        opts.value_color,
        hovered,
    );
}

// ---------------------------------------------------------------------------
// Meters
// ---------------------------------------------------------------------------

pub(super) fn hw_vu_face(
    painter: &egui::Painter,
    c: HwCanvas,
    face: Rect,
    levels: &[f32],
    face_color: Color32,
    ink: Color32,
    needle_color: Color32,
    title: Option<&str>,
    footer: Option<&str>,
    compact: bool,
) {
    let face_w = face.width() / c.scale;
    let compact = compact || face_w < 170.0;
    let tiny_vu = face_w < 95.0 || face.height() / c.scale < 55.0;
    painter.rect_filled(face, c.s(1.0), face_color);
    // Warm edge shading like an incandescent meter lamp.
    painter.rect_stroke(
        face.shrink(c.s(1.5)),
        c.s(1.0),
        Stroke::new(c.s(2.0), Color32::from_rgba_unmultiplied(120, 82, 32, 26)),
        egui::StrokeKind::Inside,
    );
    let pivot = egui::pos2(face.center().x, face.bottom() - face.height() * 0.10);
    let radius = (face.width() * 0.43).min(face.height() * 0.78);
    let start = -std::f32::consts::FRAC_PI_2 - 0.82;
    let end = -std::f32::consts::FRAC_PI_2 + 0.82;
    let angle_for = |vu_db: f32| {
        let t = ((vu_db + 20.0) / 23.0).clamp(0.0, 1.0);
        start + (end - start) * t
    };
    let arc_points = |from: f32, to: f32| -> Vec<Pos2> {
        (0..=32)
            .map(|step| {
                let angle = from + (to - from) * step as f32 / 32.0;
                egui::pos2(
                    pivot.x + angle.cos() * radius,
                    pivot.y + angle.sin() * radius,
                )
            })
            .collect()
    };
    let red = Color32::from_rgb(176, 50, 34);
    painter.add(egui::Shape::line(
        arc_points(start, end),
        Stroke::new(c.stroke(if compact { 1.0 } else { 1.4 }), ink),
    ));
    painter.add(egui::Shape::line(
        arc_points(angle_for(0.0), angle_for(3.0)),
        Stroke::new(c.stroke(if compact { 2.0 } else { 2.8 }), red),
    ));
    let major: &[(f32, &str)] = if compact {
        &[
            (-20.0, "-20"),
            (-10.0, "-10"),
            (-5.0, "-5"),
            (0.0, "0"),
            (3.0, "+3"),
        ]
    } else {
        &[
            (-20.0, "-20"),
            (-10.0, "-10"),
            (-7.0, "-7"),
            (-5.0, "-5"),
            (-3.0, "-3"),
            (-1.0, "-1"),
            (0.0, "0"),
            (1.0, "+1"),
            (2.0, "+2"),
            (3.0, "+3"),
        ]
    };
    let label_size = (face.width() / c.scale * 0.052).clamp(4.2, 7.4);
    for &(vu, label) in major {
        let angle = angle_for(vu);
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [pivot + dir * (radius - c.s(4.5)), pivot + dir * radius],
            Stroke::new(c.stroke(if compact { 0.8 } else { 1.1 }), ink),
        );
        let show_label = if !compact {
            true
        } else if tiny_vu {
            matches!(vu, 0.0)
        } else {
            matches!(vu, -10.0 | 0.0)
        };
        if show_label {
            painter.text(
                pivot + dir * (radius - c.s(13.5)),
                Align2::CENTER_CENTER,
                label,
                c.font_small(label_size),
                ink,
            );
        }
    }
    let minor = [-15.0f32, -12.0, -8.0, -6.0, -4.0, -2.0, -0.5, 0.5, 1.5, 2.5];
    for vu in minor {
        let angle = angle_for(vu);
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [pivot + dir * (radius - c.s(2.5)), pivot + dir * radius],
            Stroke::new(c.stroke(0.8), ink),
        );
    }
    if let Some(title) = title {
        painter.text(
            egui::pos2(
                face.center().x,
                face.top() + (face.height() * 0.12).max(c.s(6.5)),
            ),
            Align2::CENTER_CENTER,
            title,
            c.font_small(label_size),
            ink,
        );
    }
    if let Some(footer) = footer {
        painter.text(
            egui::pos2(
                face.center().x,
                face.bottom() - (face.height() * 0.12).max(c.s(6.0)),
            ),
            Align2::CENTER_CENTER,
            footer,
            c.font_small(label_size * 0.85),
            ink,
        );
    }
    for &level in levels {
        let vu_db = 20.0 * level.max(1e-5).log10() + 12.0;
        let angle = angle_for(vu_db);
        let tip = pivot + egui::vec2(angle.cos(), angle.sin()) * (radius - c.s(1.5));
        painter.line_segment(
            [pivot, tip],
            Stroke::new(c.stroke(if compact { 1.1 } else { 1.5 }), needle_color),
        );
    }
    painter.circle_filled(pivot, c.s(if compact { 2.6 } else { 3.4 }), ink);
    painter.circle_filled(pivot, c.s(if compact { 0.9 } else { 1.2 }), face_color);
    painter.line_segment(
        [
            egui::pos2(
                face.left() + face.width() * 0.08,
                face.top() + face.height() * 0.16,
            ),
            egui::pos2(
                face.left() + face.width() * 0.42,
                face.top() + face.height() * 0.09,
            ),
        ],
        Stroke::new(
            c.stroke(if compact { 0.8 } else { 1.4 }),
            Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        ),
    );
}

pub(super) fn hw_gr_face(painter: &egui::Painter, c: HwCanvas, face: Rect, reduction_db: f32) {
    painter.rect_filled(face, c.s(1.0), Color32::from_rgb(18, 18, 18));
    let ink = Color32::from_rgb(232, 232, 228);
    let pivot = egui::pos2(face.center().x, face.bottom() - face.height() * 0.08);
    let radius = (face.width() * 0.42).min(face.height() * 0.84);
    let start = -std::f32::consts::FRAC_PI_2 - 0.84;
    let end = -std::f32::consts::FRAC_PI_2 + 0.84;
    let angle_for = |db: f32| start + (end - start) * (db / 20.0).clamp(0.0, 1.0);
    let arc: Vec<Pos2> = (0..=32)
        .map(|step| {
            let angle = start + (end - start) * step as f32 / 32.0;
            egui::pos2(
                pivot.x + angle.cos() * radius,
                pivot.y + angle.sin() * radius,
            )
        })
        .collect();
    painter.add(egui::Shape::line(arc, Stroke::new(c.stroke(1.2), ink)));
    for (db, label) in [
        (0.0, "0"),
        (4.0, "4"),
        (8.0, "8"),
        (12.0, "12"),
        (16.0, "16"),
        (20.0, "20"),
    ] {
        let angle = angle_for(db);
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [pivot + dir * (radius - c.s(4.0)), pivot + dir * radius],
            Stroke::new(c.stroke(1.0), ink),
        );
        painter.text(
            pivot + dir * (radius - c.s(13.0)),
            Align2::CENTER_CENTER,
            label,
            c.font_small(7.0),
            ink,
        );
    }
    let angle = angle_for(reduction_db);
    let tip = pivot + egui::vec2(angle.cos(), angle.sin()) * (radius - c.s(2.0));
    painter.line_segment([pivot, tip], Stroke::new(c.stroke(1.4), ink));
    painter.circle_filled(pivot, c.s(2.8), Color32::from_rgb(30, 30, 30));
    painter.circle_filled(pivot, c.s(0.9), ink);
    painter.text(
        egui::pos2(face.center().x, face.top() + face.height() * 0.58),
        Align2::CENTER_CENTER,
        "dB",
        c.font_small(6.6),
        ink,
    );
    painter.text(
        egui::pos2(face.center().x, face.top() + face.height() * 0.74),
        Align2::CENTER_CENTER,
        "COMPRESSION",
        c.font_small(5.6),
        ink,
    );
}

// ---------------------------------------------------------------------------
// Vintage Pack 1 editor entry point
// ---------------------------------------------------------------------------

pub(super) fn stock_vintage_editor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let theme = hw_theme(info.id);
    hw_nameplate(ui, w, info, theme, width);
    ui.add_space(5.0);
    vintage_preset_strip(ui, w, info, theme, width);
    ui.add_space(5.0);
    let (vu_l, vu_r) = hw_update_vu(ui, w);
    match info.id {
        "dc-tape" => vintage_tape_ui(ui, w, info, width, vu_l, vu_r),
        "dc-valve" => vintage_valve_ui(ui, w, info, width, vu_l, vu_r),
        "dc-opto" => vintage_opto_ui(ui, w, info, width, vu_l, vu_r),
        "dc-fet" => vintage_fet_ui(ui, w, info, width, vu_l, vu_r),
        "dc-bus-comp" => vintage_bus_ui(ui, w, info, width),
        "dc-spring" => vintage_spring_ui(ui, w, info, width, vu_l, vu_r),
        "dc-space-echo" => vintage_echo_ui(ui, w, info, width, vu_l, vu_r),
        "dc-rotary" => vintage_rotary_ui(ui, w, info, width, vu_l, vu_r),
        "dc-plate" => vintage_plate_ui(ui, w, info, width, vu_l, vu_r),
        "dc-vari-mu" => vintage_vari_mu_ui(ui, w, info, width, vu_l, vu_r),
        "dc-tube-eq" => vintage_tube_eq_ui(ui, w, info, width, vu_l, vu_r),
        "dc-dimension" => vintage_dimension_ui(ui, w, info, width, vu_l, vu_r),
        "dc-master-eq" => vintage_master_eq_ui(ui, w, info, width),
        "dc-digital-reverb" => vintage_digital_reverb_ui(ui, w, info, width),
        "dc-harmonizer" => vintage_harmonizer_ui(ui, w, info, width),
        "dc-digital-delay" => vintage_digital_delay_ui(ui, w, info, width),
        "dc-console-pre" => vintage_console_pre_ui(ui, w, info, width),
        "dc-vca-comp" => vintage_vca_comp_ui(ui, w, info, width, vu_l, vu_r),
        "dc-bbd-flanger" => vintage_flanger_ui(ui, w, info, width),
        "dc-drawmer-gate" => vintage_gate_ui(ui, w, info, width, vu_l, vu_r),
        "dc-drum-echo" => vintage_drum_echo_ui(ui, w, info, width),
        "dc-cassette" => vintage_cassette_ui(ui, w, info, width, vu_l, vu_r),
        "dc-graphic-eq" => vintage_graphic_eq_ui(ui, w, info, width),
        "dc-diode-comp" => vintage_diode_comp_ui(ui, w, info, width, vu_l, vu_r),
        "dc-exciter" => vintage_exciter_ui(ui, w, info, width, vu_l, vu_r),
        "dc-subharmonic" => vintage_subharmonic_ui(ui, w, info, width),
        "dc-transient-designer" => vintage_transient_ui(ui, w, info, width),
        "dc-omnipressor" => vintage_omnipressor_ui(ui, w, info, width, vu_l, vu_r),
        _ => {}
    }
    ui.add_space(5.0);
}

// ---------------------------------------------------------------------------
// Reel-to-reel tape deck
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn hw_draw_reel(
    painter: &egui::Painter,
    c: HwCanvas,
    cx: f32,
    cy: f32,
    radius: f32,
    phase: f32,
    pack_radius: f32,
    right_reel: bool,
) {
    let center = c.p(cx, cy);
    let r = c.s(radius);
    let pack = c.s(radius * pack_radius);
    // Tape pack.
    painter.circle_filled(center, pack, Color32::from_rgb(82, 56, 32));
    for ring in 1..=5 {
        painter.circle_stroke(
            center,
            pack * ring as f32 / 5.5,
            Stroke::new(c.stroke(0.8), Color32::from_rgb(58, 38, 20)),
        );
    }
    // Reel flange.
    painter.circle_filled(
        center + egui::vec2(c.s(2.5), c.s(3.0)),
        r + c.s(1.5),
        Color32::from_rgba_unmultiplied(0, 0, 0, 80),
    );
    painter.circle_filled(center, r, Color32::from_rgb(197, 178, 122));
    painter.circle_stroke(
        center,
        r,
        Stroke::new(c.stroke(1.6), Color32::from_rgb(228, 212, 158)),
    );
    painter.circle_stroke(
        center,
        r * 0.955,
        Stroke::new(c.stroke(1.0), Color32::from_rgb(160, 142, 92)),
    );
    for line in 0..56 {
        let angle = line as f32 * std::f32::consts::TAU / 56.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        let color = if line % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 250, 220, 26)
        } else {
            Color32::from_rgba_unmultiplied(92, 74, 34, 20)
        };
        painter.line_segment(
            [center + dir * (r * 0.58), center + dir * (r * 0.95)],
            Stroke::new(c.stroke(0.8), color),
        );
    }
    // Three rounded cutouts showing the tape pack behind the flange.
    for index in 0..3 {
        let angle = phase + index as f32 * std::f32::consts::TAU / 3.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        let cut_center = center + dir * (r * 0.63);
        let show_tape = !right_reel || index == 0;
        let fill = if show_tape {
            Color32::from_rgb(82, 55, 30)
        } else {
            Color32::from_rgb(26, 26, 25)
        };
        let half_w = r * 0.27;
        let half_h = r * 0.15;
        hw_rot_rounded_rect(
            painter,
            cut_center,
            half_w,
            half_h,
            half_h * 0.55,
            angle,
            fill,
            Stroke::new(c.stroke(1.1), Color32::from_rgb(164, 146, 94)),
        );
        if show_tape {
            for stripe in -1..=1 {
                let offset = stripe as f32 * half_h * 0.45;
                let local = egui::vec2(-half_w * 0.55, offset);
                let p1 = cut_center
                    + egui::vec2(
                        local.x * angle.cos() - local.y * angle.sin(),
                        local.x * angle.sin() + local.y * angle.cos(),
                    );
                let local2 = egui::vec2(half_w * 0.55, offset);
                let p2 = cut_center
                    + egui::vec2(
                        local2.x * angle.cos() - local2.y * angle.sin(),
                        local2.x * angle.sin() + local2.y * angle.cos(),
                    );
                painter.line_segment(
                    [p1, p2],
                    Stroke::new(c.stroke(1.0), Color32::from_rgb(54, 35, 18)),
                );
            }
        }
    }
    // Hub with three lugs.
    painter.circle_filled(center, r * 0.19, Color32::from_rgb(24, 24, 23));
    painter.circle_stroke(
        center,
        r * 0.19,
        Stroke::new(c.stroke(1.2), Color32::from_rgb(74, 72, 66)),
    );
    for index in 0..3 {
        let angle = phase + index as f32 * std::f32::consts::TAU / 3.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        let lug = center + dir * (r * 0.15);
        hw_rot_rounded_rect(
            painter,
            lug,
            r * 0.07,
            r * 0.045,
            r * 0.02,
            angle,
            Color32::from_rgb(20, 20, 19),
            Stroke::new(c.stroke(0.8), Color32::from_rgb(54, 52, 48)),
        );
    }
    for index in 0..3 {
        let angle = phase + 0.7 + index as f32 * std::f32::consts::TAU / 3.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        let screw = center + dir * (r * 0.27);
        painter.circle_filled(screw, r * 0.028, Color32::from_rgb(196, 174, 112));
        painter.circle_filled(screw, r * 0.012, Color32::from_rgb(72, 58, 30));
    }
    painter.circle_filled(center, r * 0.065, Color32::from_rgb(188, 184, 172));
    painter.circle_stroke(
        center,
        r * 0.065,
        Stroke::new(c.stroke(0.8), Color32::from_rgb(58, 56, 50)),
    );
    painter.circle_filled(center, r * 0.026, Color32::from_rgb(38, 36, 32));
    painter.line_segment(
        [
            center + egui::vec2(-r * 0.74, -r * 0.48),
            center + egui::vec2(-r * 0.38, -r * 0.78),
        ],
        Stroke::new(
            c.stroke(1.4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 58),
        ),
    );
}

/// Advances the reel phase by a smoothed angular speed. Multiplying absolute
/// time by the current meter level (the old formula) made the reels jump and
/// appear to spin wildly whenever the level changed.
fn advance_tape_reel(phase: &mut f32, speed: &mut f32, last_time: &mut f64, now: f64, level: f32) {
    let dt = if *last_time < 0.0 || now < *last_time {
        1.0 / 60.0
    } else {
        (now - *last_time).clamp(0.0, 0.1)
    };
    *last_time = now;
    let dt = dt as f32;
    let target = 0.35 + level.clamp(0.0, 1.0) * 0.75;
    let blend = 1.0 - (-dt / 0.35).exp();
    *speed += (target - *speed) * blend;
    *phase = (*phase + *speed * dt).rem_euclid(std::f32::consts::TAU);
}

fn vintage_tape_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 418.0);
    let wood = Color32::from_rgb(92, 58, 34);
    let wood_dark = Color32::from_rgb(52, 31, 18);
    hw_wood_fill(&painter, c, 0.0, 0.0, 16.0, 418.0, wood, wood_dark, true);
    hw_wood_fill(&painter, c, 504.0, 0.0, 16.0, 418.0, wood, wood_dark, true);
    hw_line(
        &painter,
        c,
        15.5,
        0.0,
        15.5,
        418.0,
        1.0,
        Color32::from_rgb(32, 20, 12),
    );
    hw_line(
        &painter,
        c,
        504.5,
        0.0,
        504.5,
        418.0,
        1.0,
        Color32::from_rgb(32, 20, 12),
    );

    // Upper reel deck: only the top halves of the reels are visible; the
    // lower halves stay behind the silver trim and control panel.
    hw_box(
        &painter,
        c,
        16.0,
        0.0,
        488.0,
        124.0,
        0.0,
        Color32::from_rgb(22, 22, 21),
        None,
    );
    for index in 0..20 {
        let y = 3.0 + index as f32 * 6.0;
        hw_line(
            &painter,
            c,
            18.0,
            y,
            502.0,
            y,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 6),
        );
    }
    // Centre head block peeking between the reels at the cut line.
    hw_box(
        &painter,
        c,
        242.0,
        88.0,
        36.0,
        36.0,
        2.0,
        Color32::from_rgb(16, 16, 15),
        Some((Color32::from_rgb(66, 66, 62), 1.0)),
    );
    hw_label(
        &painter,
        c,
        260.0,
        104.0,
        Align2::CENTER_CENTER,
        "DC",
        6.4,
        Color32::from_rgb(190, 186, 172),
    );
    for x in [253.0, 267.0] {
        hw_screw(
            &painter,
            c,
            x,
            115.0,
            1.7,
            Color32::from_rgb(96, 94, 86),
            Color32::from_rgb(34, 34, 30),
            0.5,
        );
    }

    let now = ui.input(|input| input.time);
    advance_tape_reel(
        &mut w.reel_phase,
        &mut w.reel_speed,
        &mut w.reel_time,
        now,
        vu_l.max(vu_r),
    );
    let spin = w.reel_phase;
    // The smaller right-hand pack turns faster at the same tape speed.
    let right_spin = (spin * (0.57 / 0.45) + 0.6).rem_euclid(std::f32::consts::TAU);
    let reel_clip = c.rect(16.0, 0.0, 488.0, 124.0);
    let reel_painter = painter.with_clip_rect(reel_clip);
    hw_draw_reel(&reel_painter, c, 142.0, 124.0, 108.0, spin, 0.57, false);
    hw_draw_reel(
        &reel_painter,
        c,
        378.0,
        124.0,
        108.0,
        right_spin,
        0.45,
        true,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
    hw_line(
        &painter,
        c,
        16.0,
        123.5,
        504.0,
        123.5,
        1.2,
        Color32::from_rgb(10, 10, 9),
    );

    // Brushed silver trim strip with the model badge.
    hw_brushed(
        &painter,
        c,
        16.0,
        124.0,
        488.0,
        30.0,
        Color32::from_rgb(204, 203, 196),
        true,
        15,
        14,
    );
    hw_line(
        &painter,
        c,
        16.0,
        124.5,
        504.0,
        124.5,
        1.2,
        Color32::from_rgb(242, 241, 232),
    );
    hw_line(
        &painter,
        c,
        16.0,
        153.5,
        504.0,
        153.5,
        1.2,
        Color32::from_rgb(112, 111, 106),
    );
    hw_label(
        &painter,
        c,
        28.0,
        139.0,
        Align2::LEFT_CENTER,
        "DONTREECRAB  ·  STEREO TAPE RECORDER",
        6.8,
        Color32::from_rgb(36, 36, 33),
    );
    hw_box(
        &painter,
        c,
        326.0,
        128.0,
        168.0,
        22.0,
        2.0,
        Color32::from_rgb(26, 26, 25),
        Some((Color32::from_rgb(98, 98, 94), 1.0)),
    );
    hw_label(
        &painter,
        c,
        410.0,
        139.0,
        Align2::CENTER_CENTER,
        "DCVA WOBBLEREEL 707",
        9.0,
        Color32::from_rgb(244, 240, 228),
    );

    // Dark control panel.
    hw_box(
        &painter,
        c,
        16.0,
        154.0,
        488.0,
        250.0,
        0.0,
        Color32::from_rgb(48, 48, 45),
        None,
    );
    for index in 0..30 {
        let x = 22.0 + index as f32 * 16.0;
        hw_line(
            &painter,
            c,
            x,
            156.0,
            x,
            402.0,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 5),
        );
    }
    hw_line(
        &painter,
        c,
        16.0,
        154.5,
        504.0,
        154.5,
        1.0,
        Color32::from_rgb(16, 16, 15),
    );
    hw_line(
        &painter,
        c,
        16.0,
        403.5,
        504.0,
        403.5,
        1.0,
        Color32::from_rgb(84, 84, 80),
    );

    // Transport buttons.
    let labels = ["REC", "PLAY", "FF", "REW", "STOP"];
    for (index, label) in labels.iter().enumerate() {
        let x = 30.0 + index as f32 * 22.0;
        let is_rec = index == 0;
        hw_box(
            &painter,
            c,
            x,
            168.0,
            16.0,
            20.0,
            1.5,
            if is_rec {
                Color32::from_rgb(188, 60, 44)
            } else {
                Color32::from_rgb(20, 20, 19)
            },
            Some((Color32::from_rgb(104, 102, 96), 1.0)),
        );
        hw_line(
            &painter,
            c,
            x + 2.0,
            170.0,
            x + 14.0,
            170.0,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 55),
        );
        hw_label(
            &painter,
            c,
            x + 8.0,
            161.0,
            Align2::CENTER_CENTER,
            label,
            6.0,
            Color32::from_rgb(232, 226, 212),
        );
    }
    hw_box(
        &painter,
        c,
        160.0,
        168.0,
        80.0,
        18.0,
        2.0,
        Color32::from_rgb(24, 24, 23),
        Some((Color32::from_rgb(90, 90, 86), 1.0)),
    );
    hw_label(
        &painter,
        c,
        200.0,
        177.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        6.8,
        Color32::from_rgb(224, 220, 206),
    );

    // Twin VU meters and record lamp.
    hw_box(
        &painter,
        c,
        282.0,
        164.0,
        136.0,
        36.0,
        2.0,
        Color32::from_rgb(20, 20, 19),
        Some((Color32::from_rgb(102, 100, 94), 1.1)),
    );
    for (index, level) in [vu_l, vu_r].into_iter().enumerate() {
        let face = c.rect(286.0 + index as f32 * 66.0, 168.0, 62.0, 28.0);
        hw_vu_face(
            &painter,
            c,
            face,
            &[level],
            Color32::from_rgb(240, 222, 178),
            Color32::from_rgb(52, 42, 28),
            Color32::from_rgb(184, 50, 34),
            None,
            None,
            true,
        );
    }
    let led = c.p(434.0, 176.0);
    painter.circle_filled(
        led,
        c.s(9.0),
        Color32::from_rgba_unmultiplied(255, 74, 44, 50),
    );
    painter.circle_filled(led, c.s(4.8), Color32::from_rgb(232, 70, 46));
    painter.circle_filled(
        led + egui::vec2(-c.s(1.4), -c.s(1.4)),
        c.s(1.6),
        Color32::from_rgb(255, 224, 194),
    );
    hw_label(
        &painter,
        c,
        434.0,
        190.0,
        Align2::CENTER_CENTER,
        "REC",
        6.0,
        Color32::from_rgb(228, 222, 208),
    );

    // Eight large, high-contrast hardware knobs in two rows of four.
    let tick = Color32::from_rgb(218, 212, 198);
    let label = Color32::from_rgb(246, 240, 226);
    let pointer = Color32::from_rgb(20, 20, 18);
    let value = Color32::from_rgb(236, 208, 140);
    let row1 = [0usize, 1, 2, 3];
    let row2 = [4usize, 5, 6, 7];
    let centers = [72.0f32, 156.0, 364.0, 448.0];
    for (indices, cy, label_y) in [(&row1, 238.0f32, 271.0f32), (&row2, 305.0f32, 338.0f32)] {
        for (index, cx) in centers.iter().enumerate() {
            let param_index = indices[index];
            let opts = KnobOpts {
                tick_count: 11,
                label_y: Some(label_y),
                label_size: 8.2,
                value_color: value,
                ..KnobOpts::new(
                    param_index,
                    *cx,
                    cy,
                    18.0,
                    25.0,
                    KnobKind::RevoxSilver,
                    tick,
                    label,
                    pointer,
                )
            };
            hw_knob_widget(ui, w, info, c, &painter, &opts);
        }
    }

    // Oversampling selector.
    hw_label(
        &painter,
        c,
        260.0,
        362.0,
        Align2::CENTER_CENTER,
        "OVERSAMPLING",
        6.8,
        Color32::from_rgb(214, 208, 194),
    );
    let param = &info.params[8];
    let current = w.values.get(8).copied().unwrap_or(param.default).round() as usize;
    for (option, option_label) in param.options.iter().enumerate() {
        let rect = c.rect(185.0 + option as f32 * 52.0, 370.0, 46.0, 22.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("tape_os", option)),
            egui::Sense::click(),
        );
        let active = current == option;
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fill = if active {
            Color32::from_rgb(192, 156, 84)
        } else if hovered {
            Color32::from_rgb(64, 62, 57)
        } else {
            Color32::from_rgb(30, 30, 28)
        };
        painter.rect_filled(rect, c.s(2.0), fill);
        painter.rect_stroke(
            rect,
            c.s(2.0),
            Stroke::new(
                c.stroke(1.1),
                if active {
                    Color32::from_rgb(238, 214, 150)
                } else {
                    Color32::from_rgb(112, 108, 98)
                },
            ),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr(option_label),
            c.font(7.2),
            if active {
                Color32::from_rgb(26, 20, 10)
            } else {
                Color32::from_rgb(236, 230, 214)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 8, option as f32);
        }
    }

    // Bottom trim.
    hw_brushed(
        &painter,
        c,
        16.0,
        404.0,
        488.0,
        14.0,
        Color32::from_rgb(180, 179, 172),
        true,
        5,
        12,
    );
    hw_line(
        &painter,
        c,
        16.0,
        404.5,
        504.0,
        404.5,
        1.0,
        Color32::from_rgb(226, 225, 216),
    );
}

// ---------------------------------------------------------------------------
// 500-series tube preamp module
// ---------------------------------------------------------------------------

fn vintage_valve_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 470.0);
    hw_wood_fill(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        470.0,
        Color32::from_rgb(92, 46, 28),
        Color32::from_rgb(46, 21, 12),
        true,
    );
    for index in 0..10 {
        let x = 18.0 + index as f32 * 54.0;
        hw_line(
            &painter,
            c,
            x,
            0.0,
            x + (hw_hash(index) - 0.5) * 10.0,
            470.0,
            1.0,
            Color32::from_rgba_unmultiplied(255, 196, 146, 9),
        );
    }
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        470.0,
        0.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(30, 16, 10), 1.2)),
    );

    // Silver module frame.
    hw_brushed(
        &painter,
        c,
        117.0,
        6.0,
        286.0,
        458.0,
        Color32::from_rgb(188, 189, 184),
        false,
        26,
        12,
    );
    hw_box(
        &painter,
        c,
        117.0,
        6.0,
        286.0,
        458.0,
        3.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(96, 98, 93), 1.3)),
    );
    hw_line(
        &painter,
        c,
        118.0,
        7.0,
        402.0,
        7.0,
        1.0,
        Color32::from_rgb(238, 239, 232),
    );
    hw_line(
        &painter,
        c,
        118.0,
        463.0,
        402.0,
        463.0,
        1.0,
        Color32::from_rgb(108, 110, 104),
    );

    // Top strip with model and working power switch.
    let power_param = &info.params[7];
    let power_value = w.values.get(7).copied().unwrap_or(power_param.default);
    let power_on = power_value.round() >= 1.0;
    let off_color = if power_on {
        Color32::from_rgb(74, 75, 70)
    } else {
        Color32::from_rgb(176, 44, 32)
    };
    let on_color = if power_on {
        Color32::from_rgb(176, 44, 32)
    } else {
        Color32::from_rgb(74, 75, 70)
    };
    hw_label(
        &painter,
        c,
        132.0,
        20.0,
        Align2::LEFT_CENTER,
        "TUBE PREAMPLIFIER",
        6.2,
        Color32::from_rgb(34, 35, 32),
    );
    hw_label(
        &painter,
        c,
        396.0,
        14.0,
        Align2::RIGHT_CENTER,
        "DCVA",
        5.2,
        Color32::from_rgb(26, 27, 24),
    );
    hw_label(
        &painter,
        c,
        396.0,
        27.0,
        Align2::RIGHT_CENTER,
        "GLASSBOTTLE 6L6",
        5.6,
        Color32::from_rgb(26, 27, 24),
    );
    hw_label(
        &painter,
        c,
        246.0,
        20.0,
        Align2::RIGHT_CENTER,
        "OFF",
        6.4,
        off_color,
    );
    hw_label(
        &painter,
        c,
        274.0,
        20.0,
        Align2::LEFT_CENTER,
        "ON",
        6.4,
        on_color,
    );
    let power_rect = c.rect(240.0, 6.0, 40.0, 28.0);
    let power_response = ui.interact(
        power_rect,
        ui.scope_id().with(("valve_power", info.id)),
        egui::Sense::click(),
    );
    if power_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let toggle = c.p(260.0, 20.0);
    if power_response.hovered() {
        painter.circle_stroke(
            toggle,
            c.s(9.0),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(176, 44, 32, 130),
            ),
        );
    }
    painter.circle_filled(
        toggle + egui::vec2(c.s(0.7), c.s(1.0)),
        c.s(6.0),
        Color32::from_rgba_unmultiplied(0, 0, 0, 45),
    );
    painter.circle_filled(toggle, c.s(5.2), Color32::from_rgb(148, 150, 144));
    painter.circle_stroke(
        toggle,
        c.s(5.2),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(72, 74, 70)),
    );
    painter.circle_filled(toggle, c.s(3.4), Color32::from_rgb(108, 110, 104));
    let tip = if power_on {
        toggle + egui::vec2(c.s(6.8), -c.s(2.6))
    } else {
        toggle + egui::vec2(-c.s(6.8), -c.s(2.6))
    };
    painter.line_segment(
        [toggle, tip],
        Stroke::new(c.stroke(2.4), Color32::from_rgb(214, 215, 208)),
    );
    painter.line_segment(
        [
            toggle + egui::vec2(if power_on { c.s(1.0) } else { -c.s(1.0) }, -c.s(0.4)),
            tip,
        ],
        Stroke::new(c.stroke(0.9), Color32::from_rgb(246, 246, 238)),
    );
    painter.circle_filled(tip, c.s(1.7), Color32::from_rgb(230, 230, 222));
    if power_response.clicked() {
        let next = if power_on { 0.0 } else { 1.0 };
        hw_apply_value(w, info, 7, next);
    }
    if power_response.hovered() {
        let option = power_param
            .options
            .get(power_value.round().max(0.0) as usize)
            .copied()
            .unwrap_or("");
        power_response.on_hover_text(format!("{}: {}", tr(power_param.name), tr(option)));
    }

    // Black front panel.
    hw_box(
        &painter,
        c,
        127.0,
        34.0,
        266.0,
        400.0,
        2.0,
        Color32::from_rgb(18, 18, 18),
        Some((Color32::from_rgb(148, 150, 144), 0.9)),
    );
    hw_line(
        &painter,
        c,
        128.0,
        35.0,
        392.0,
        35.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 22),
    );
    hw_line(
        &painter,
        c,
        127.0,
        228.0,
        393.0,
        228.0,
        1.1,
        Color32::from_rgb(154, 156, 150),
    );
    for index in 0..16 {
        let x = 132.0 + index as f32 * 16.0;
        hw_line(
            &painter,
            c,
            x,
            38.0,
            x,
            430.0,
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 5),
        );
    }

    let tick = Color32::from_rgb(222, 222, 214);
    let label = Color32::from_rgb(246, 242, 232);
    let pointer = Color32::from_rgb(244, 242, 234);
    let value = Color32::from_rgb(236, 164, 100);

    // Upper section: Drive, diamond emblem, Bias/Warmth, Presence/Mix.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            scale_labels: &[(0.0, "0"), (0.5, "18"), (1.0, "36")],
            label_y: Some(86.0),
            label_size: 7.2,
            value_color: value,
            ..KnobOpts::new(
                0,
                260.0,
                56.0,
                11.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let diamond = vec![
        c.p(260.0, 97.0),
        c.p(272.0, 108.0),
        c.p(260.0, 119.0),
        c.p(248.0, 108.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        diamond,
        Color32::from_rgb(18, 18, 18),
        Stroke::new(c.stroke(1.1), Color32::from_rgb(204, 206, 198)),
    ));
    hw_label(
        &painter,
        c,
        260.0,
        108.0,
        Align2::CENTER_CENTER,
        "DC",
        7.0,
        Color32::from_rgb(236, 236, 228),
    );
    hw_label(
        &painter,
        c,
        278.0,
        108.0,
        Align2::LEFT_CENTER,
        "AUDIO",
        6.2,
        Color32::from_rgb(184, 184, 176),
    );

    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            label_y: Some(158.0),
            label_size: 6.4,
            value_color: value,
            ..KnobOpts::new(
                1,
                204.0,
                140.0,
                9.5,
                14.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            label_y: Some(158.0),
            label_size: 6.4,
            value_color: value,
            ..KnobOpts::new(
                2,
                316.0,
                140.0,
                9.5,
                14.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            scale_labels: &[(0.0, "0"), (0.5, "50"), (1.0, "100")],
            label_y: Some(222.0),
            label_size: 7.2,
            value_color: value,
            ..KnobOpts::new(
                3,
                206.0,
                192.0,
                15.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            scale_labels: &[(0.0, "0"), (0.5, "50"), (1.0, "100")],
            label_y: Some(222.0),
            label_size: 7.2,
            value_color: value,
            ..KnobOpts::new(
                5,
                314.0,
                192.0,
                15.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Lower section: oversampling switches, big Output knob, small VU meter.
    hw_label(
        &painter,
        c,
        260.0,
        238.0,
        Align2::CENTER_CENTER,
        "OVERSAMPLING",
        6.8,
        Color32::from_rgb(186, 186, 178),
    );
    let param = &info.params[6];
    let current = w.values.get(6).copied().unwrap_or(param.default).round() as usize;
    for (option, option_label) in param.options.iter().enumerate() {
        let cx = 212.0 + option as f32 * 48.0;
        let rect = c.rect(cx - 13.0, 240.0, 26.0, 24.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("valve_os", option)),
            egui::Sense::click(),
        );
        let active = current == option;
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let center = c.p(cx, 251.0);
        if active {
            painter.circle_filled(
                center,
                c.s(9.2),
                Color32::from_rgba_unmultiplied(232, 146, 70, 50),
            );
        }
        painter.circle_filled(center, c.s(7.0), Color32::from_rgb(32, 32, 30));
        painter.circle_stroke(
            center,
            c.s(7.0),
            Stroke::new(
                c.stroke(1.1),
                if active {
                    Color32::from_rgb(240, 174, 104)
                } else {
                    Color32::from_rgb(142, 142, 134)
                },
            ),
        );
        painter.line_segment(
            [center, center + egui::vec2(0.0, -c.s(5.0))],
            Stroke::new(
                c.stroke(1.7),
                if active {
                    Color32::from_rgb(248, 190, 118)
                } else {
                    Color32::from_rgb(124, 124, 116)
                },
            ),
        );
        painter.text(
            c.p(cx, 264.0),
            Align2::CENTER_CENTER,
            tr(option_label),
            c.font(6.4),
            if active {
                Color32::from_rgb(244, 176, 106)
            } else {
                Color32::from_rgb(184, 184, 176)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 6, option as f32);
        }
    }
    let big_labels = [
        (0.0, "0"),
        (0.2, "2"),
        (0.4, "4"),
        (0.6, "6"),
        (0.8, "8"),
        (1.0, "10"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            scale_labels: &big_labels,
            label_y: Some(368.0),
            label_size: 8.4,
            value_color: value,
            ..KnobOpts::new(
                4,
                260.0,
                318.0,
                29.0,
                40.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    // Compact VU meter at the bottom of the module.
    hw_box(
        &painter,
        c,
        188.0,
        382.0,
        144.0,
        46.0,
        2.0,
        Color32::from_rgb(28, 28, 27),
        Some((Color32::from_rgb(108, 108, 102), 1.1)),
    );
    hw_box(
        &painter,
        c,
        194.0,
        387.0,
        132.0,
        36.0,
        1.0,
        Color32::from_rgb(232, 212, 170),
        Some((Color32::from_rgb(92, 74, 46), 0.8)),
    );
    let face = c.rect(196.0, 389.0, 128.0, 32.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[vu_l.max(vu_r)],
        Color32::from_rgb(236, 216, 174),
        Color32::from_rgb(56, 44, 28),
        Color32::from_rgb(180, 52, 36),
        Some("VU"),
        None,
        true,
    );

    // Bottom strip.
    hw_label(
        &painter,
        c,
        260.0,
        449.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB AUDIO",
        7.8,
        Color32::from_rgb(38, 39, 36),
    );
    hw_screw(
        &painter,
        c,
        130.0,
        449.0,
        2.4,
        Color32::from_rgb(126, 128, 122),
        Color32::from_rgb(56, 58, 54),
        0.6,
    );
    hw_screw(
        &painter,
        c,
        390.0,
        449.0,
        2.4,
        Color32::from_rgb(126, 128, 122),
        Color32::from_rgb(56, 58, 54),
        0.6,
    );
}

// ---------------------------------------------------------------------------
// Optical leveling amplifier
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn hw_opto_toggle(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    param_index: usize,
    top_label: &str,
    bottom_label: &str,
) {
    let param = &info.params[param_index];
    let current = w.values.get(param_index).copied().unwrap_or(param.default);
    let up = current.round() >= 1.0;
    let rect = c.rect(x - 16.0, y - 22.0, 32.0, 44.0);
    let id = ui.scope_id().with(("opto_toggle", info.id, param_index));
    let response = ui.interact(rect, id, egui::Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let inactive = Color32::from_rgb(104, 104, 98);
    let active = Color32::from_rgb(166, 38, 30);
    let top_color = if up { active } else { inactive };
    let bottom_color = if up { inactive } else { active };
    hw_label(
        painter,
        c,
        x,
        y - 24.0,
        Align2::CENTER_CENTER,
        top_label,
        6.0,
        top_color,
    );
    hw_label(
        painter,
        c,
        x,
        y + 24.0,
        Align2::CENTER_CENTER,
        bottom_label,
        6.0,
        bottom_color,
    );
    let base = c.p(x, y);
    if response.hovered() {
        painter.circle_stroke(
            base,
            c.s(10.5),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(166, 38, 30, 120),
            ),
        );
    }
    painter.circle_filled(
        base + egui::vec2(c.s(0.8), c.s(1.2)),
        c.s(6.6),
        Color32::from_rgba_unmultiplied(0, 0, 0, 45),
    );
    painter.circle_filled(base, c.s(6.2), Color32::from_rgb(156, 156, 150));
    painter.circle_stroke(
        base,
        c.s(6.2),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(82, 82, 78)),
    );
    painter.circle_filled(base, c.s(4.4), Color32::from_rgb(112, 112, 106));
    painter.circle_filled(
        base + egui::vec2(-c.s(1.2), -c.s(1.4)),
        c.s(1.1),
        Color32::from_rgba_unmultiplied(255, 255, 255, 60),
    );
    let tip = if up {
        base + egui::vec2(c.s(2.0), -c.s(10.0))
    } else {
        base + egui::vec2(c.s(2.0), c.s(10.0))
    };
    painter.line_segment(
        [base, tip],
        Stroke::new(c.stroke(2.8), Color32::from_rgb(208, 208, 200)),
    );
    painter.line_segment(
        [
            base + egui::vec2(c.s(0.4), if up { -c.s(1.5) } else { c.s(1.5) }),
            tip,
        ],
        Stroke::new(c.stroke(1.0), Color32::from_rgb(244, 244, 236)),
    );
    painter.circle_filled(tip, c.s(1.8), Color32::from_rgb(224, 224, 216));
    if response.clicked() {
        let next = if up { 0.0 } else { 1.0 };
        hw_apply_value(w, info, param_index, next);
    }
    let option = param
        .options
        .get(current.round().max(0.0) as usize)
        .copied()
        .unwrap_or("");
    if response.hovered() {
        response.on_hover_text(format!("{}: {}", tr(param.name), tr(option)));
    }
}

fn vintage_opto_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 268.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        Color32::from_rgb(208, 208, 204),
        true,
        70,
        8,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        3.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(142, 142, 138), 1.3)),
    );
    hw_line(
        &painter,
        c,
        2.0,
        2.0,
        518.0,
        2.0,
        1.0,
        Color32::from_rgb(238, 238, 232),
    );
    hw_line(
        &painter,
        c,
        2.0,
        257.5,
        518.0,
        257.5,
        1.2,
        Color32::from_rgb(132, 132, 128),
    );
    hw_line(
        &painter,
        c,
        27.0,
        2.0,
        27.0,
        258.0,
        1.0,
        Color32::from_rgb(180, 180, 176),
    );
    hw_line(
        &painter,
        c,
        493.0,
        2.0,
        493.0,
        258.0,
        1.0,
        Color32::from_rgb(180, 180, 176),
    );
    // Rack ear slots.
    for x in [11.0f32, 503.0] {
        for y in [66.0f32, 164.0] {
            hw_box(
                &painter,
                c,
                x,
                y,
                7.0,
                26.0,
                3.5,
                Color32::from_rgb(132, 132, 128),
                Some((Color32::from_rgb(92, 92, 88), 1.0)),
            );
        }
    }
    for (x, y, angle) in [
        (38.0, 14.0, 0.4),
        (482.0, 14.0, 1.2),
        (38.0, 246.0, 2.1),
        (482.0, 246.0, 0.8),
        (168.0, 12.0, 0.3),
        (352.0, 12.0, 1.5),
        (168.0, 248.0, 2.4),
        (352.0, 248.0, 0.2),
        (260.0, 11.0, 1.0),
        (260.0, 249.0, 0.6),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.0,
            Color32::from_rgb(166, 166, 162),
            Color32::from_rgb(104, 104, 100),
            angle,
        );
    }

    // Branding and model plate.
    let red = Color32::from_rgb(182, 38, 32);
    hw_line(&painter, c, 42.0, 21.0, 238.0, 21.0, 1.0, red);
    hw_label(
        &painter,
        c,
        42.0,
        34.0,
        Align2::LEFT_CENTER,
        "DONTREECRAB",
        10.0,
        red,
    );
    hw_line(&painter, c, 42.0, 43.0, 146.0, 43.0, 1.1, red);
    hw_label(
        &painter,
        c,
        166.0,
        29.0,
        Align2::LEFT_CENTER,
        "LEVELING AMPLIFIER",
        5.0,
        Color32::from_rgb(46, 46, 43),
    );
    let model = format!("MODEL {}", info.name.to_uppercase());
    hw_label(
        &painter,
        c,
        166.0,
        39.0,
        Align2::LEFT_CENTER,
        &model,
        4.2,
        Color32::from_rgb(46, 46, 43),
    );

    // Large centre VU meter.
    hw_box(
        &painter,
        c,
        190.0,
        44.0,
        140.0,
        102.0,
        2.0,
        Color32::from_rgb(94, 94, 91),
        Some((Color32::from_rgb(58, 58, 55), 1.4)),
    );
    hw_box(
        &painter,
        c,
        196.0,
        50.0,
        128.0,
        90.0,
        1.5,
        Color32::from_rgb(68, 68, 66),
        Some((Color32::from_rgb(112, 112, 108), 0.9)),
    );
    hw_box(
        &painter,
        c,
        202.0,
        56.0,
        116.0,
        78.0,
        1.0,
        Color32::from_rgb(236, 212, 164),
        Some((Color32::from_rgb(108, 86, 54), 0.9)),
    );
    let face = c.rect(204.0, 58.0, 112.0, 74.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[vu_l.max(vu_r)],
        Color32::from_rgb(238, 214, 166),
        Color32::from_rgb(58, 44, 28),
        Color32::from_rgb(176, 46, 34),
        Some("VU LEVEL INDICATOR"),
        Some("DONTREECRAB"),
        false,
    );

    let tick = Color32::from_rgb(48, 48, 44);
    let label = Color32::from_rgb(34, 34, 31);
    let pointer = Color32::from_rgb(242, 238, 226);
    let value = Color32::from_rgb(166, 44, 34);
    let hundred = [
        (0.0, "0"),
        (0.2, "20"),
        (0.4, "40"),
        (0.6, "60"),
        (0.8, "80"),
        (1.0, "100"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 20,
            scale_labels: &hundred,
            label: Some("Gain"),
            label_y: Some(222.0),
            label_size: 7.2,
            value_color: value,
            ..KnobOpts::new(
                1,
                148.0,
                164.0,
                20.0,
                34.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 20,
            scale_labels: &hundred,
            label_y: Some(222.0),
            label_size: 7.2,
            value_color: value,
            ..KnobOpts::new(
                0,
                372.0,
                164.0,
                20.0,
                34.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Working metal toggle switches: Limit/Compress, Emphasis/Flat and Power.
    hw_opto_toggle(
        ui, w, info, c, &painter, 54.0, 156.0, 6, "LIMIT", "COMPRESS",
    );
    hw_opto_toggle(ui, w, info, c, &painter, 90.0, 156.0, 7, "EMPHASIS", "FLAT");
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            scale_labels: &[(0.0, "0"), (0.5, "50"), (1.0, "100")],
            label_y: Some(148.0),
            label_size: 6.3,
            value_color: value,
            ..KnobOpts::new(
                5,
                438.0,
                122.0,
                14.0,
                20.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_opto_toggle(ui, w, info, c, &painter, 438.0, 190.0, 8, "ON", "OFF");
    hw_label(
        &painter,
        c,
        438.0,
        224.0,
        Align2::CENTER_CENTER,
        "POWER",
        5.8,
        Color32::from_rgb(96, 96, 90),
    );

    hw_box(
        &painter,
        c,
        0.0,
        252.0,
        520.0,
        8.0,
        0.0,
        Color32::from_rgb(36, 36, 34),
        None,
    );
}

// ---------------------------------------------------------------------------
// FET peak limiter
// ---------------------------------------------------------------------------

fn hw_fet_meter_face(
    painter: &egui::Painter,
    c: HwCanvas,
    face: Rect,
    mode: usize,
    vu_l: f32,
    vu_r: f32,
    reduction_db: f32,
) {
    let cream = Color32::from_rgb(234, 216, 174);
    let ink = Color32::from_rgb(54, 42, 28);
    let red = Color32::from_rgb(176, 48, 34);
    match mode {
        0 => {
            // Gain-reduction scale on the cream meter.
            painter.rect_filled(face, c.s(1.0), cream);
            painter.rect_stroke(
                face.shrink(c.s(1.5)),
                c.s(1.0),
                Stroke::new(c.s(2.0), Color32::from_rgba_unmultiplied(120, 82, 32, 26)),
                egui::StrokeKind::Inside,
            );
            let pivot = egui::pos2(face.center().x, face.bottom() - face.height() * 0.09);
            let radius = (face.width() * 0.43).min(face.height() * 0.78);
            let start = -std::f32::consts::FRAC_PI_2 - 0.82;
            let end = -std::f32::consts::FRAC_PI_2 + 0.82;
            let angle_for = |db: f32| start + (end - start) * (db / 20.0).clamp(0.0, 1.0);
            let arc: Vec<Pos2> = (0..=32)
                .map(|step| {
                    let angle = start + (end - start) * step as f32 / 32.0;
                    egui::pos2(
                        pivot.x + angle.cos() * radius,
                        pivot.y + angle.sin() * radius,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(arc, Stroke::new(c.stroke(1.1), ink)));
            let red_arc: Vec<Pos2> = (0..=16)
                .map(|step| {
                    let angle =
                        angle_for(12.0) + (angle_for(20.0) - angle_for(12.0)) * step as f32 / 16.0;
                    egui::pos2(
                        pivot.x + angle.cos() * radius,
                        pivot.y + angle.sin() * radius,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(red_arc, Stroke::new(c.stroke(2.2), red)));
            for (db, label) in [
                (0.0, "0"),
                (4.0, "4"),
                (8.0, "8"),
                (12.0, "12"),
                (16.0, "16"),
                (20.0, "20"),
            ] {
                let angle = angle_for(db);
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [pivot + dir * (radius - c.s(4.0)), pivot + dir * radius],
                    Stroke::new(c.stroke(0.9), ink),
                );
                painter.text(
                    pivot + dir * (radius - c.s(12.5)),
                    Align2::CENTER_CENTER,
                    label,
                    c.font_small(5.2),
                    ink,
                );
            }
            painter.text(
                egui::pos2(face.center().x, face.top() + face.height() * 0.15),
                Align2::CENTER_CENTER,
                "GR",
                c.font_small(6.8),
                ink,
            );
            painter.text(
                egui::pos2(face.center().x, face.bottom() - face.height() * 0.13),
                Align2::CENTER_CENTER,
                "dB COMPRESSION",
                c.font_small(4.8),
                ink,
            );
            let angle = angle_for(reduction_db);
            let tip = pivot + egui::vec2(angle.cos(), angle.sin()) * (radius - c.s(1.5));
            painter.line_segment([pivot, tip], Stroke::new(c.stroke(1.3), red));
            painter.circle_filled(pivot, c.s(2.6), ink);
            painter.circle_filled(pivot, c.s(0.9), cream);
            painter.line_segment(
                [
                    egui::pos2(
                        face.left() + face.width() * 0.08,
                        face.top() + face.height() * 0.16,
                    ),
                    egui::pos2(
                        face.left() + face.width() * 0.42,
                        face.top() + face.height() * 0.09,
                    ),
                ],
                Stroke::new(
                    c.stroke(0.8),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                ),
            );
        }
        1 | 2 => {
            let level = vu_l.max(vu_r);
            let scaled = if mode == 2 { level * 1.585 } else { level };
            hw_vu_face(
                painter,
                c,
                face,
                &[scaled],
                cream,
                ink,
                red,
                Some("VU"),
                Some("DONTREECRAB"),
                true,
            );
            let tag = if mode == 1 { "+8" } else { "+4" };
            painter.text(
                egui::pos2(face.right() - c.s(6.0), face.top() + c.s(7.0)),
                Align2::RIGHT_CENTER,
                tag,
                c.font(5.4),
                ink,
            );
        }
        _ => {
            let off_face = Color32::from_rgb(192, 180, 154);
            painter.rect_filled(face, c.s(1.0), off_face);
            painter.rect_stroke(
                face.shrink(c.s(1.5)),
                c.s(1.0),
                Stroke::new(c.s(1.5), Color32::from_rgba_unmultiplied(90, 74, 50, 50)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                face.center(),
                Align2::CENTER_CENTER,
                "OFF",
                c.font(8.2),
                Color32::from_rgb(88, 78, 60),
            );
        }
    }
}

fn vintage_fet_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 256.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        248.0,
        Color32::from_rgb(30, 30, 30),
        true,
        58,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        248.0,
        5.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(62, 62, 60), 1.3)),
    );
    hw_line(
        &painter,
        c,
        6.0,
        2.0,
        514.0,
        2.0,
        1.0,
        Color32::from_rgb(92, 92, 88),
    );
    // Rack mounting holes and screws.
    for (x, y) in [
        (16.0f32, 18.0f32),
        (488.0, 18.0),
        (16.0, 220.0),
        (488.0, 220.0),
    ] {
        hw_box(
            &painter,
            c,
            x,
            y,
            16.0,
            9.0,
            4.5,
            Color32::from_rgb(10, 10, 10),
            Some((Color32::from_rgb(74, 74, 70), 1.0)),
        );
    }
    for (x, y, angle) in [
        (40.0, 22.0, 0.4),
        (480.0, 22.0, 1.3),
        (40.0, 218.0, 2.1),
        (480.0, 218.0, 0.8),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.0,
            Color32::from_rgb(62, 62, 60),
            Color32::from_rgb(20, 20, 19),
            angle,
        );
    }

    let tick = Color32::from_rgb(204, 204, 198);
    let label = Color32::from_rgb(226, 226, 220);
    let pointer = Color32::from_rgb(24, 24, 22);
    let value = Color32::from_rgb(220, 96, 78);

    let input_labels = [
        (0.0, "0"),
        (0.2, "6"),
        (0.4, "12"),
        (0.6, "18"),
        (0.8, "24"),
        (1.0, "30"),
    ];
    let output_labels = [
        (0.0, "-12"),
        (0.25, "-6"),
        (0.5, "0"),
        (0.75, "6"),
        (1.0, "12"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            scale_labels: &input_labels,
            label_y: Some(178.0),
            label_size: 7.4,
            value_color: value,
            ..KnobOpts::new(
                0,
                78.0,
                116.0,
                24.0,
                37.0,
                KnobKind::FetSilver,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            scale_labels: &output_labels,
            label_y: Some(178.0),
            label_size: 7.4,
            value_color: value,
            ..KnobOpts::new(
                1,
                190.0,
                116.0,
                24.0,
                37.0,
                KnobKind::FetSilver,
                tick,
                label,
                pointer,
            )
        },
    );

    // Attack and Release column.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            label_y: Some(54.0),
            label_size: 6.8,
            value_color: value,
            ..KnobOpts::new(
                2,
                282.0,
                88.0,
                12.5,
                20.0,
                KnobKind::FetSilver,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            label_y: Some(188.0),
            label_size: 6.8,
            value_color: value,
            ..KnobOpts::new(
                3,
                282.0,
                152.0,
                12.5,
                20.0,
                KnobKind::FetSilver,
                tick,
                label,
                pointer,
            )
        },
    );

    // Ratio column: four pushbuttons, 20:1 at the top down to 4:1.
    hw_label(
        &painter,
        c,
        344.0,
        54.0,
        Align2::CENTER_CENTER,
        "RATIO",
        6.8,
        Color32::from_rgb(216, 216, 210),
    );
    let ratio_param = &info.params[4];
    let ratio_value = w
        .values
        .get(4)
        .copied()
        .unwrap_or(ratio_param.default)
        .round() as usize;
    for (row, option_index) in [3usize, 2, 1, 0].into_iter().enumerate() {
        let y = 70.0 + row as f32 * 26.0;
        let rect = c.rect(330.0, y, 28.0, 22.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("fet_ratio", row)),
            egui::Sense::click(),
        );
        let active = ratio_value == option_index;
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fill = if active {
            Color32::from_rgb(58, 58, 56)
        } else if hovered {
            Color32::from_rgb(38, 38, 37)
        } else {
            Color32::from_rgb(16, 16, 16)
        };
        painter.rect_filled(rect, c.s(1.5), fill);
        painter.rect_stroke(
            rect,
            c.s(1.5),
            Stroke::new(
                c.stroke(1.0),
                if active {
                    Color32::from_rgb(208, 76, 60)
                } else {
                    Color32::from_rgb(68, 68, 66)
                },
            ),
            egui::StrokeKind::Inside,
        );
        if active {
            painter.rect_filled(
                c.rect(330.0, y + 2.0, 3.0, 18.0),
                c.s(1.0),
                Color32::from_rgb(208, 76, 60),
            );
        }
        let option_label = ratio_param.options.get(option_index).copied().unwrap_or("");
        let label = option_label.split(':').next().unwrap_or("");
        hw_label(
            &painter,
            c,
            324.0,
            y + 11.0,
            Align2::RIGHT_CENTER,
            label,
            7.2,
            Color32::from_rgb(224, 224, 218),
        );
        if response.clicked() {
            hw_apply_value(w, info, 4, option_index as f32);
        }
        if hovered {
            response.on_hover_text(format!("{}: {}", tr(ratio_param.name), tr(option_label)));
        }
    }

    // VU / GR meter and silkscreen branding.
    let meter_param = &info.params[6];
    let meter_mode = w
        .values
        .get(6)
        .copied()
        .unwrap_or(meter_param.default)
        .round()
        .clamp(0.0, 3.0) as usize;
    let reduction_db = w
        .plugin
        .as_ref()
        .map_or(0.0, |plugin| plugin.meter().clamp(0.0, 1.0) * 60.0);
    hw_label(
        &painter,
        c,
        418.0,
        54.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        8.6,
        Color32::from_rgb(236, 236, 230),
    );
    hw_box(
        &painter,
        c,
        366.0,
        66.0,
        104.0,
        80.0,
        2.0,
        Color32::from_rgb(14, 14, 14),
        Some((Color32::from_rgb(68, 68, 66), 1.4)),
    );
    hw_box(
        &painter,
        c,
        371.0,
        71.0,
        94.0,
        70.0,
        1.0,
        Color32::from_rgb(232, 214, 172),
        Some((Color32::from_rgb(92, 74, 46), 0.9)),
    );
    let face = c.rect(373.0, 73.0, 90.0, 66.0);
    hw_fet_meter_face(&painter, c, face, meter_mode, vu_l, vu_r, reduction_db);
    hw_label(
        &painter,
        c,
        418.0,
        159.0,
        Align2::CENTER_CENTER,
        "FET PEAK LIMITER",
        6.6,
        Color32::from_rgb(206, 206, 200),
    );
    hw_label(
        &painter,
        c,
        418.0,
        172.0,
        Align2::CENTER_CENTER,
        "DCVA FETSNAP 420",
        8.8,
        Color32::from_rgb(238, 238, 232),
    );

    // Working meter selector buttons (GR / +8 / +4 / OFF).
    hw_label(
        &painter,
        c,
        483.0,
        54.0,
        Align2::CENTER_CENTER,
        "METER",
        6.8,
        Color32::from_rgb(216, 216, 210),
    );
    for (row, text) in ["GR", "+8", "+4", "OFF"].iter().enumerate() {
        let y = 70.0 + row as f32 * 26.0;
        let rect = c.rect(471.0, y, 22.0, 22.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("fet_meter", row)),
            egui::Sense::click(),
        );
        let active = meter_mode == row;
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fill = if active {
            Color32::from_rgb(58, 58, 56)
        } else if hovered {
            Color32::from_rgb(38, 38, 37)
        } else {
            Color32::from_rgb(16, 16, 16)
        };
        painter.rect_filled(rect, c.s(1.5), fill);
        painter.rect_stroke(
            rect,
            c.s(1.5),
            Stroke::new(
                c.stroke(1.0),
                if active {
                    Color32::from_rgb(208, 76, 60)
                } else {
                    Color32::from_rgb(68, 68, 66)
                },
            ),
            egui::StrokeKind::Inside,
        );
        if active {
            painter.rect_filled(
                c.rect(471.0, y + 2.0, 3.0, 18.0),
                c.s(1.0),
                Color32::from_rgb(208, 76, 60),
            );
        }
        hw_label(
            &painter,
            c,
            497.0,
            y + 11.0,
            Align2::LEFT_CENTER,
            text,
            6.2,
            if active {
                Color32::from_rgb(242, 242, 236)
            } else {
                Color32::from_rgb(200, 200, 194)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 6, row as f32);
        }
        if hovered {
            let option = meter_param.options.get(row).copied().unwrap_or(text);
            response.on_hover_text(format!("{}: {}", tr(meter_param.name), tr(option)));
        }
    }

    hw_box(
        &painter,
        c,
        0.0,
        240.0,
        520.0,
        8.0,
        0.0,
        Color32::from_rgb(16, 16, 16),
        None,
    );
}

// ---------------------------------------------------------------------------
// VCA bus compressor
// ---------------------------------------------------------------------------

fn vintage_bus_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 552.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        552.0,
        Color32::from_rgb(26, 26, 26),
        true,
        80,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        552.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(52, 52, 50), 1.2)),
    );

    // Graphite module.
    hw_brushed(
        &painter,
        c,
        70.0,
        2.0,
        380.0,
        548.0,
        Color32::from_rgb(63, 63, 63),
        true,
        120,
        10,
    );
    for index in 0..90 {
        let x = 76.0 + hw_hash(index as u32 + 50) * 368.0;
        let y = 8.0 + hw_hash(index as u32 + 400) * 536.0;
        let len = 4.0 + hw_hash(index as u32 + 900) * 12.0;
        hw_line(
            &painter,
            c,
            x,
            y,
            x + len,
            y + (hw_hash(index as u32 + 1300) - 0.5) * 2.0,
            1.0,
            if index % 2 == 0 {
                Color32::from_rgba_unmultiplied(255, 255, 255, 7)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 12)
            },
        );
    }
    hw_box(
        &painter,
        c,
        70.0,
        2.0,
        380.0,
        548.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(88, 88, 86), 1.2)),
    );
    hw_line(
        &painter,
        c,
        72.0,
        3.5,
        448.0,
        3.5,
        1.0,
        Color32::from_rgb(112, 112, 110),
    );

    let white = Color32::from_rgb(242, 242, 240);
    hw_label(
        &painter,
        c,
        260.0,
        22.0,
        Align2::CENTER_CENTER,
        "DontreeCrab",
        16.0,
        white,
    );

    // Compression meter.
    hw_box(
        &painter,
        c,
        190.0,
        34.0,
        140.0,
        86.0,
        2.0,
        Color32::from_rgb(24, 24, 24),
        Some((Color32::from_rgb(8, 8, 8), 2.0)),
    );
    hw_box(
        &painter,
        c,
        196.0,
        39.0,
        128.0,
        72.0,
        1.0,
        Color32::from_rgb(12, 12, 12),
        Some((Color32::from_rgb(62, 62, 60), 1.0)),
    );
    hw_line(
        &painter,
        c,
        198.0,
        41.0,
        322.0,
        41.0,
        1.0,
        Color32::from_rgb(74, 74, 72),
    );
    let reduction_db = w
        .plugin
        .as_ref()
        .map_or(0.0, |plugin| plugin.meter().clamp(0.0, 1.0) * 60.0);
    let face = c.rect(199.0, 42.0, 122.0, 66.0);
    hw_gr_face(&painter, c, face, reduction_db);
    hw_screw(
        &painter,
        c,
        260.0,
        115.0,
        4.2,
        Color32::from_rgb(42, 42, 41),
        Color32::from_rgb(12, 12, 12),
        0.9,
    );

    // White silkscreen box.
    hw_outline(&painter, c, 98.0, 130.0, 324.0, 234.0, 6.0, white, 1.2);
    hw_box(
        &painter,
        c,
        188.0,
        355.0,
        144.0,
        18.0,
        0.0,
        Color32::from_rgb(63, 63, 63),
        None,
    );
    hw_label(
        &painter,
        c,
        260.0,
        364.0,
        Align2::CENTER_CENTER,
        "STEREO COMPRESSOR",
        9.0,
        white,
    );

    let tick = Color32::from_rgb(236, 236, 234);
    let label = Color32::from_rgb(246, 246, 244);
    let pointer = Color32::from_rgb(250, 250, 248);
    let value = Color32::from_rgb(240, 232, 178);

    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 11,
            dots: true,
            scale_labels: &[(0.0, "-15"), (0.5, "0"), (1.0, "+15")],
            label_y: Some(204.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                0,
                168.0,
                166.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 11,
            dots: true,
            scale_labels: &[(0.0, "0"), (0.5, "7.5"), (1.0, "+15")],
            label_y: Some(204.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                4,
                352.0,
                166.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );

    let attack_param = &info.params[2];
    let attack_labels: Vec<(f32, &str)> = attack_param
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                index as f32 / (attack_param.options.len().max(1) - 1).max(1) as f32,
                option.split_whitespace().next().unwrap_or(option),
            )
        })
        .collect();
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: attack_param.options.len().saturating_sub(1),
            dots: true,
            scale_labels: &attack_labels,
            label: Some("Attack -mS"),
            label_y: Some(282.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                2,
                168.0,
                242.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );
    let release_param = &info.params[3];
    let release_labels: Vec<(f32, &str)> = release_param
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                index as f32 / (release_param.options.len().max(1) - 1).max(1) as f32,
                option.split_whitespace().next().unwrap_or(option),
            )
        })
        .collect();
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: release_param.options.len().saturating_sub(1),
            dots: true,
            scale_labels: &release_labels,
            label: Some("Release -S"),
            label_y: Some(282.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                3,
                352.0,
                242.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );

    let ratio_param = &info.params[1];
    let ratio_labels: Vec<(f32, &str)> = ratio_param
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                index as f32 / (ratio_param.options.len().max(1) - 1).max(1) as f32,
                option.split(':').next().unwrap_or(option),
            )
        })
        .collect();
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: ratio_param.options.len().saturating_sub(1),
            dots: true,
            scale_labels: &ratio_labels,
            label_y: Some(358.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                1,
                168.0,
                322.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );

    // Working IN pushbutton: lit cream when engaged, grey when bypassed.
    let in_param = &info.params[10];
    let in_on = w
        .values
        .get(10)
        .copied()
        .unwrap_or(in_param.default)
        .round()
        >= 0.5;
    let in_rect = c.rect(326.0, 296.0, 52.0, 52.0);
    let in_response = ui.interact(
        in_rect,
        ui.scope_id().with(("bus_in", info.id)),
        egui::Sense::click(),
    );
    if in_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hw_box(
        &painter,
        c,
        326.0,
        296.0,
        52.0,
        52.0,
        3.0,
        Color32::from_rgb(26, 26, 25),
        Some((Color32::from_rgb(8, 8, 8), 2.0)),
    );
    hw_line(
        &painter,
        c,
        329.0,
        299.0,
        375.0,
        299.0,
        1.0,
        Color32::from_rgb(74, 74, 72),
    );
    if in_on {
        painter.rect_filled(
            c.rect(330.0, 300.0, 44.0, 44.0),
            c.s(2.0),
            Color32::from_rgba_unmultiplied(248, 240, 206, 45),
        );
    }
    hw_box(
        &painter,
        c,
        333.0,
        303.0,
        38.0,
        38.0,
        1.5,
        if in_on {
            Color32::from_rgb(248, 240, 206)
        } else {
            Color32::from_rgb(150, 150, 145)
        },
        Some((
            if in_on {
                Color32::from_rgb(190, 178, 132)
            } else {
                Color32::from_rgb(96, 96, 92)
            },
            1.2,
        )),
    );
    hw_box(
        &painter,
        c,
        336.0,
        306.0,
        32.0,
        32.0,
        1.0,
        if in_on {
            Color32::from_rgb(255, 249, 222)
        } else {
            Color32::from_rgb(168, 168, 162)
        },
        Some((
            if in_on {
                Color32::from_rgb(232, 220, 170)
            } else {
                Color32::from_rgb(108, 108, 104)
            },
            0.8,
        )),
    );
    hw_label(
        &painter,
        c,
        352.0,
        322.0,
        Align2::CENTER_CENTER,
        "IN",
        9.6,
        if in_on {
            Color32::from_rgb(48, 44, 34)
        } else {
            Color32::from_rgb(74, 74, 70)
        },
    );
    if in_response.hovered() {
        painter.rect_stroke(
            in_rect.shrink(c.s(1.0)),
            c.s(3.0),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(232, 220, 154, 150),
            ),
            egui::StrokeKind::Inside,
        );
    }
    if in_response.clicked() {
        hw_apply_value(w, info, 10, if in_on { 0.0 } else { 1.0 });
    }
    if in_response.hovered() {
        let option = in_param
            .options
            .get(if in_on { 1 } else { 0 })
            .copied()
            .unwrap_or("");
        in_response.on_hover_text(format!("{}: {}", tr(in_param.name), tr(option)));
    }

    // SC filter, HR trim and Mix.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            dots: true,
            scale_labels: &[(0.0, "OFF"), (0.5, "80"), (1.0, "500")],
            label: Some("SC Filter -Hz"),
            label_y: Some(439.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                5,
                168.0,
                402.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );
    // HR -dB headroom trim (interactive small trimpot).
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 0,
            tick_color: Color32::TRANSPARENT,
            label: Some("HR -dB"),
            label_y: Some(416.0),
            label_size: 8.0,
            value_color: value,
            ..KnobOpts::new(
                9,
                260.0,
                396.0,
                7.5,
                10.0,
                KnobKind::BlackBakelite,
                Color32::TRANSPARENT,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            dots: true,
            scale_labels: &[(0.0, "0"), (0.5, "50"), (1.0, "100")],
            label: Some("Mix -%"),
            label_y: Some(439.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                6,
                352.0,
                402.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );

    // Model line.
    hw_line(&painter, c, 108.0, 456.0, 198.0, 456.0, 1.1, white);
    hw_label(
        &painter,
        c,
        260.0,
        456.0,
        Align2::CENTER_CENTER,
        "DCVA GLUEBUS 400",
        9.0,
        white,
    );
    hw_line(&painter, c, 322.0, 456.0, 412.0, 456.0, 1.1, white);

    // Bottom row: decorative Rate selector and Auto Fade switch, plus emblem.
    let rate_param = &info.params[7];
    let rate_labels: Vec<(f32, &str)> = rate_param
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                index as f32 / (rate_param.options.len().max(1) - 1).max(1) as f32,
                option.split_whitespace().next().unwrap_or(option),
            )
        })
        .collect();
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: rate_param.options.len().saturating_sub(1),
            dots: true,
            scale_labels: &rate_labels,
            label: Some("Rate -S"),
            label_y: Some(530.0),
            label_size: 7.6,
            value_color: value,
            ..KnobOpts::new(
                7,
                180.0,
                494.0,
                16.0,
                18.0,
                KnobKind::SslGrey,
                tick,
                label,
                pointer,
            )
        },
    );
    let fade_param = &info.params[8];
    let fade_on = w
        .values
        .get(8)
        .copied()
        .unwrap_or(fade_param.default)
        .round()
        >= 0.5;
    let fade_rect = c.rect(326.0, 472.0, 52.0, 46.0);
    let fade_response = ui.interact(
        fade_rect,
        ui.scope_id().with(("bus_autofade", info.id)),
        egui::Sense::click(),
    );
    if fade_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hw_box(
        &painter,
        c,
        326.0,
        472.0,
        52.0,
        46.0,
        3.0,
        Color32::from_rgb(24, 24, 23),
        Some((Color32::from_rgb(8, 8, 8), 2.0)),
    );
    if fade_on {
        painter.rect_filled(
            c.rect(329.0, 475.0, 46.0, 40.0),
            c.s(2.0),
            Color32::from_rgba_unmultiplied(246, 238, 196, 45),
        );
    }
    hw_box(
        &painter,
        c,
        332.0,
        478.0,
        40.0,
        34.0,
        1.5,
        if fade_on {
            Color32::from_rgb(248, 241, 207)
        } else {
            Color32::from_rgb(190, 190, 185)
        },
        Some((
            if fade_on {
                Color32::from_rgb(224, 208, 146)
            } else {
                Color32::from_rgb(126, 126, 122)
            },
            1.1,
        )),
    );
    hw_label(
        &painter,
        c,
        352.0,
        487.0,
        Align2::CENTER_CENTER,
        "AUTO",
        6.8,
        Color32::from_rgb(44, 44, 41),
    );
    hw_label(
        &painter,
        c,
        352.0,
        502.0,
        Align2::CENTER_CENTER,
        "FADE",
        6.8,
        Color32::from_rgb(44, 44, 41),
    );
    if fade_response.hovered() {
        painter.rect_stroke(
            fade_rect.shrink(c.s(1.0)),
            c.s(3.0),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(232, 220, 154, 150),
            ),
            egui::StrokeKind::Inside,
        );
    }
    if fade_response.clicked() {
        hw_apply_value(w, info, 8, if fade_on { 0.0 } else { 1.0 });
    }
    if fade_response.hovered() {
        let option = fade_param
            .options
            .get(if fade_on { 1 } else { 0 })
            .copied()
            .unwrap_or("");
        fade_response.on_hover_text(format!("{}: {}", tr(fade_param.name), tr(option)));
    }
    let logo = vec![
        c.p(260.0, 530.0),
        c.p(268.0, 538.0),
        c.p(260.0, 546.0),
        c.p(252.0, 538.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        logo,
        Color32::TRANSPARENT,
        Stroke::new(c.stroke(1.0), white),
    ));
    hw_label(
        &painter,
        c,
        260.0,
        538.0,
        Align2::CENTER_CENTER,
        "DC",
        5.8,
        white,
    );
}

// ---------------------------------------------------------------------------
// Chrome spring reverb unit
// ---------------------------------------------------------------------------

fn vintage_spring_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 400.0);
    // Tolex cabinet with speckle.
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        400.0,
        7.0,
        Color32::from_rgb(58, 38, 24),
        Some((Color32::from_rgb(28, 16, 9), 1.4)),
    );
    for index in 0..260 {
        let x = hw_hash(index as u32 + 3) * 520.0;
        let y = hw_hash(index as u32 + 700) * 400.0;
        let color = if index % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 206, 154, 10)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 18)
        };
        painter.circle_filled(c.p(x, y), c.s(0.8), color);
    }
    // Cabinet corner protectors.
    for (x, y) in [(4.0f32, 4.0f32), (502.0, 4.0), (4.0, 382.0), (502.0, 382.0)] {
        hw_box(
            &painter,
            c,
            x,
            y,
            14.0,
            14.0,
            2.0,
            Color32::from_rgb(42, 42, 40),
            Some((Color32::from_rgb(96, 96, 92), 0.9)),
        );
        hw_screw(
            &painter,
            c,
            x + 7.0,
            y + 7.0,
            2.2,
            Color32::from_rgb(118, 118, 114),
            Color32::from_rgb(44, 44, 42),
            0.7,
        );
    }

    // Chrome control panel.
    hw_brushed(
        &painter,
        c,
        16.0,
        14.0,
        488.0,
        204.0,
        Color32::from_rgb(200, 201, 197),
        true,
        55,
        12,
    );
    hw_box(
        &painter,
        c,
        16.0,
        14.0,
        488.0,
        204.0,
        8.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(110, 112, 108), 1.5)),
    );
    hw_line(
        &painter,
        c,
        24.0,
        17.0,
        496.0,
        17.0,
        1.2,
        Color32::from_rgb(246, 247, 242),
    );
    hw_line(
        &painter,
        c,
        24.0,
        214.5,
        496.0,
        214.5,
        1.2,
        Color32::from_rgb(126, 128, 124),
    );
    for (x, y, angle) in [
        (28.0, 26.0, 0.5),
        (492.0, 26.0, 1.4),
        (28.0, 206.0, 2.2),
        (492.0, 206.0, 0.7),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.2,
            Color32::from_rgb(144, 146, 141),
            Color32::from_rgb(74, 76, 72),
            angle,
        );
    }

    let ink = Color32::from_rgb(32, 32, 29);
    hw_label(
        &painter,
        c,
        34.0,
        44.0,
        Align2::LEFT_CENTER,
        "DCVA BOINGTANK",
        16.8,
        ink,
    );
    hw_label(
        &painter,
        c,
        34.0,
        68.0,
        Align2::LEFT_CENTER,
        "SPRING REVERB UNIT",
        6.8,
        Color32::from_rgb(64, 64, 58),
    );

    // VU meter.
    hw_box(
        &painter,
        c,
        330.0,
        34.0,
        142.0,
        64.0,
        3.0,
        Color32::from_rgb(44, 44, 42),
        Some((Color32::from_rgb(118, 120, 116), 1.2)),
    );
    hw_box(
        &painter,
        c,
        336.0,
        39.0,
        130.0,
        54.0,
        1.5,
        Color32::from_rgb(236, 219, 178),
        Some((Color32::from_rgb(90, 72, 44), 0.9)),
    );
    let face = c.rect(338.0, 41.0, 126.0, 50.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[vu_l, vu_r],
        Color32::from_rgb(238, 221, 180),
        Color32::from_rgb(56, 44, 28),
        Color32::from_rgb(176, 48, 34),
        Some("VU"),
        None,
        true,
    );

    // Pilot jewel.
    let jewel = c.p(486.0, 50.0);
    painter.circle_filled(
        jewel,
        c.s(11.0),
        Color32::from_rgba_unmultiplied(255, 80, 44, 48),
    );
    painter.circle_filled(jewel, c.s(7.0), Color32::from_rgb(126, 128, 124));
    painter.circle_stroke(
        jewel,
        c.s(7.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(72, 74, 70)),
    );
    painter.circle_filled(jewel, c.s(4.8), Color32::from_rgb(226, 68, 44));
    painter.circle_filled(
        jewel + egui::vec2(-c.s(1.4), -c.s(1.4)),
        c.s(1.5),
        Color32::from_rgb(255, 220, 190),
    );

    // Six black knobs with white pointers.
    let tick = Color32::from_rgb(40, 40, 36);
    let label = Color32::from_rgb(30, 30, 27);
    let pointer = Color32::from_rgb(246, 240, 226);
    let value = Color32::from_rgb(122, 38, 30);
    let centers = [58.0f32, 138.0, 218.0, 298.0, 378.0, 458.0];
    for (index, cx) in centers.iter().enumerate() {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                label_y: Some(190.0),
                label_size: 7.9,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    *cx,
                    154.0,
                    18.0,
                    25.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }

    // Spring tank bay.
    hw_box(
        &painter,
        c,
        28.0,
        230.0,
        464.0,
        156.0,
        6.0,
        Color32::from_rgb(132, 133, 128),
        Some((Color32::from_rgb(64, 65, 61), 1.4)),
    );
    hw_box(
        &painter,
        c,
        36.0,
        238.0,
        448.0,
        140.0,
        4.0,
        Color32::from_rgb(20, 17, 13),
        Some((Color32::from_rgb(10, 8, 6), 1.6)),
    );
    hw_line(
        &painter,
        c,
        40.0,
        241.0,
        480.0,
        241.0,
        1.2,
        Color32::from_rgb(54, 44, 32),
    );
    hw_box(
        &painter,
        c,
        202.0,
        239.0,
        116.0,
        18.0,
        2.0,
        Color32::from_rgb(34, 32, 28),
        Some((Color32::from_rgb(86, 84, 78), 0.9)),
    );
    hw_label(
        &painter,
        c,
        260.0,
        248.5,
        Align2::CENTER_CENTER,
        "SPRING TANK",
        6.6,
        Color32::from_rgb(228, 222, 210),
    );
    for (x, y) in [
        (50.0f32, 252.0f32),
        (470.0, 252.0),
        (50.0, 366.0),
        (470.0, 366.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            2.6,
            Color32::from_rgb(112, 110, 102),
            Color32::from_rgb(46, 44, 38),
            0.6,
        );
    }
    // Transducers.
    for x in [46.0f32, 454.0] {
        hw_box(
            &painter,
            c,
            x,
            268.0,
            20.0,
            96.0,
            2.0,
            Color32::from_rgb(142, 141, 132),
            Some((Color32::from_rgb(62, 60, 54), 1.1)),
        );
        hw_line(
            &painter,
            c,
            x + 3.0,
            270.0,
            x + 3.0,
            362.0,
            1.0,
            Color32::from_rgb(196, 194, 184),
        );
        for y in [280.0f32, 352.0] {
            hw_screw(
                &painter,
                c,
                x + 10.0,
                y,
                2.4,
                Color32::from_rgb(96, 94, 86),
                Color32::from_rgb(38, 36, 32),
                0.4,
            );
        }
    }
    // Three dispersive springs.
    let spring_phase = ui.input(|input| input.time) as f32;
    let level = vu_l.max(vu_r).min(1.0);
    for spring in 0..3 {
        let base_y = 286.0 + spring as f32 * 32.0;
        let mut dark = Vec::with_capacity(97);
        let mut bright = Vec::with_capacity(97);
        let steps = 96;
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let x = 66.0 + t * 388.0;
            let wave = ((t * 22.0 + spring as f32 * 0.7) * std::f32::consts::TAU).sin()
                * (4.2 + level * 1.4)
                + (spring_phase * 5.0 + t * 30.0).sin() * level * 0.35;
            dark.push(c.p(x, base_y + wave + 1.2));
            bright.push(c.p(x, base_y + wave - 0.7));
        }
        painter.add(egui::Shape::line(
            dark,
            Stroke::new(c.stroke(2.0), Color32::from_rgb(52, 44, 34)),
        ));
        painter.add(egui::Shape::line(
            bright,
            Stroke::new(c.stroke(1.2), Color32::from_rgb(210, 206, 194)),
        ));
    }
    hw_line(
        &painter,
        c,
        30.0,
        392.0,
        490.0,
        392.0,
        1.0,
        Color32::from_rgb(28, 17, 10),
    );
}
// ---------------------------------------------------------------------------
// Vintage Pack 2 faceplates
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(super) fn hw_hardware_toggle(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    param_index: usize,
    top_label: &str,
    bottom_label: &str,
    label_size: f32,
    active_color: Color32,
    inactive_color: Color32,
    base_color: Color32,
    lever_color: Color32,
) {
    let param = &info.params[param_index];
    let current = w.values.get(param_index).copied().unwrap_or(param.default);
    let up = current.round() >= 1.0;
    let rect = c.rect(x - 17.0, y - 20.0, 34.0, 40.0);
    let id = ui.scope_id().with(("hw_toggle", info.id, param_index));
    let response = ui.interact(rect, id, egui::Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hw_label(
        painter,
        c,
        x,
        y - 22.0,
        Align2::CENTER_CENTER,
        top_label,
        label_size,
        if up { active_color } else { inactive_color },
    );
    hw_label(
        painter,
        c,
        x,
        y + 22.0,
        Align2::CENTER_CENTER,
        bottom_label,
        label_size,
        if up { inactive_color } else { active_color },
    );
    let base = c.p(x, y);
    if response.hovered() {
        painter.circle_stroke(
            base,
            c.s(9.5),
            Stroke::new(
                c.stroke(1.0),
                Color32::from_rgba_unmultiplied(255, 220, 160, 120),
            ),
        );
    }
    painter.circle_filled(
        base + egui::vec2(c.s(0.6), c.s(0.9)),
        c.s(5.8),
        Color32::from_rgba_unmultiplied(0, 0, 0, 50),
    );
    painter.circle_filled(base, c.s(5.2), base_color);
    painter.circle_stroke(
        base,
        c.s(5.2),
        Stroke::new(c.stroke(1.0), Color32::from_rgba_unmultiplied(0, 0, 0, 120)),
    );
    painter.circle_filled(base, c.s(3.4), dim(base_color, 0.82));
    let tip = if up {
        base + egui::vec2(c.s(2.0), -c.s(8.8))
    } else {
        base + egui::vec2(c.s(2.0), c.s(8.8))
    };
    painter.line_segment([base, tip], Stroke::new(c.stroke(2.3), lever_color));
    painter.line_segment(
        [
            base + egui::vec2(c.s(0.4), if up { -c.s(1.2) } else { c.s(1.2) }),
            tip,
        ],
        Stroke::new(c.stroke(0.9), Color32::from_rgb(250, 248, 240)),
    );
    painter.circle_filled(tip, c.s(1.5), lever_color);
    if response.clicked() {
        hw_apply_value(w, info, param_index, if up { 0.0 } else { 1.0 });
    }
    if response.hovered() {
        let option = param
            .options
            .get(current.round().max(0.0) as usize)
            .copied()
            .unwrap_or("");
        response.on_hover_text(format!("{}: {}", tr(param.name), tr(option)));
    }
}

fn vintage_echo_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 324.0);
    // Black tolex cabinet.
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        324.0,
        8.0,
        Color32::from_rgb(30, 30, 29),
        Some((Color32::from_rgb(12, 12, 11), 1.4)),
    );
    for index in 0..180 {
        let x = hw_hash(index as u32 + 5) * 520.0;
        let y = hw_hash(index as u32 + 300) * 324.0;
        let color = if index % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 255, 255, 7)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, 22)
        };
        painter.circle_filled(c.p(x, y), c.s(0.7), color);
    }
    // Top silver strip.
    hw_brushed(
        &painter,
        c,
        12.0,
        12.0,
        496.0,
        32.0,
        Color32::from_rgb(204, 204, 198),
        true,
        12,
        12,
    );
    hw_box(
        &painter,
        c,
        12.0,
        12.0,
        496.0,
        32.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(96, 96, 92), 1.0)),
    );
    hw_label(
        &painter,
        c,
        26.0,
        28.0,
        Align2::LEFT_CENTER,
        "DCVA ECHO 301",
        12.0,
        Color32::from_rgb(34, 34, 31),
    );
    hw_label(
        &painter,
        c,
        494.0,
        28.0,
        Align2::RIGHT_CENTER,
        "DONTREECRAB",
        8.6,
        Color32::from_rgb(48, 48, 44),
    );

    // Main panel sections.
    hw_box(
        &painter,
        c,
        12.0,
        44.0,
        156.0,
        228.0,
        0.0,
        Color32::from_rgb(28, 28, 27),
        None,
    );
    hw_box(
        &painter,
        c,
        172.0,
        44.0,
        108.0,
        228.0,
        0.0,
        Color32::from_rgb(58, 88, 52),
        Some((Color32::from_rgb(26, 42, 24), 1.0)),
    );
    hw_box(
        &painter,
        c,
        284.0,
        44.0,
        224.0,
        228.0,
        0.0,
        Color32::from_rgb(58, 88, 52),
        Some((Color32::from_rgb(26, 42, 24), 1.0)),
    );
    hw_line(
        &painter,
        c,
        12.0,
        44.5,
        508.0,
        44.5,
        1.0,
        Color32::from_rgb(8, 8, 8),
    );

    // Peak LED and VU meter.
    let peak = vu_l.max(vu_r);
    let led = c.p(30.0, 62.0);
    painter.circle_filled(
        led,
        c.s(7.0),
        Color32::from_rgba_unmultiplied(255, 60, 40, (20.0 + peak.min(1.0) * 70.0) as u8),
    );
    painter.circle_filled(
        led,
        c.s(4.0),
        if peak > 0.75 {
            Color32::from_rgb(255, 96, 64)
        } else {
            Color32::from_rgb(152, 44, 34)
        },
    );
    painter.circle_filled(
        led + egui::vec2(-c.s(1.2), -c.s(1.2)),
        c.s(1.2),
        Color32::from_rgb(255, 222, 200),
    );
    hw_label(
        &painter,
        c,
        30.0,
        74.0,
        Align2::CENTER_CENTER,
        "PEAK",
        5.4,
        Color32::from_rgb(226, 220, 204),
    );
    hw_box(
        &painter,
        c,
        44.0,
        52.0,
        92.0,
        50.0,
        2.0,
        Color32::from_rgb(44, 44, 41),
        Some((Color32::from_rgb(108, 108, 102), 1.1)),
    );
    hw_box(
        &painter,
        c,
        49.0,
        57.0,
        82.0,
        40.0,
        1.0,
        Color32::from_rgb(236, 218, 176),
        Some((Color32::from_rgb(88, 70, 42), 0.8)),
    );
    let face = c.rect(51.0, 59.0, 78.0, 36.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[peak],
        Color32::from_rgb(238, 220, 178),
        Color32::from_rgb(54, 42, 28),
        Color32::from_rgb(178, 48, 34),
        Some("VU"),
        None,
        true,
    );

    // Left three silver knobs: Input, Wow & Flutter, Tape Age.
    let tick = Color32::from_rgb(224, 218, 204);
    let label = Color32::from_rgb(244, 238, 224);
    let pointer = Color32::from_rgb(20, 20, 18);
    let value = Color32::from_rgb(238, 210, 140);
    for (index, cx, label_y) in [
        (0usize, 40.0f32, 190.0f32),
        (7, 88.0, 190.0),
        (8, 136.0, 190.0),
    ] {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                label_y: Some(label_y),
                label_size: 6.1,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    160.0,
                    14.0,
                    19.0,
                    KnobKind::RevoxSilver,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }

    // Mode selector in the green centre block.
    let mode_labels = [
        (0.0, "1"),
        (1.0 / 7.0, "2"),
        (2.0 / 7.0, "3"),
        (3.0 / 7.0, "1+2"),
        (4.0 / 7.0, "1+3"),
        (5.0 / 7.0, "2+3"),
        (6.0 / 7.0, "ALL"),
        (1.0, "REV"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 7,
            scale_labels: &mode_labels,
            label: Some("Mode"),
            label_y: Some(206.0),
            label_size: 6.4,
            value_color: value,
            ..KnobOpts::new(
                9,
                226.0,
                148.0,
                26.0,
                38.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                Color32::from_rgb(246, 238, 216),
            )
        },
    );
    hw_label(
        &painter,
        c,
        226.0,
        58.0,
        Align2::CENTER_CENTER,
        "MODE SELECTOR",
        6.2,
        Color32::from_rgb(238, 232, 214),
    );

    // Right six silver knobs: Bass/Treble/Reverb, Repeat/Intensity/Echo.
    let right_centers = [314.0f32, 370.0, 426.0];
    for (row, (params, cy, label_y)) in [
        ([5usize, 6, 2], 92.0f32, 118.0f32),
        ([3usize, 4, 1], 174.0f32, 200.0f32),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = row;
        for (i, cx) in right_centers.iter().enumerate() {
            hw_knob_widget(
                ui,
                w,
                info,
                c,
                &painter,
                &KnobOpts {
                    label_y: Some(label_y),
                    label_size: 6.1,
                    value_color: value,
                    ..KnobOpts::new(
                        params[i],
                        *cx,
                        cy,
                        14.0,
                        19.0,
                        KnobKind::RevoxSilver,
                        tick,
                        label,
                        pointer,
                    )
                },
            );
        }
    }
    // Power jewel and toggle on the right green section.
    let power_on = w.values.get(10).copied().unwrap_or(1.0).round() >= 0.5;
    let jewel = c.p(482.0, 152.0);
    painter.circle_filled(
        jewel,
        c.s(7.5),
        Color32::from_rgba_unmultiplied(255, 70, 44, if power_on { 60 } else { 12 }),
    );
    painter.circle_filled(
        jewel,
        c.s(4.2),
        if power_on {
            Color32::from_rgb(232, 68, 44)
        } else {
            Color32::from_rgb(104, 52, 44)
        },
    );
    painter.circle_filled(
        jewel + egui::vec2(-c.s(1.2), -c.s(1.2)),
        c.s(1.2),
        Color32::from_rgb(255, 220, 190),
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        482.0,
        190.0,
        10,
        "ON",
        "OFF",
        5.6,
        Color32::from_rgb(250, 242, 220),
        Color32::from_rgb(196, 204, 182),
        Color32::from_rgb(150, 152, 146),
        Color32::from_rgb(236, 236, 228),
    );

    // Bottom silver jack strip.
    hw_brushed(
        &painter,
        c,
        12.0,
        272.0,
        496.0,
        40.0,
        Color32::from_rgb(196, 196, 190),
        true,
        10,
        12,
    );
    hw_box(
        &painter,
        c,
        12.0,
        272.0,
        496.0,
        40.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(96, 96, 92), 1.0)),
    );
    let jacks = ["MIC", "MIC", "INST", "P.A.", "OUTPUT", "FOOT SW"];
    for (i, name) in jacks.iter().enumerate() {
        let x = 52.0 + i as f32 * 83.0;
        hw_label(
            &painter,
            c,
            x,
            280.0,
            Align2::CENTER_CENTER,
            name,
            5.2,
            Color32::from_rgb(42, 42, 39),
        );
        let port = c.p(x, 297.0);
        painter.circle_filled(port, c.s(8.0), Color32::from_rgb(126, 128, 122));
        painter.circle_stroke(
            port,
            c.s(8.0),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(54, 56, 52)),
        );
        painter.circle_filled(port, c.s(4.8), Color32::from_rgb(24, 24, 22));
        painter.circle_filled(
            port + egui::vec2(-c.s(1.0), -c.s(1.0)),
            c.s(1.2),
            Color32::from_rgb(96, 96, 90),
        );
    }
}

fn vintage_rotary_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 380.0);
    hw_wood_fill(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        380.0,
        Color32::from_rgb(92, 58, 34),
        Color32::from_rgb(48, 28, 16),
        true,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        380.0,
        7.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(28, 16, 9), 1.4)),
    );
    // Header badge and small VU meter.
    hw_box(
        &painter,
        c,
        20.0,
        9.0,
        178.0,
        28.0,
        3.0,
        Color32::from_rgb(30, 27, 23),
        Some((Color32::from_rgb(132, 112, 74), 1.0)),
    );
    hw_label(
        &painter,
        c,
        109.0,
        18.0,
        Align2::CENTER_CENTER,
        "DCVA WHIRLCAB 47",
        9.6,
        Color32::from_rgb(242, 226, 188),
    );
    hw_label(
        &painter,
        c,
        109.0,
        31.0,
        Align2::CENTER_CENTER,
        "ROTARY SPEAKER",
        5.0,
        Color32::from_rgb(204, 188, 154),
    );
    hw_box(
        &painter,
        c,
        402.0,
        8.0,
        100.0,
        44.0,
        2.0,
        Color32::from_rgb(38, 36, 33),
        Some((Color32::from_rgb(112, 102, 86), 1.1)),
    );
    hw_box(
        &painter,
        c,
        406.0,
        12.0,
        92.0,
        36.0,
        1.0,
        Color32::from_rgb(236, 220, 180),
        Some((Color32::from_rgb(90, 72, 44), 0.8)),
    );
    let vu_face = c.rect(408.0, 14.0, 88.0, 32.0);
    hw_vu_face(
        &painter,
        c,
        vu_face,
        &[vu_l.max(vu_r)],
        Color32::from_rgb(238, 222, 182),
        Color32::from_rgb(56, 44, 28),
        Color32::from_rgb(180, 48, 34),
        Some("VU"),
        None,
        true,
    );

    let speed_mode = w.values.get(0).copied().unwrap_or(0.0).round() as usize;
    let rate = match speed_mode {
        1 => 6.4f32,
        2 => 0.0,
        _ => 0.8,
    };
    let spin = ui.input(|input| input.time) as f32 * rate;

    // Upper horn bay with animated horn behind wooden louvers.
    hw_box(
        &painter,
        c,
        36.0,
        58.0,
        448.0,
        98.0,
        4.0,
        Color32::from_rgb(18, 15, 12),
        Some((Color32::from_rgb(34, 20, 11), 1.4)),
    );
    let horn_center = c.p(260.0, 107.0);
    let angle = spin * std::f32::consts::TAU;
    let dir = egui::vec2(angle.cos(), angle.sin());
    for sign in [-1.0f32, 1.0] {
        let center = horn_center + dir * (c.s(44.0) * sign);
        hw_rot_rounded_rect(
            &painter,
            center,
            c.s(42.0),
            c.s(13.0),
            c.s(7.0),
            angle,
            Color32::from_rgb(176, 174, 164),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(64, 62, 56)),
        );
        painter.circle_filled(
            center + dir * (c.s(32.0) * sign),
            c.s(12.0),
            Color32::from_rgb(120, 118, 110),
        );
        painter.circle_stroke(
            center + dir * (c.s(32.0) * sign),
            c.s(12.0),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(48, 46, 42)),
        );
    }
    painter.circle_filled(horn_center, c.s(11.0), Color32::from_rgb(92, 92, 86));
    painter.circle_stroke(
        horn_center,
        c.s(11.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(36, 34, 30)),
    );
    for slat in 0..4 {
        let y = 64.0 + slat as f32 * 23.0;
        hw_box(
            &painter,
            c,
            36.0,
            y,
            448.0,
            8.0,
            1.0,
            Color32::from_rgb(88, 54, 30),
            Some((Color32::from_rgb(40, 24, 13), 0.8)),
        );
        hw_line(
            &painter,
            c,
            40.0,
            y + 1.5,
            480.0,
            y + 1.5,
            1.0,
            Color32::from_rgb(134, 90, 54),
        );
    }

    // Lower drum bay with animated drum behind louvers.
    hw_box(
        &painter,
        c,
        36.0,
        166.0,
        448.0,
        98.0,
        4.0,
        Color32::from_rgb(18, 15, 12),
        Some((Color32::from_rgb(34, 20, 11), 1.4)),
    );
    let drum_center = c.p(260.0, 215.0);
    painter.circle_filled(drum_center, c.s(40.0), Color32::from_rgb(104, 90, 68));
    painter.circle_stroke(
        drum_center,
        c.s(40.0),
        Stroke::new(c.stroke(1.2), Color32::from_rgb(44, 36, 26)),
    );
    let drum_angle = spin * std::f32::consts::TAU * 0.9;
    for slot in 0..8 {
        let a = drum_angle + slot as f32 * std::f32::consts::TAU / 8.0;
        let dir = egui::vec2(a.cos(), a.sin());
        painter.line_segment(
            [drum_center + dir * c.s(14.0), drum_center + dir * c.s(36.0)],
            Stroke::new(c.stroke(3.0), Color32::from_rgb(30, 24, 18)),
        );
    }
    painter.circle_filled(drum_center, c.s(9.0), Color32::from_rgb(150, 144, 130));
    painter.circle_filled(drum_center, c.s(3.5), Color32::from_rgb(40, 36, 30));
    for slat in 0..4 {
        let y = 172.0 + slat as f32 * 23.0;
        hw_box(
            &painter,
            c,
            36.0,
            y,
            448.0,
            8.0,
            1.0,
            Color32::from_rgb(88, 54, 30),
            Some((Color32::from_rgb(40, 24, 13), 0.8)),
        );
        hw_line(
            &painter,
            c,
            40.0,
            y + 1.5,
            480.0,
            y + 1.5,
            1.0,
            Color32::from_rgb(134, 90, 54),
        );
    }

    // Bottom control panel.
    hw_box(
        &painter,
        c,
        0.0,
        274.0,
        520.0,
        106.0,
        0.0,
        Color32::from_rgb(34, 31, 28),
        None,
    );
    hw_line(
        &painter,
        c,
        0.0,
        274.5,
        520.0,
        274.5,
        1.0,
        Color32::from_rgb(14, 12, 10),
    );
    hw_line(
        &painter,
        c,
        0.0,
        379.5,
        520.0,
        379.5,
        1.0,
        Color32::from_rgb(78, 70, 60),
    );
    let tick = Color32::from_rgb(218, 212, 198);
    let label = Color32::from_rgb(244, 238, 224);
    let pointer = Color32::from_rgb(246, 240, 224);
    let value = Color32::from_rgb(232, 198, 120);
    let centers = [44.0f32, 112.0, 180.0, 248.0, 316.0, 384.0, 452.0];
    let speed_labels = [(0.0, "Slow"), (0.5, "Fast"), (1.0, "Brake")];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 2,
            scale_labels: &speed_labels,
            label: Some("Speed"),
            label_y: Some(348.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                0,
                centers[0],
                314.0,
                13.0,
                26.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    for (i, param_index) in [1usize, 2, 3, 4, 5, 6].into_iter().enumerate() {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                label_y: Some(344.0),
                label_size: 6.2,
                value_color: value,
                ..KnobOpts::new(
                    param_index,
                    centers[i + 1],
                    314.0,
                    13.0,
                    18.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        490.0,
        310.0,
        7,
        "ON",
        "OFF",
        5.4,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(168, 162, 150),
        Color32::from_rgb(148, 150, 144),
        Color32::from_rgb(236, 236, 228),
    );
}

fn vintage_plate_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 344.0);
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        344.0,
        6.0,
        Color32::from_rgb(38, 29, 22),
        Some((Color32::from_rgb(16, 11, 7), 1.4)),
    );
    // Steel plate in its tension frame.
    hw_box(
        &painter,
        c,
        48.0,
        16.0,
        424.0,
        204.0,
        4.0,
        Color32::from_rgb(104, 105, 101),
        Some((Color32::from_rgb(46, 47, 44), 1.4)),
    );
    hw_brushed(
        &painter,
        c,
        60.0,
        28.0,
        400.0,
        180.0,
        Color32::from_rgb(166, 168, 163),
        false,
        55,
        10,
    );
    hw_box(
        &painter,
        c,
        60.0,
        28.0,
        400.0,
        180.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(76, 78, 74), 1.1)),
    );
    hw_line(
        &painter,
        c,
        66.0,
        34.0,
        454.0,
        34.0,
        1.2,
        Color32::from_rgb(222, 224, 216),
    );
    // Tension bolts around the frame.
    for x in [76.0f32, 136.0, 196.0, 256.0, 316.0, 376.0, 436.0] {
        for y in [22.0f32, 214.0] {
            hw_screw(
                &painter,
                c,
                x,
                y,
                3.0,
                Color32::from_rgb(132, 132, 126),
                Color32::from_rgb(52, 52, 48),
                0.6,
            );
        }
    }
    for y in [58.0f32, 106.0, 154.0, 196.0] {
        for x in [54.0f32, 466.0] {
            hw_screw(
                &painter,
                c,
                x,
                y,
                3.0,
                Color32::from_rgb(132, 132, 126),
                Color32::from_rgb(52, 52, 48),
                0.6,
            );
        }
    }
    // Damper pad sliding with the Damping control.
    let damping = w.values.get(1).copied().unwrap_or(40.0).clamp(0.0, 100.0) / 100.0;
    let pad_x = 270.0 + damping * 116.0;
    hw_box(
        &painter,
        c,
        pad_x,
        84.0,
        26.0,
        70.0,
        3.0,
        Color32::from_rgb(38, 34, 30),
        Some((Color32::from_rgb(14, 12, 10), 1.1)),
    );
    hw_line(
        &painter,
        c,
        pad_x + 13.0,
        84.0,
        pad_x + 13.0,
        44.0,
        2.0,
        Color32::from_rgb(86, 86, 82),
    );
    hw_box(
        &painter,
        c,
        pad_x + 5.0,
        40.0,
        16.0,
        10.0,
        2.0,
        Color32::from_rgb(92, 92, 88),
        Some((Color32::from_rgb(36, 36, 34), 0.8)),
    );
    hw_label(
        &painter,
        c,
        pad_x + 13.0,
        172.0,
        Align2::CENTER_CENTER,
        "DAMPER",
        5.2,
        Color32::from_rgb(52, 50, 46),
    );
    // Pickups on the plate.
    for (x, y) in [(156.0f32, 150.0f32), (344.0, 150.0)] {
        let pickup = c.p(x, y);
        painter.circle_filled(pickup, c.s(13.0), Color32::from_rgb(118, 120, 115));
        painter.circle_stroke(
            pickup,
            c.s(13.0),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(52, 54, 50)),
        );
        painter.circle_filled(pickup, c.s(6.0), Color32::from_rgb(58, 58, 54));
        painter.circle_filled(
            pickup + egui::vec2(-c.s(2.0), -c.s(2.0)),
            c.s(2.0),
            Color32::from_rgb(170, 170, 164),
        );
        hw_line(
            &painter,
            c,
            x,
            y + 13.0,
            x,
            208.0,
            1.6,
            Color32::from_rgb(44, 42, 38),
        );
    }
    // Nameplate and VU meter on the plate.
    hw_box(
        &painter,
        c,
        72.0,
        38.0,
        142.0,
        22.0,
        2.0,
        Color32::from_rgb(32, 31, 29),
        Some((Color32::from_rgb(94, 92, 86), 0.9)),
    );
    hw_label(
        &painter,
        c,
        143.0,
        49.0,
        Align2::CENTER_CENTER,
        "DCVA STEELPLATE 14",
        8.6,
        Color32::from_rgb(242, 232, 212),
    );
    hw_box(
        &painter,
        c,
        374.0,
        38.0,
        78.0,
        44.0,
        2.0,
        Color32::from_rgb(40, 40, 38),
        Some((Color32::from_rgb(100, 100, 96), 1.0)),
    );
    hw_box(
        &painter,
        c,
        378.0,
        42.0,
        70.0,
        36.0,
        1.0,
        Color32::from_rgb(236, 219, 178),
        Some((Color32::from_rgb(90, 72, 44), 0.8)),
    );
    let vu_face = c.rect(380.0, 44.0, 66.0, 32.0);
    hw_vu_face(
        &painter,
        c,
        vu_face,
        &[vu_l.max(vu_r)],
        Color32::from_rgb(238, 221, 180),
        Color32::from_rgb(56, 44, 28),
        Color32::from_rgb(180, 48, 34),
        Some("VU"),
        None,
        true,
    );
    hw_label(
        &painter,
        c,
        260.0,
        56.0,
        Align2::CENTER_CENTER,
        "PLATE REVERB",
        6.4,
        Color32::from_rgb(62, 60, 56),
    );

    // Control panel.
    hw_box(
        &painter,
        c,
        12.0,
        228.0,
        496.0,
        108.0,
        3.0,
        Color32::from_rgb(30, 28, 26),
        Some((Color32::from_rgb(76, 70, 62), 1.0)),
    );
    let tick = Color32::from_rgb(224, 220, 208);
    let label = Color32::from_rgb(244, 238, 226);
    let pointer = Color32::from_rgb(248, 246, 238);
    let value = Color32::from_rgb(238, 206, 138);
    let centers = [40.0f32, 97.0, 154.0, 211.0, 268.0, 325.0, 382.0, 439.0];
    for (index, cx) in centers.iter().enumerate() {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                label_y: Some(302.0),
                label_size: 5.8,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    *cx,
                    272.0,
                    13.0,
                    18.0,
                    KnobKind::SslGrey,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        490.0,
        272.0,
        8,
        "ON",
        "OFF",
        5.2,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(168, 162, 150),
        Color32::from_rgb(148, 150, 144),
        Color32::from_rgb(236, 236, 228),
    );
}

fn vintage_vari_mu_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 336.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        336.0,
        Color32::from_rgb(30, 38, 33),
        true,
        65,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        336.0,
        5.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 16, 13), 1.4)),
    );
    for x in [0.0f32, 500.0] {
        hw_box(
            &painter,
            c,
            x,
            0.0,
            20.0,
            336.0,
            0.0,
            Color32::from_rgb(18, 23, 20),
            Some((Color32::from_rgb(8, 11, 9), 1.0)),
        );
        for y in [42.0f32, 280.0] {
            hw_box(
                &painter,
                c,
                x + 6.0,
                y,
                8.0,
                22.0,
                4.0,
                Color32::from_rgb(8, 10, 9),
                Some((Color32::from_rgb(62, 70, 64), 0.8)),
            );
        }
    }
    let cream = Color32::from_rgb(240, 232, 210);
    hw_label(
        &painter,
        c,
        260.0,
        18.0,
        Align2::CENTER_CENTER,
        "DCVA VARIGLOW 67",
        13.0,
        cream,
    );
    hw_label(
        &painter,
        c,
        260.0,
        36.0,
        Align2::CENTER_CENTER,
        "VARI-MU COMPRESSOR",
        6.2,
        Color32::from_rgb(196, 190, 170),
    );

    // Dual VU meters.
    let meters = [(64.0f32, 78.0, vu_l), (290.0, 78.0, vu_r)];
    for (x, _y, level) in meters {
        hw_box(
            &painter,
            c,
            x,
            44.0,
            166.0,
            76.0,
            2.0,
            Color32::from_rgb(42, 42, 39),
            Some((Color32::from_rgb(112, 110, 102), 1.2)),
        );
        hw_box(
            &painter,
            c,
            x + 6.0,
            50.0,
            154.0,
            64.0,
            1.0,
            Color32::from_rgb(236, 219, 178),
            Some((Color32::from_rgb(90, 72, 44), 0.8)),
        );
        let face = c.rect(x + 9.0, 53.0, 148.0, 58.0);
        hw_vu_face(
            &painter,
            c,
            face,
            &[level],
            Color32::from_rgb(238, 221, 180),
            Color32::from_rgb(56, 44, 28),
            Color32::from_rgb(180, 48, 34),
            Some("VU"),
            None,
            true,
        );
    }
    // Glowing tubes between the meters.
    let glow = vu_l.max(vu_r).clamp(0.0, 1.0);
    for (i, tx) in [246.0f32, 274.0].into_iter().enumerate() {
        let center = c.p(tx, 82.0);
        let glass = c.rect(tx - 9.0, 54.0, 18.0, 56.0);
        painter.rect_filled(
            glass,
            c.s(7.0),
            Color32::from_rgba_unmultiplied(255, 188, 110, 22),
        );
        painter.rect_stroke(
            glass,
            c.s(7.0),
            Stroke::new(c.stroke(1.1), Color32::from_rgb(154, 144, 124)),
            egui::StrokeKind::Inside,
        );
        let plate = c.rect(tx - 4.0, 68.0, 8.0, 24.0);
        painter.rect_filled(plate, c.s(1.0), Color32::from_rgb(76, 72, 66));
        painter.circle_filled(
            center,
            c.s(13.0),
            Color32::from_rgba_unmultiplied(255, 140, 56, (18.0 + glow * 55.0) as u8),
        );
        let filament = [
            c.p(tx - 3.0, 86.0),
            c.p(tx, 76.0 + i as f32),
            c.p(tx + 3.0, 86.0),
        ];
        painter.add(egui::Shape::line(
            filament.to_vec(),
            Stroke::new(c.stroke(1.5), Color32::from_rgb(255, 188, 96)),
        ));
    }
    // GR bar.
    let reduction_db = w
        .plugin
        .as_ref()
        .map_or(0.0, |plugin| plugin.meter().clamp(0.0, 1.0) * 60.0);
    hw_box(
        &painter,
        c,
        202.0,
        124.0,
        116.0,
        7.0,
        2.0,
        Color32::from_rgb(16, 18, 16),
        Some((Color32::from_rgb(82, 86, 80), 0.8)),
    );
    let gr_width = ((reduction_db / 20.0).clamp(0.0, 1.0) * 110.0).max(0.0);
    if gr_width > 0.5 {
        hw_box(
            &painter,
            c,
            205.0,
            126.0,
            gr_width,
            3.0,
            1.0,
            Color32::from_rgb(214, 82, 54),
            None,
        );
    }
    hw_label(
        &painter,
        c,
        196.0,
        127.0,
        Align2::RIGHT_CENTER,
        "GR",
        5.6,
        Color32::from_rgb(204, 198, 180),
    );

    let tick = Color32::from_rgb(224, 216, 198);
    let label = Color32::from_rgb(244, 236, 216);
    let pointer = Color32::from_rgb(246, 240, 224);
    let value = Color32::from_rgb(238, 206, 138);
    let centers = [86.0f32, 202.0, 318.0, 434.0];
    let tc_labels = [
        (0.0, "1"),
        (0.2, "2"),
        (0.4, "3"),
        (0.6, "4"),
        (0.8, "5"),
        (1.0, "6"),
    ];
    let link_labels = [(0.0, "Ind"), (1.0, "Link")];
    for (i, cx) in centers.iter().enumerate() {
        let (param_index, opts) = match i {
            0 => (
                0usize,
                KnobOpts {
                    label_y: Some(202.0),
                    label_size: 6.8,
                    value_color: value,
                    ..KnobOpts::new(
                        0,
                        *cx,
                        162.0,
                        16.0,
                        22.0,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            ),
            1 => (
                1usize,
                KnobOpts {
                    tick_count: 5,
                    dots: true,
                    scale_labels: &tc_labels,
                    label_y: Some(202.0),
                    label_size: 6.8,
                    value_color: value,
                    ..KnobOpts::new(
                        1,
                        *cx,
                        162.0,
                        16.0,
                        22.0,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            ),
            2 => (
                3usize,
                KnobOpts {
                    label_y: Some(202.0),
                    label_size: 6.8,
                    value_color: value,
                    ..KnobOpts::new(
                        3,
                        *cx,
                        162.0,
                        16.0,
                        22.0,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            ),
            _ => (
                4usize,
                KnobOpts {
                    label_y: Some(202.0),
                    label_size: 6.8,
                    value_color: value,
                    ..KnobOpts::new(
                        4,
                        *cx,
                        162.0,
                        16.0,
                        22.0,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            ),
        };
        hw_knob_widget(ui, w, info, c, &painter, &opts);
        let _ = param_index;
    }
    for (i, cx) in centers.iter().enumerate() {
        let opts = match i {
            0 => KnobOpts {
                label_y: Some(286.0),
                label_size: 6.8,
                value_color: value,
                ..KnobOpts::new(
                    5,
                    *cx,
                    250.0,
                    16.0,
                    22.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
            1 => KnobOpts {
                label_y: Some(286.0),
                label_size: 6.8,
                value_color: value,
                ..KnobOpts::new(
                    6,
                    *cx,
                    250.0,
                    16.0,
                    22.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
            2 => KnobOpts {
                label_y: Some(286.0),
                label_size: 6.8,
                value_color: value,
                ..KnobOpts::new(
                    7,
                    *cx,
                    250.0,
                    16.0,
                    22.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
            _ => KnobOpts {
                tick_count: 1,
                dots: true,
                scale_labels: &link_labels,
                label_y: Some(286.0),
                label_size: 6.8,
                value_color: value,
                ..KnobOpts::new(
                    2,
                    *cx,
                    250.0,
                    16.0,
                    22.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        };
        hw_knob_widget(ui, w, info, c, &painter, &opts);
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        476.0,
        38.0,
        8,
        "ON",
        "OFF",
        5.0,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(168, 162, 150),
        Color32::from_rgb(148, 150, 144),
        Color32::from_rgb(236, 236, 228),
    );
    hw_label(
        &painter,
        c,
        260.0,
        318.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB AUDIO",
        6.0,
        Color32::from_rgb(176, 172, 158),
    );
}

fn vintage_tube_eq_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    _vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 260.0);
    // Blue-grey panel with silver rack ears.
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        Color32::from_rgb(65, 84, 106),
        true,
        50,
        9,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(28, 38, 50), 1.3)),
    );
    for x in [0.0f32, 502.0] {
        hw_brushed(
            &painter,
            c,
            x,
            0.0,
            18.0,
            260.0,
            Color32::from_rgb(190, 192, 187),
            false,
            10,
            10,
        );
        hw_box(
            &painter,
            c,
            x,
            0.0,
            18.0,
            260.0,
            0.0,
            Color32::TRANSPARENT,
            Some((Color32::from_rgb(96, 98, 94), 1.0)),
        );
        for y in [70.0f32, 190.0] {
            hw_box(
                &painter,
                c,
                x + 5.0,
                y,
                8.0,
                22.0,
                4.0,
                Color32::from_rgb(78, 82, 86),
                Some((Color32::from_rgb(38, 42, 46), 0.8)),
            );
        }
    }
    let cream = Color32::from_rgb(238, 234, 220);
    // Branding.
    hw_label(
        &painter,
        c,
        30.0,
        114.0,
        Align2::LEFT_CENTER,
        "DCVA TONE",
        8.8,
        cream,
    );
    hw_label(
        &painter,
        c,
        30.0,
        127.0,
        Align2::LEFT_CENTER,
        "PROGRAM EQUALIZER",
        5.8,
        cream,
    );
    hw_label(
        &painter,
        c,
        30.0,
        138.0,
        Align2::LEFT_CENTER,
        "MODEL EQ-1",
        5.8,
        cream,
    );
    hw_label(
        &painter,
        c,
        30.0,
        149.0,
        Align2::LEFT_CENTER,
        "PASSIVE TUBE",
        5.2,
        Color32::from_rgb(196, 204, 214),
    );

    let tick = Color32::from_rgb(228, 222, 208);
    let label = Color32::from_rgb(244, 238, 224);
    let pointer = Color32::from_rgb(246, 240, 224);
    let value = Color32::from_rgb(238, 210, 140);
    let scale_10 = [
        (0.0, "0"),
        (0.2, "2"),
        (0.4, "4"),
        (0.6, "6"),
        (0.8, "8"),
        (1.0, "10"),
    ];
    let top_knobs = [
        (0usize, 112.0f32, "Boost"),
        (1, 190.0, "Atten"),
        (3, 330.0, "Boost"),
        (4, 408.0, "Atten"),
    ];
    for (index, cx, name) in top_knobs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                scale_labels: &scale_10,
                label: Some(name),
                label_y: Some(36.0),
                label_size: 7.0,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    78.0,
                    18.0,
                    25.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    // Attenuator select trim knob top right.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 2,
            scale_labels: &[(0.0, "5"), (0.5, "10"), (1.0, "20")],
            label: Some("Atten Sel"),
            label_y: Some(36.0),
            label_size: 6.0,
            value_color: value,
            ..KnobOpts::new(
                7,
                464.0,
                78.0,
                11.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Bottom row: IN switch, low freq, bandwidth, high freq, pilot jewel, power.
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        82.0,
        180.0,
        8,
        "IN",
        "OUT",
        5.6,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(168, 176, 188),
        Color32::from_rgb(152, 156, 162),
        Color32::from_rgb(238, 238, 230),
    );
    let low_labels = [
        (0.0, "20"),
        (1.0 / 3.0, "30"),
        (2.0 / 3.0, "60"),
        (1.0, "100"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 3,
            scale_labels: &low_labels,
            label: Some("Low Frequency"),
            label_y: Some(218.0),
            label_size: 6.0,
            value_color: value,
            ..KnobOpts::new(
                2,
                154.0,
                180.0,
                14.0,
                19.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Bandwidth"),
            label_y: Some(218.0),
            label_size: 6.0,
            value_color: value,
            ..KnobOpts::new(
                6,
                258.0,
                180.0,
                14.0,
                19.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let high_labels = [
        (0.0, "3"),
        (1.0 / 6.0, "4"),
        (2.0 / 6.0, "5"),
        (3.0 / 6.0, "8"),
        (4.0 / 6.0, "10"),
        (5.0 / 6.0, "12"),
        (1.0, "16"),
    ];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 6,
            scale_labels: &high_labels,
            label: Some("High Frequency"),
            label_y: Some(218.0),
            label_size: 6.0,
            value_color: value,
            ..KnobOpts::new(
                5,
                356.0,
                180.0,
                14.0,
                19.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let power_on = w.values.get(9).copied().unwrap_or(1.0).round() >= 0.5;
    let jewel = c.p(430.0, 180.0);
    painter.circle_filled(
        jewel,
        c.s(9.0),
        Color32::from_rgba_unmultiplied(255, 70, 40, if power_on { 60 } else { 10 }),
    );
    painter.circle_filled(jewel, c.s(6.2), Color32::from_rgb(128, 130, 126));
    painter.circle_stroke(
        jewel,
        c.s(6.2),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(64, 66, 62)),
    );
    painter.circle_filled(
        jewel,
        c.s(4.0),
        if power_on {
            Color32::from_rgb(232, 62, 42)
        } else {
            Color32::from_rgb(92, 50, 44)
        },
    );
    painter.circle_filled(
        jewel + egui::vec2(-c.s(1.2), -c.s(1.2)),
        c.s(1.2),
        Color32::from_rgb(255, 222, 190),
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        472.0,
        180.0,
        9,
        "ON",
        "OFF",
        5.6,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(168, 176, 188),
        Color32::from_rgb(152, 156, 162),
        Color32::from_rgb(238, 238, 230),
    );
}

fn vintage_dimension_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 212.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        212.0,
        Color32::from_rgb(24, 24, 24),
        true,
        40,
        6,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        212.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(54, 54, 52), 1.2)),
    );
    // Rack handles.
    for x in [6.0f32, 496.0] {
        hw_box(
            &painter,
            c,
            x,
            16.0,
            18.0,
            180.0,
            3.0,
            Color32::from_rgb(34, 34, 34),
            Some((Color32::from_rgb(74, 74, 72), 1.0)),
        );
        hw_line(
            &painter,
            c,
            x + 3.0,
            20.0,
            x + 3.0,
            192.0,
            1.0,
            Color32::from_rgb(84, 84, 80),
        );
        hw_box(
            &painter,
            c,
            x + 4.0,
            34.0,
            10.0,
            34.0,
            3.0,
            Color32::from_rgb(12, 12, 12),
            Some((Color32::from_rgb(64, 64, 62), 0.8)),
        );
        hw_box(
            &painter,
            c,
            x + 4.0,
            144.0,
            10.0,
            34.0,
            3.0,
            Color32::from_rgb(12, 12, 12),
            Some((Color32::from_rgb(64, 64, 62), 0.8)),
        );
    }
    hw_box(
        &painter,
        c,
        34.0,
        8.0,
        452.0,
        196.0,
        2.0,
        Color32::from_rgb(28, 28, 28),
        Some((Color32::from_rgb(70, 70, 68), 1.0)),
    );
    let white = Color32::from_rgb(238, 238, 234);
    for x in [96.0f32, 340.0, 412.0] {
        hw_line(&painter, c, x, 16.0, x, 196.0, 1.0, white);
    }
    hw_label(
        &painter,
        c,
        65.0,
        42.0,
        Align2::CENTER_CENTER,
        "BYPASS",
        6.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        65.0,
        96.0,
        1,
        "ON",
        "OFF",
        5.4,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(178, 178, 172),
        Color32::from_rgb(138, 140, 136),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        198.0,
        42.0,
        Align2::CENTER_CENTER,
        "DIMENSION MODE",
        6.8,
        white,
    );
    let mode_param = &info.params[0];
    let current_mode = w
        .values
        .get(0)
        .copied()
        .unwrap_or(mode_param.default)
        .round()
        .clamp(0.0, 4.0) as usize;
    let mode_labels = ["OFF", "1", "2", "3", "4"];
    for (index, label) in mode_labels.iter().enumerate() {
        let x = 112.0 + index as f32 * 42.0;
        let rect = c.rect(x, 66.0, 34.0, 26.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("dim_mode", index)),
            egui::Sense::click(),
        );
        let active = current_mode == index;
        let hovered = response.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fill = if active {
            Color32::from_rgb(186, 48, 40)
        } else if hovered {
            Color32::from_rgb(242, 236, 214)
        } else {
            Color32::from_rgb(226, 220, 200)
        };
        painter.rect_filled(rect, c.s(2.0), fill);
        painter.rect_stroke(
            rect,
            c.s(2.0),
            Stroke::new(
                c.stroke(1.0),
                if active {
                    Color32::from_rgb(248, 180, 160)
                } else {
                    Color32::from_rgb(120, 116, 106)
                },
            ),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            *label,
            c.font(6.4),
            if active {
                Color32::from_rgb(255, 246, 236)
            } else {
                Color32::from_rgb(38, 36, 32)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 0, index as f32);
        }
        if hovered {
            response.on_hover_text(format!(
                "{}: {}",
                tr(mode_param.name),
                tr(mode_param.options[index])
            ));
        }
    }
    let remote_led = c.p(140.0, 120.0);
    painter.circle_filled(
        remote_led,
        c.s(6.0),
        Color32::from_rgba_unmultiplied(255, 70, 44, 40),
    );
    painter.circle_filled(remote_led, c.s(3.2), Color32::from_rgb(204, 62, 44));
    hw_label(
        &painter,
        c,
        140.0,
        134.0,
        Align2::CENTER_CENTER,
        "REMOTE",
        5.0,
        Color32::from_rgb(210, 208, 200),
    );
    let jack = c.p(140.0, 158.0);
    painter.circle_filled(jack, c.s(6.2), Color32::from_rgb(120, 120, 116));
    painter.circle_stroke(
        jack,
        c.s(6.2),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(54, 54, 52)),
    );
    painter.circle_filled(jack, c.s(3.4), Color32::from_rgb(18, 18, 18));

    // Output LED ladder.
    hw_label(
        &painter,
        c,
        376.0,
        42.0,
        Align2::CENTER_CENTER,
        "OUTPUT LEVEL",
        6.4,
        white,
    );
    let level = vu_l.max(vu_r).max(1e-5);
    let db = 20.0 * level.log10();
    let lit = (((db + 30.0) / 35.0).clamp(0.0, 1.0) * 10.0).ceil() as usize;
    for seg in 0..10 {
        let y = 162.0 - seg as f32 * 10.0;
        let on = seg < lit;
        let color = if on {
            if seg >= 8 {
                Color32::from_rgb(240, 96, 64)
            } else {
                Color32::from_rgb(206, 58, 44)
            }
        } else {
            Color32::from_rgb(62, 32, 28)
        };
        hw_box(&painter, c, 354.0, y, 16.0, 7.0, 1.0, color, None);
    }
    for (label, y) in [
        ("+5", 60.0f32),
        ("0", 88.0),
        ("-5", 110.0),
        ("-10", 132.0),
        ("-20", 152.0),
        ("-30", 170.0),
    ] {
        hw_label(
            &painter,
            c,
            374.0,
            y,
            Align2::LEFT_CENTER,
            label,
            5.0,
            white,
        );
    }
    hw_line(&painter, c, 374.0, 86.0, 384.0, 86.0, 1.0, white);

    // Logo, pilot jewel and power switch.
    hw_label(
        &painter,
        c,
        449.0,
        48.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        5.4,
        Color32::from_rgb(214, 66, 48),
    );
    hw_label(
        &painter,
        c,
        449.0,
        62.0,
        Align2::CENTER_CENTER,
        "DCVA WIDE D",
        7.0,
        white,
    );
    hw_label(
        &painter,
        c,
        449.0,
        74.0,
        Align2::CENTER_CENTER,
        "STEREO CHORUS",
        4.8,
        Color32::from_rgb(200, 198, 190),
    );
    let power_on = w.values.get(2).copied().unwrap_or(1.0).round() >= 0.5;
    let jewel = c.p(449.0, 96.0);
    painter.circle_filled(
        jewel,
        c.s(6.5),
        Color32::from_rgba_unmultiplied(255, 70, 44, if power_on { 55 } else { 10 }),
    );
    painter.circle_filled(
        jewel,
        c.s(3.6),
        if power_on {
            Color32::from_rgb(232, 66, 44)
        } else {
            Color32::from_rgb(92, 48, 42)
        },
    );
    painter.circle_filled(
        jewel + egui::vec2(-c.s(1.0), -c.s(1.0)),
        c.s(1.0),
        Color32::from_rgb(255, 220, 190),
    );
    hw_label(
        &painter,
        c,
        449.0,
        176.0,
        Align2::CENTER_CENTER,
        "POWER",
        5.0,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        449.0,
        136.0,
        2,
        "ON",
        "OFF",
        5.0,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(178, 178, 172),
        Color32::from_rgb(138, 140, 136),
        Color32::from_rgb(238, 238, 232),
    );
}

// ---------------------------------------------------------------------------
// Vintage Pack 3 faceplates
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub(super) fn hw_vertical_slider(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    param_index: usize,
    x: f32,
    y_top: f32,
    height: f32,
    track_color: Color32,
    handle_color: Color32,
    handle_line: Color32,
    handle_width: f32,
    label: Option<&str>,
    label_y: f32,
    label_size: f32,
    label_color: Color32,
) {
    let param = &info.params[param_index];
    let hit = c.rect(x - 13.0, y_top - 6.0, 26.0, height + 12.0);
    let id = ui.scope_id().with(("hw_slider", info.id, param_index));
    let response = ui.interact(hit, id, egui::Sense::click_and_drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let top = c.p(x, y_top).y;
        let bottom = c.p(x, y_top + height).y;
        let t = ((pos.y - top) / (bottom - top).max(1.0)).clamp(0.0, 1.0);
        let new_value = norm_param(param, 1.0 - t);
        if hw_apply_value(w, info, param_index, new_value) {
            // value updated in w; nothing else to do
        }
    }
    if response.double_clicked() {
        hw_apply_value(w, info, param_index, param.default);
    }
    let value = w.values.get(param_index).copied().unwrap_or(param.default);
    let norm = param_norm(param, value).clamp(0.0, 1.0);
    let top = c.p(x, y_top);
    let bottom = c.p(x, y_top + height);
    painter.line_segment([top, bottom], Stroke::new(c.stroke(3.0), track_color));
    for tick in 0..=8 {
        let t = tick as f32 / 8.0;
        let y = y_top + height * t;
        let half = if tick % 2 == 0 { 12.0 } else { 7.0 };
        hw_line(painter, c, x - half, y, x + half, y, 0.9, track_color);
    }
    let handle_y = y_top + (1.0 - norm) * height;
    let handle = c.rect(x - handle_width * 0.5, handle_y - 4.5, handle_width, 9.0);
    painter.rect_filled(
        handle.translate(egui::vec2(c.s(1.0), c.s(1.5))),
        c.s(1.5),
        Color32::from_rgba_unmultiplied(0, 0, 0, 70),
    );
    painter.rect_filled(handle, c.s(1.5), handle_color);
    painter.rect_stroke(
        handle,
        c.s(1.5),
        Stroke::new(c.stroke(0.9), dim(handle_color, 0.45)),
        egui::StrokeKind::Inside,
    );
    hw_line(
        painter,
        c,
        x - handle_width * 0.32,
        handle_y,
        x + handle_width * 0.32,
        handle_y,
        1.0,
        handle_line,
    );
    let label_text = label.map(tr).unwrap_or_else(|| tr(param.name));
    hw_label(
        painter,
        c,
        x,
        label_y,
        Align2::CENTER_CENTER,
        &label_text,
        label_size,
        label_color,
    );
    if response.hovered() {
        response.on_hover_text(format!(
            "{}: {}",
            tr(param.name),
            format_stock_value(param, value)
        ));
    }
}

fn vintage_master_eq_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 272.0);
    // Silver rack ears and trim, slate panel.
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        272.0,
        Color32::from_rgb(184, 185, 180),
        false,
        26,
        10,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        272.0,
        3.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(64, 66, 62), 1.2)),
    );
    for x in [0.0f32, 498.0] {
        hw_box(
            &painter,
            c,
            x,
            4.0,
            22.0,
            264.0,
            0.0,
            Color32::from_rgb(190, 191, 186),
            Some((Color32::from_rgb(96, 98, 94), 1.0)),
        );
        for y in [34.0f32, 210.0] {
            hw_box(
                &painter,
                c,
                x + 4.0,
                y,
                14.0,
                24.0,
                7.0,
                Color32::from_rgb(112, 114, 110),
                Some((Color32::from_rgb(52, 54, 50), 0.9)),
            );
        }
    }
    hw_brushed(
        &painter,
        c,
        22.0,
        4.0,
        476.0,
        264.0,
        Color32::from_rgb(78, 80, 94),
        false,
        70,
        8,
    );
    hw_box(
        &painter,
        c,
        22.0,
        4.0,
        476.0,
        264.0,
        0.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(30, 32, 38), 1.2)),
    );
    hw_line(
        &painter,
        c,
        23.0,
        5.5,
        497.0,
        5.5,
        1.0,
        Color32::from_rgb(146, 148, 160),
    );
    for (x, y) in [
        (34.0f32, 14.0f32),
        (486.0, 14.0),
        (34.0, 258.0),
        (486.0, 258.0),
        (198.0, 14.0),
        (322.0, 14.0),
        (198.0, 258.0),
        (322.0, 258.0),
        (260.0, 260.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            2.7,
            Color32::from_rgb(154, 156, 160),
            Color32::from_rgb(58, 60, 66),
            0.7,
        );
    }
    let cream = Color32::from_rgb(242, 238, 226);
    hw_label(
        &painter,
        c,
        260.0,
        14.0,
        Align2::CENTER_CENTER,
        "DCVA",
        7.0,
        cream,
    );
    hw_label(
        &painter,
        c,
        260.0,
        28.0,
        Align2::CENTER_CENTER,
        "MASTER EQ-M",
        9.0,
        cream,
    );
    hw_label(
        &painter,
        c,
        260.0,
        246.0,
        Align2::CENTER_CENTER,
        "STEREO MASTERING EQUALIZER",
        6.2,
        Color32::from_rgb(220, 218, 226),
    );

    // Centre controls: blue IN indicators, power toggle, output and Q trims.
    let in_on = w.values.get(8).copied().unwrap_or(1.0).round() >= 0.5;
    for (x, label) in [(224.0f32, "IN"), (296.0, "IN")] {
        let rect = c.rect(x - 10.0, 64.0, 20.0, 20.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("master_in", info.id, x as i32)),
            egui::Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let jewel = c.p(x, 74.0);
        painter.circle_filled(
            jewel,
            c.s(8.0),
            Color32::from_rgba_unmultiplied(80, 170, 255, if in_on { 70 } else { 12 }),
        );
        painter.circle_filled(
            jewel,
            c.s(4.8),
            if in_on {
                Color32::from_rgb(86, 178, 255)
            } else {
                Color32::from_rgb(44, 74, 104)
            },
        );
        painter.circle_filled(
            jewel + egui::vec2(-c.s(1.4), -c.s(1.4)),
            c.s(1.4),
            Color32::from_rgb(222, 242, 255),
        );
        hw_label(
            &painter,
            c,
            x,
            56.0,
            Align2::CENTER_CENTER,
            label,
            5.2,
            cream,
        );
        if response.clicked() {
            hw_apply_value(w, info, 8, if in_on { 0.0 } else { 1.0 });
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(info.params[8].name),
                tr(info.params[8].options[if in_on { 1 } else { 0 }])
            ));
        }
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        260.0,
        202.0,
        9,
        "ON",
        "OFF",
        4.8,
        cream,
        Color32::from_rgb(164, 168, 182),
        Color32::from_rgb(154, 156, 164),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        260.0,
        166.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        cream,
    );
    let tick = Color32::from_rgb(224, 222, 212);
    let label = Color32::from_rgb(244, 240, 230);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Output"),
            label_y: Some(150.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                7,
                232.0,
                128.0,
                10.0,
                14.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Mid Q"),
            label_y: Some(150.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                4,
                288.0,
                128.0,
                10.0,
                14.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Two mirrored channel strips (both linked to the same stereo controls).
    let columns = [
        (0usize, 1usize, "Low", "Low Hz"),
        (2, 3, "Mid", "Mid Hz"),
        (5, 6, "High", "High Hz"),
        (4, 7, "Mid Q", "Output"),
    ];
    for offset in [0.0f32, 292.0] {
        let strip_x = 34.0 + offset;
        hw_box(
            &painter,
            c,
            strip_x,
            12.0,
            164.0,
            242.0,
            3.0,
            Color32::TRANSPARENT,
            Some((Color32::from_rgb(54, 56, 68), 0.8)),
        );
        for (col, (top_param, bottom_param, top_name, bottom_name)) in columns.iter().enumerate() {
            let cx = strip_x + 22.0 + col as f32 * 38.0;
            // Small black switch/LED plate above each band.
            hw_box(
                &painter,
                c,
                cx - 16.0,
                18.0,
                32.0,
                28.0,
                2.0,
                Color32::from_rgb(24, 24, 27),
                Some((Color32::from_rgb(92, 92, 96), 0.8)),
            );
            let gain_val = w.values.get(*top_param).copied().unwrap_or(0.0);
            let boost = gain_val >= 0.0;
            let led_green = c.p(cx - 7.0, 27.0);
            let led_red = c.p(cx + 7.0, 27.0);
            painter.circle_filled(
                led_green,
                c.s(2.6),
                if boost && *top_param != 4 {
                    Color32::from_rgb(64, 214, 86)
                } else {
                    Color32::from_rgb(32, 68, 40)
                },
            );
            painter.circle_filled(
                led_red,
                c.s(2.6),
                if !boost && *top_param != 4 {
                    Color32::from_rgb(232, 62, 48)
                } else {
                    Color32::from_rgb(76, 34, 30)
                },
            );
            hw_label(
                &painter,
                c,
                cx - 7.0,
                39.0,
                Align2::CENTER_CENTER,
                if *top_param == 4 { "Q" } else { "BST" },
                4.6,
                cream,
            );
            hw_label(
                &painter,
                c,
                cx + 7.0,
                39.0,
                Align2::CENTER_CENTER,
                if *top_param == 4 { "OUT" } else { "CUT" },
                4.6,
                cream,
            );
            hw_knob_widget(
                ui,
                w,
                info,
                c,
                &painter,
                &KnobOpts {
                    tick_count: 10,
                    label: Some(top_name),
                    label_y: Some(118.0),
                    label_size: 5.6,
                    value_color: value,
                    ..KnobOpts::new(
                        *top_param,
                        cx,
                        94.0,
                        12.0,
                        15.5,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            );
            hw_knob_widget(
                ui,
                w,
                info,
                c,
                &painter,
                &KnobOpts {
                    tick_count: 10,
                    label: Some(bottom_name),
                    label_y: Some(212.0),
                    label_size: 5.6,
                    value_color: value,
                    ..KnobOpts::new(
                        *bottom_param,
                        cx,
                        184.0,
                        12.0,
                        15.5,
                        KnobKind::BlackBakelite,
                        tick,
                        label,
                        pointer,
                    )
                },
            );
        }
    }
}

fn vintage_digital_reverb_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 392.0);
    if w.panel_open {
        vintage_digital_reverb_board_ui(ui, w, info, c, &painter);
        return;
    }
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        392.0,
        6.0,
        Color32::from_rgb(26, 26, 25),
        Some((Color32::from_rgb(10, 10, 9), 1.4)),
    );
    hw_brushed(
        &painter,
        c,
        16.0,
        12.0,
        488.0,
        368.0,
        Color32::from_rgb(214, 208, 190),
        true,
        50,
        9,
    );
    hw_box(
        &painter,
        c,
        16.0,
        12.0,
        488.0,
        368.0,
        3.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(76, 72, 62), 1.2)),
    );
    let dark = Color32::from_rgb(38, 36, 32);
    // Red LED display.
    hw_box(
        &painter,
        c,
        64.0,
        22.0,
        392.0,
        54.0,
        3.0,
        Color32::from_rgb(18, 12, 10),
        Some((Color32::from_rgb(70, 66, 60), 1.2)),
    );
    let program = w
        .values
        .get(0)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 7.0) as usize;
    let decay = w.values.get(1).copied().unwrap_or(2.2);
    let red = Color32::from_rgb(240, 72, 48);
    hw_label(
        &painter,
        c,
        86.0,
        42.0,
        Align2::LEFT_CENTER,
        &format!("{:02}", program + 1),
        15.0,
        red,
    );
    hw_label(
        &painter,
        c,
        86.0,
        62.0,
        Align2::LEFT_CENTER,
        "PROGRAM",
        5.2,
        red,
    );
    hw_label(
        &painter,
        c,
        434.0,
        42.0,
        Align2::RIGHT_CENTER,
        &format!("{decay:.1}"),
        15.0,
        red,
    );
    hw_label(
        &painter,
        c,
        434.0,
        62.0,
        Align2::RIGHT_CENTER,
        "sec",
        5.2,
        red,
    );
    hw_label(
        &painter,
        c,
        260.0,
        42.0,
        Align2::CENTER_CENTER,
        "DCVA REVERB 24",
        8.0,
        red,
    );
    hw_label(
        &painter,
        c,
        260.0,
        60.0,
        Align2::CENTER_CENTER,
        "DIGITAL REVERB",
        5.6,
        Color32::from_rgb(180, 70, 56),
    );

    // Program buttons row.
    let program_param = &info.params[0];
    hw_label(
        &painter,
        c,
        260.0,
        86.0,
        Align2::CENTER_CENTER,
        "PROGRAM",
        5.6,
        dark,
    );
    for index in 0..8 {
        let x = 30.0 + index as f32 * 57.5;
        let rect = c.rect(x, 94.0, 53.0, 32.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("rev_prog", index)),
            egui::Sense::click(),
        );
        let active = program == index;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let led = c.p(x + 26.5, 90.0);
        painter.circle_filled(
            led,
            c.s(3.0),
            if active {
                Color32::from_rgb(244, 66, 44)
            } else {
                Color32::from_rgb(84, 38, 30)
            },
        );
        if active {
            painter.circle_filled(
                led,
                c.s(6.0),
                Color32::from_rgba_unmultiplied(255, 70, 40, 50),
            );
        }
        hw_box(
            &painter,
            c,
            x,
            94.0,
            53.0,
            32.0,
            2.0,
            if active {
                Color32::from_rgb(52, 50, 46)
            } else {
                Color32::from_rgb(36, 34, 31)
            },
            Some((Color32::from_rgb(78, 74, 68), 1.0)),
        );
        hw_label(
            &painter,
            c,
            x + 26.5,
            110.0,
            Align2::CENTER_CENTER,
            &format!("{}", index + 1),
            6.4,
            if active {
                Color32::from_rgb(244, 238, 224)
            } else {
                Color32::from_rgb(186, 180, 166)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 0, index as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(program_param.name),
                tr(program_param.options[index])
            ));
        }
    }

    // Function button pairs row: diffusion, enhancement, optimization, power.
    let pair_params = [
        (9usize, "DIFFUSION"),
        (10, "ENHANCE"),
        (11, "OPTIMIZE"),
        (12, "POWER"),
    ];
    for (pair, (param_index, pair_label)) in pair_params.iter().enumerate() {
        let base_x = 30.0 + pair as f32 * 115.0;
        let param = &info.params[*param_index];
        let current = w
            .values
            .get(*param_index)
            .copied()
            .unwrap_or(param.default)
            .round()
            >= 0.5;
        for side in 0..2 {
            let x = base_x + side as f32 * 55.0;
            let rect = c.rect(x, 150.0, 53.0, 30.0);
            let response = ui.interact(
                rect,
                ui.scope_id().with(("rev_fn", pair, side)),
                egui::Sense::click(),
            );
            let active = current == (side == 1);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let led = c.p(x + 26.5, 145.0);
            painter.circle_filled(
                led,
                c.s(2.8),
                if active {
                    Color32::from_rgb(244, 66, 44)
                } else {
                    Color32::from_rgb(84, 38, 30)
                },
            );
            hw_box(
                &painter,
                c,
                x,
                150.0,
                53.0,
                30.0,
                2.0,
                if active {
                    Color32::from_rgb(52, 50, 46)
                } else {
                    Color32::from_rgb(36, 34, 31)
                },
                Some((Color32::from_rgb(78, 74, 68), 1.0)),
            );
            hw_label(
                &painter,
                c,
                x + 26.5,
                165.0,
                Align2::CENTER_CENTER,
                if side == 0 { "OFF" } else { "ON" },
                5.4,
                if active {
                    Color32::from_rgb(244, 238, 224)
                } else {
                    Color32::from_rgb(186, 180, 166)
                },
            );
            if response.clicked() {
                hw_apply_value(w, info, *param_index, side as f32);
            }
            if response.hovered() {
                response.on_hover_text(format!("{}: {}", tr(param.name), tr(param.options[side])));
            }
        }
        hw_label(
            &painter,
            c,
            base_x + 54.0,
            190.0,
            Align2::CENTER_CENTER,
            pair_label,
            5.0,
            dark,
        );
    }

    // Six vertical sliders plus Decay.
    let sliders: [(usize, &str); 7] = [
        (3, "Bass"),
        (4, "Mid"),
        (5, "X-Over"),
        (6, "Treble"),
        (7, "Depth"),
        (2, "Pre-Dly"),
        (1, "Decay"),
    ];
    let xs = [48.0f32, 116.0, 184.0, 252.0, 320.0, 388.0, 456.0];
    for (i, (param_index, name)) in sliders.iter().enumerate() {
        hw_vertical_slider(
            ui,
            w,
            info,
            c,
            &painter,
            *param_index,
            xs[i],
            220.0,
            104.0,
            Color32::from_rgb(54, 52, 46),
            Color32::from_rgb(44, 42, 38),
            Color32::from_rgb(120, 116, 106),
            36.0,
            Some(name),
            340.0,
            5.4,
            dark,
        );
    }
    hw_label(
        &painter,
        c,
        260.0,
        366.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  1980s DIGITAL REVERB",
        5.4,
        Color32::from_rgb(86, 82, 74),
    );
    // Working OPEN lid button (top right), matching the hardware reference.
    let open_rect = c.rect(458.0, 24.0, 44.0, 48.0);
    let open_response = ui.interact(
        open_rect,
        ui.scope_id().with(("rev_open", info.id)),
        egui::Sense::click(),
    );
    if open_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        hw_box(
            &painter,
            c,
            458.0,
            24.0,
            44.0,
            48.0,
            3.0,
            Color32::from_rgba_unmultiplied(40, 38, 32, 28),
            Some((Color32::from_rgb(90, 84, 70), 1.0)),
        );
    }
    let open_ink = Color32::from_rgb(48, 46, 40);
    hw_line(&painter, c, 473.0, 42.0, 480.0, 35.0, 1.4, open_ink);
    hw_line(&painter, c, 480.0, 35.0, 487.0, 42.0, 1.4, open_ink);
    hw_label(
        &painter,
        c,
        480.0,
        56.0,
        Align2::CENTER_CENTER,
        "OPEN",
        5.0,
        open_ink,
    );
    if open_response.clicked() {
        w.panel_open = true;
    }
}

fn vintage_digital_reverb_board_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
) {
    // Internal service board view: dark chassis, green PCB, working Mix and trim controls.
    hw_box(
        painter,
        c,
        0.0,
        0.0,
        520.0,
        392.0,
        6.0,
        Color32::from_rgb(24, 24, 23),
        Some((Color32::from_rgb(9, 9, 8), 1.4)),
    );
    hw_box(
        painter,
        c,
        16.0,
        12.0,
        488.0,
        368.0,
        3.0,
        Color32::from_rgb(16, 58, 38),
        Some((Color32::from_rgb(6, 28, 18), 1.2)),
    );
    for index in 0..220 {
        let x = 18.0 + hw_hash(index as u32 + 71) * 484.0;
        let y = 14.0 + hw_hash(index as u32 + 900) * 364.0;
        painter.circle_filled(
            c.p(x, y),
            c.s(0.6),
            if index % 2 == 0 {
                Color32::from_rgba_unmultiplied(150, 224, 170, 14)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 22)
            },
        );
    }
    let trace = Color32::from_rgb(136, 120, 58);
    let traces: [&[(f32, f32)]; 6] = [
        &[(30.0, 104.0), (58.0, 104.0), (70.0, 116.0), (70.0, 146.0)],
        &[(70.0, 252.0), (70.0, 286.0), (100.0, 316.0), (236.0, 316.0)],
        &[
            (100.0, 146.0),
            (100.0, 128.0),
            (244.0, 128.0),
            (258.0, 142.0),
            (292.0, 142.0),
        ],
        &[
            (258.0, 104.0),
            (258.0, 118.0),
            (270.0, 130.0),
            (270.0, 162.0),
        ],
        &[
            (350.0, 234.0),
            (350.0, 264.0),
            (330.0, 284.0),
            (330.0, 292.0),
        ],
        &[
            (442.0, 234.0),
            (442.0, 258.0),
            (458.0, 274.0),
            (458.0, 292.0),
        ],
    ];
    for path in traces {
        for pair in path.windows(2) {
            hw_line(
                painter, c, pair[0].0, pair[0].1, pair[1].0, pair[1].1, 1.5, trace,
            );
        }
    }
    let gold = Color32::from_rgb(198, 168, 82);
    for (x, y) in [
        (30.0f32, 104.0f32),
        (70.0, 146.0),
        (70.0, 252.0),
        (236.0, 316.0),
        (100.0, 146.0),
        (292.0, 142.0),
        (258.0, 104.0),
        (270.0, 162.0),
        (350.0, 234.0),
        (330.0, 292.0),
        (442.0, 234.0),
        (458.0, 292.0),
    ] {
        painter.circle_filled(c.p(x, y), c.s(2.5), gold);
        painter.circle_filled(c.p(x, y), c.s(1.0), Color32::from_rgb(14, 44, 28));
    }
    // Decorative ICs and capacitors (non-interactive hardware detail).
    for (x, y, cw, ch, name) in [
        (250.0f32, 292.0f32, 112.0f32, 42.0f32, "U12"),
        (392.0, 292.0, 72.0, 42.0, "U7"),
    ] {
        for pin in 0..8 {
            let px = x + 8.0 + pin as f32 * ((cw - 16.0) / 7.0);
            hw_box(
                painter,
                c,
                px - 1.6,
                y - 5.0,
                3.2,
                5.0,
                0.6,
                Color32::from_rgb(176, 180, 172),
                None,
            );
            hw_box(
                painter,
                c,
                px - 1.6,
                y + ch,
                3.2,
                5.0,
                0.6,
                Color32::from_rgb(176, 180, 172),
                None,
            );
        }
        hw_box(
            painter,
            c,
            x,
            y,
            cw,
            ch,
            1.5,
            Color32::from_rgb(24, 24, 25),
            Some((Color32::from_rgb(64, 64, 62), 0.8)),
        );
        hw_label(
            painter,
            c,
            x + cw * 0.5,
            y + ch * 0.5,
            Align2::CENTER_CENTER,
            name,
            5.0,
            Color32::from_rgb(168, 166, 154),
        );
    }
    for (x, y, r) in [
        (52.0f32, 312.0f32, 7.0f32),
        (64.0, 330.0, 5.0),
        (482.0, 72.0, 6.0),
    ] {
        painter.circle_filled(c.p(x, y), c.s(r), Color32::from_rgb(38, 46, 78));
        painter.circle_stroke(
            c.p(x, y),
            c.s(r),
            Stroke::new(c.stroke(0.8), Color32::from_rgb(142, 152, 186)),
        );
        painter.circle_filled(
            c.p(x - r * 0.25, y - r * 0.25),
            c.s(r * 0.3),
            Color32::from_rgb(176, 188, 216),
        );
    }
    let cream = Color32::from_rgb(238, 228, 196);
    let muted = Color32::from_rgb(174, 190, 160);
    hw_label(
        painter,
        c,
        28.0,
        28.0,
        Align2::LEFT_CENTER,
        "DCVA REVERB 24",
        8.6,
        cream,
    );
    hw_label(
        painter,
        c,
        28.0,
        44.0,
        Align2::LEFT_CENTER,
        "INTERNAL SERVICE BOARD",
        5.2,
        muted,
    );
    hw_label(
        painter,
        c,
        140.0,
        96.0,
        Align2::CENTER_CENTER,
        "DRY / WET MIX",
        5.8,
        muted,
    );
    hw_label(
        painter,
        c,
        366.0,
        96.0,
        Align2::CENTER_CENTER,
        "CALIBRATION TRIMS",
        5.8,
        muted,
    );
    let tick = Color32::from_rgb(224, 208, 156);
    let label = Color32::from_rgb(242, 232, 204);
    let pointer = Color32::from_rgb(248, 244, 232);
    let value = Color32::from_rgb(238, 206, 138);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Mix"),
            label_y: Some(272.0),
            label_size: 7.0,
            value_color: value,
            ..KnobOpts::new(
                8,
                140.0,
                188.0,
                36.0,
                48.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Input Trim"),
            label_y: Some(242.0),
            label_size: 5.8,
            value_color: value,
            ..KnobOpts::new(
                13,
                320.0,
                188.0,
                19.0,
                25.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Output Trim"),
            label_y: Some(242.0),
            label_size: 5.8,
            value_color: value,
            ..KnobOpts::new(
                14,
                412.0,
                188.0,
                19.0,
                25.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_label(
        painter,
        c,
        260.0,
        366.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  REVERB 24 SERVICE BOARD  ·  MIX / INPUT / OUTPUT",
        5.0,
        muted,
    );
    // Working CLOSE button (top right).
    let close_rect = c.rect(446.0, 18.0, 54.0, 48.0);
    let close_response = ui.interact(
        close_rect,
        ui.scope_id().with(("rev_close", info.id)),
        egui::Sense::click(),
    );
    if close_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        hw_box(
            painter,
            c,
            446.0,
            18.0,
            54.0,
            48.0,
            3.0,
            Color32::from_rgba_unmultiplied(240, 230, 190, 26),
            Some((cream, 1.0)),
        );
    }
    hw_line(painter, c, 467.0, 33.0, 473.0, 39.0, 1.4, cream);
    hw_line(painter, c, 473.0, 39.0, 479.0, 33.0, 1.4, cream);
    hw_label(
        painter,
        c,
        473.0,
        52.0,
        Align2::CENTER_CENTER,
        "CLOSE",
        5.0,
        cream,
    );
    if close_response.clicked() {
        w.panel_open = false;
    }
}

fn vintage_harmonizer_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 280.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        280.0,
        Color32::from_rgb(30, 30, 29),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        280.0,
        5.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 12, 11), 1.3)),
    );
    for (x, y) in [
        (14.0f32, 14.0f32),
        (506.0, 14.0),
        (14.0, 266.0),
        (506.0, 266.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.0,
            Color32::from_rgb(74, 74, 72),
            Color32::from_rgb(20, 20, 19),
            0.6,
        );
    }
    let white = Color32::from_rgb(238, 236, 228);
    hw_label(
        &painter,
        c,
        22.0,
        24.0,
        Align2::LEFT_CENTER,
        "DCVA HARMO 91",
        9.6,
        white,
    );
    hw_label(
        &painter,
        c,
        498.0,
        24.0,
        Align2::RIGHT_CENTER,
        "DONTREECRAB CLOCK WORKS",
        5.6,
        white,
    );
    let tick = Color32::from_rgb(222, 218, 208);
    let label = Color32::from_rgb(242, 238, 226);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);

    // Outlined knob boxes.
    let boxes = [
        (40.0f32, 126.0f32),
        (134.0, 220.0),
        (374.0, 430.0),
        (438.0, 500.0),
    ];
    for (x0, x1) in boxes {
        hw_outline(&painter, c, x0, 42.0, x1 - x0, 102.0, 2.0, white, 1.0);
    }
    let knob_defs = [
        (4usize, 83.0f32, 17.0, 23.0, "Input"),
        (2, 177.0, 17.0, 23.0, "Feedback"),
        (0, 402.0, 16.0, 22.0, "Pitch"),
        (3, 469.0, 15.0, 21.0, "Anti-Fb"),
    ];
    for (index, cx, radius, scale, name) in knob_defs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(134.0),
                label_size: 5.6,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    88.0,
                    radius,
                    scale,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    // Red LED pitch-ratio display.
    hw_box(
        &painter,
        c,
        228.0,
        42.0,
        138.0,
        102.0,
        2.0,
        Color32::from_rgb(14, 12, 11),
        Some((Color32::from_rgb(68, 68, 64), 1.0)),
    );
    let pitch = w.values.get(0).copied().unwrap_or(0.0);
    let ratio = 2.0f32.powf(pitch / 12.0);
    hw_label(
        &painter,
        c,
        297.0,
        62.0,
        Align2::CENTER_CENTER,
        "HARMONIZER",
        6.4,
        Color32::from_rgb(210, 206, 194),
    );
    hw_label(
        &painter,
        c,
        297.0,
        88.0,
        Align2::CENTER_CENTER,
        &format!("{ratio:.3}"),
        16.0,
        Color32::from_rgb(244, 76, 52),
    );
    hw_label(
        &painter,
        c,
        297.0,
        118.0,
        Align2::CENTER_CENTER,
        "PITCH RATIO",
        5.4,
        Color32::from_rgb(200, 196, 184),
    );

    // Delay and Mix knobs bottom left.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Delay"),
            label_y: Some(226.0),
            label_size: 5.6,
            value_color: value,
            ..KnobOpts::new(
                1,
                76.0,
                190.0,
                14.0,
                19.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Mix"),
            label_y: Some(226.0),
            label_size: 5.6,
            value_color: value,
            ..KnobOpts::new(
                5,
                160.0,
                190.0,
                14.0,
                19.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Delay Only and Power toggles + extra delay buttons.
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        250.0,
        190.0,
        6,
        "ON",
        "OFF",
        5.2,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(170, 168, 158),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        250.0,
        222.0,
        Align2::CENTER_CENTER,
        "DELAY ONLY",
        4.8,
        white,
    );
    let extra = &info.params[7];
    let current_extra = w
        .values
        .get(7)
        .copied()
        .unwrap_or(extra.default)
        .round()
        .clamp(0.0, 3.0) as usize;
    hw_label(
        &painter,
        c,
        368.0,
        166.0,
        Align2::CENTER_CENTER,
        "ADD'L DELAY",
        5.0,
        white,
    );
    for (i, label_text) in ["7.5", "15", "30", "60"].iter().enumerate() {
        let x = 312.0 + i as f32 * 38.0;
        let rect = c.rect(x, 176.0, 34.0, 24.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("harm_extra", i)),
            egui::Sense::click(),
        );
        let active = current_extra == i;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        hw_box(
            &painter,
            c,
            x,
            176.0,
            34.0,
            24.0,
            2.0,
            if active {
                Color32::from_rgb(230, 224, 206)
            } else {
                Color32::from_rgb(52, 50, 46)
            },
            Some((Color32::from_rgb(110, 108, 100), 1.0)),
        );
        hw_label(
            &painter,
            c,
            x + 17.0,
            188.0,
            Align2::CENTER_CENTER,
            label_text,
            5.2,
            if active {
                Color32::from_rgb(34, 32, 28)
            } else {
                Color32::from_rgb(224, 220, 208)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 7, i as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!("{}: {}", tr(extra.name), tr(extra.options[i])));
        }
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        474.0,
        190.0,
        8,
        "ON",
        "OFF",
        5.2,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(170, 168, 158),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        474.0,
        222.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
    hw_label(
        &painter,
        c,
        260.0,
        258.0,
        Align2::CENTER_CENTER,
        "MODEL H 91  ·  DONTREECRAB",
        5.4,
        Color32::from_rgb(176, 174, 164),
    );
}

fn vintage_digital_delay_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 280.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        280.0,
        Color32::from_rgb(28, 28, 28),
        true,
        55,
        6,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        280.0,
        5.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(10, 10, 10), 1.3)),
    );
    let white = Color32::from_rgb(238, 238, 232);
    hw_label(
        &painter,
        c,
        22.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCVA DELAY 290",
        9.4,
        white,
    );
    hw_label(
        &painter,
        c,
        498.0,
        22.0,
        Align2::RIGHT_CENTER,
        "DYNAMIC DIGITAL DELAY",
        5.4,
        white,
    );
    // LED displays.
    let display = |x: f32, label: &str, text: &str| {
        hw_outline(&painter, c, x, 40.0, 120.0, 52.0, 2.0, white, 1.0);
        hw_box(
            &painter,
            c,
            x + 8.0,
            48.0,
            104.0,
            26.0,
            1.5,
            Color32::from_rgb(16, 11, 10),
            Some((Color32::from_rgb(64, 60, 56), 0.8)),
        );
        hw_label(
            &painter,
            c,
            x + 60.0,
            61.0,
            Align2::CENTER_CENTER,
            text,
            11.0,
            Color32::from_rgb(242, 76, 52),
        );
        hw_label(
            &painter,
            c,
            x + 60.0,
            83.0,
            Align2::CENTER_CENTER,
            label,
            5.2,
            white,
        );
    };
    let delay = w.values.get(0).copied().unwrap_or(320.0);
    let feedback = w.values.get(1).copied().unwrap_or(35.0);
    let modulation = w.values.get(2).copied().unwrap_or(10.0);
    display(38.0, "DELAY TIME ms", &format!("{delay:.0}"));
    display(174.0, "FEEDBACK %", &format!("{feedback:.0}"));
    display(310.0, "MODULATION %", &format!("{modulation:.0}"));
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        472.0,
        66.0,
        7,
        "ON",
        "OFF",
        5.0,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(172, 172, 166),
        Color32::from_rgb(142, 144, 140),
        Color32::from_rgb(238, 238, 232),
    );

    // Mode buttons.
    let mode_param = &info.params[3];
    let current_mode = w
        .values
        .get(3)
        .copied()
        .unwrap_or(mode_param.default)
        .round()
        .clamp(0.0, 2.0) as usize;
    for (i, label) in ["STEREO", "PING-PONG", "WIDE"].iter().enumerate() {
        let x = 48.0 + i as f32 * 104.0;
        let rect = c.rect(x, 112.0, 96.0, 28.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("dly_mode", i)),
            egui::Sense::click(),
        );
        let active = current_mode == i;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        hw_box(
            &painter,
            c,
            x,
            112.0,
            96.0,
            28.0,
            2.0,
            if active {
                Color32::from_rgb(52, 50, 48)
            } else {
                Color32::from_rgb(26, 26, 25)
            },
            Some((
                if active {
                    Color32::from_rgb(226, 92, 66)
                } else {
                    Color32::from_rgb(88, 88, 84)
                },
                1.0,
            )),
        );
        let led = c.p(x + 14.0, 126.0);
        painter.circle_filled(
            led,
            c.s(2.8),
            if active {
                Color32::from_rgb(244, 76, 52)
            } else {
                Color32::from_rgb(78, 38, 30)
            },
        );
        hw_label(
            &painter,
            c,
            x + 54.0,
            126.0,
            Align2::CENTER_CENTER,
            label,
            5.4,
            if active {
                white
            } else {
                Color32::from_rgb(186, 186, 180)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 3, i as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(mode_param.name),
                tr(mode_param.options[i])
            ));
        }
    }

    let tick = Color32::from_rgb(218, 216, 208);
    let label = Color32::from_rgb(242, 240, 232);
    let pointer = Color32::from_rgb(246, 244, 236);
    let value = Color32::from_rgb(238, 206, 138);
    let centers = [52.0f32, 132.0, 212.0, 292.0, 372.0, 452.0];
    let names = [
        "Delay",
        "Feedback",
        "Modulation",
        "High Cut",
        "Low Cut",
        "Mix",
    ];
    for (i, cx) in centers.iter().enumerate() {
        let param_index = match i {
            0 => 0usize,
            1 => 1,
            2 => 2,
            3 => 4,
            4 => 5,
            _ => 6,
        };
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(names[i]),
                label_y: Some(232.0),
                label_size: 5.8,
                value_color: value,
                ..KnobOpts::new(
                    param_index,
                    *cx,
                    190.0,
                    15.0,
                    20.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_label(
        &painter,
        c,
        260.0,
        260.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  STEREO DELAY",
        5.2,
        Color32::from_rgb(176, 176, 170),
    );
}

fn vintage_console_pre_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 420.0);
    hw_wood_fill(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        420.0,
        Color32::from_rgb(142, 96, 54),
        Color32::from_rgb(78, 48, 24),
        true,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        420.0,
        0.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(44, 26, 12), 1.3)),
    );
    // Silver module frame.
    hw_brushed(
        &painter,
        c,
        106.0,
        6.0,
        308.0,
        408.0,
        Color32::from_rgb(188, 189, 184),
        false,
        24,
        10,
    );
    hw_box(
        &painter,
        c,
        106.0,
        6.0,
        308.0,
        408.0,
        3.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(82, 84, 80), 1.3)),
    );
    hw_box(
        &painter,
        c,
        114.0,
        14.0,
        170.0,
        392.0,
        2.0,
        Color32::from_rgb(66, 72, 82),
        Some((Color32::from_rgb(34, 38, 44), 1.0)),
    );
    hw_brushed(
        &painter,
        c,
        286.0,
        14.0,
        120.0,
        392.0,
        Color32::from_rgb(200, 201, 196),
        true,
        20,
        9,
    );
    hw_box(
        &painter,
        c,
        286.0,
        14.0,
        120.0,
        392.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(92, 94, 90), 1.0)),
    );
    let cream = Color32::from_rgb(236, 230, 214);
    let dark = Color32::from_rgb(38, 40, 44);
    hw_label(
        &painter,
        c,
        126.0,
        24.0,
        Align2::LEFT_CENTER,
        "DONTREECRAB",
        5.4,
        cream,
    );
    hw_label(
        &painter,
        c,
        126.0,
        390.0,
        Align2::LEFT_CENTER,
        "DCVA DESK 73",
        6.4,
        cream,
    );
    hw_label(
        &painter,
        c,
        350.0,
        26.0,
        Align2::CENTER_CENTER,
        "CLASS A PRE / EQ",
        5.2,
        dark,
    );

    let tick = Color32::from_rgb(214, 218, 222);
    let label = Color32::from_rgb(242, 236, 220);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    // Input gain red knob.
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Input"),
            label_y: Some(94.0),
            label_size: 5.6,
            value_color: value,
            ..KnobOpts::new(
                0,
                185.0,
                58.0,
                20.0,
                25.0,
                KnobKind::RedBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let rows: [(usize, f32, &str, usize, f32, &str); 3] = [
        (1, 148.0, "High", 3, 222.0, "Mid Hz"),
        (2, 148.0, "Mid", 5, 222.0, "Low Hz"),
        (4, 148.0, "Low", 6, 222.0, "HPF"),
    ];
    for (row, (p1, x1, n1, p2, x2, n2)) in rows.into_iter().enumerate() {
        let y = 150.0 + row as f32 * 74.0;
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(n1),
                label_y: Some(y + 32.0),
                label_size: 5.4,
                value_color: value,
                ..KnobOpts::new(
                    p1,
                    x1,
                    y,
                    13.0,
                    17.0,
                    KnobKind::SslGrey,
                    tick,
                    label,
                    pointer,
                )
            },
        );
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(n2),
                label_y: Some(y + 32.0),
                label_size: 5.4,
                value_color: value,
                ..KnobOpts::new(
                    p2,
                    x2,
                    y,
                    13.0,
                    17.0,
                    KnobKind::SslGrey,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }

    // Output fader on the silver panel.
    hw_vertical_slider(
        ui,
        w,
        info,
        c,
        &painter,
        7,
        346.0,
        90.0,
        220.0,
        Color32::from_rgb(72, 74, 72),
        Color32::from_rgb(42, 42, 40),
        Color32::from_rgb(170, 170, 164),
        34.0,
        Some("Output"),
        330.0,
        5.6,
        dark,
    );
    // EQ / Phase / Power toggles at bottom of silver panel.
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        304.0,
        372.0,
        8,
        "IN",
        "OUT",
        4.6,
        Color32::from_rgb(236, 230, 214),
        Color32::from_rgb(112, 116, 118),
        Color32::from_rgb(150, 152, 148),
        Color32::from_rgb(240, 240, 234),
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        346.0,
        372.0,
        9,
        "INV",
        "NORM",
        4.6,
        Color32::from_rgb(236, 230, 214),
        Color32::from_rgb(112, 116, 118),
        Color32::from_rgb(150, 152, 148),
        Color32::from_rgb(240, 240, 234),
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        388.0,
        372.0,
        10,
        "ON",
        "OFF",
        4.6,
        Color32::from_rgb(236, 230, 214),
        Color32::from_rgb(112, 116, 118),
        Color32::from_rgb(150, 152, 148),
        Color32::from_rgb(240, 240, 234),
    );
}

fn vintage_vca_comp_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 280.0);
    hw_wood_fill(
        &painter,
        c,
        0.0,
        0.0,
        10.0,
        280.0,
        Color32::from_rgb(92, 58, 34),
        Color32::from_rgb(48, 28, 16),
        true,
    );
    hw_wood_fill(
        &painter,
        c,
        510.0,
        0.0,
        10.0,
        280.0,
        Color32::from_rgb(92, 58, 34),
        Color32::from_rgb(48, 28, 16),
        true,
    );
    hw_brushed(
        &painter,
        c,
        10.0,
        0.0,
        500.0,
        280.0,
        Color32::from_rgb(34, 34, 32),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        10.0,
        0.0,
        500.0,
        280.0,
        0.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 12, 11), 1.2)),
    );
    hw_brushed(
        &painter,
        c,
        10.0,
        0.0,
        500.0,
        8.0,
        Color32::from_rgb(196, 196, 190),
        true,
        4,
        12,
    );
    hw_brushed(
        &painter,
        c,
        10.0,
        272.0,
        500.0,
        8.0,
        Color32::from_rgb(196, 196, 190),
        true,
        4,
        12,
    );
    let white = Color32::from_rgb(238, 234, 224);
    let tick = Color32::from_rgb(220, 216, 204);
    let label = Color32::from_rgb(244, 238, 226);
    let pointer = Color32::from_rgb(20, 20, 18);
    let value = Color32::from_rgb(238, 206, 138);

    let threshold = w.values.get(0).copied().unwrap_or(-20.0);
    let peak = vu_l.max(1e-5);
    let above = 20.0 * peak.log10() > threshold;
    let led_below = c.p(46.0, 56.0);
    painter.circle_filled(
        led_below,
        c.s(5.0),
        if above {
            Color32::from_rgb(110, 92, 32)
        } else {
            Color32::from_rgb(236, 196, 62)
        },
    );
    hw_label(
        &painter,
        c,
        46.0,
        70.0,
        Align2::CENTER_CENTER,
        "BELOW",
        4.8,
        white,
    );
    let led_above = c.p(92.0, 56.0);
    painter.circle_filled(
        led_above,
        c.s(5.0),
        if above {
            Color32::from_rgb(236, 64, 46)
        } else {
            Color32::from_rgb(92, 38, 32)
        },
    );
    hw_label(
        &painter,
        c,
        92.0,
        70.0,
        Align2::CENTER_CENTER,
        "ABOVE",
        4.8,
        white,
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Threshold"),
            label_y: Some(140.0),
            label_size: 5.8,
            value_color: value,
            ..KnobOpts::new(
                0,
                66.0,
                106.0,
                17.0,
                22.0,
                KnobKind::RevoxSilver,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Compression"),
            label_y: Some(140.0),
            label_size: 5.8,
            value_color: value,
            ..KnobOpts::new(
                1,
                162.0,
                106.0,
                19.0,
                24.0,
                KnobKind::RevoxSilver,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Output Gain"),
            label_y: Some(140.0),
            label_size: 5.8,
            value_color: value,
            ..KnobOpts::new(
                2,
                250.0,
                106.0,
                15.0,
                20.0,
                KnobKind::RevoxSilver,
                tick,
                label,
                pointer,
            )
        },
    );

    // Orange/cream dB VU meter.
    hw_box(
        &painter,
        c,
        300.0,
        38.0,
        192.0,
        112.0,
        3.0,
        Color32::from_rgb(48, 46, 42),
        Some((Color32::from_rgb(108, 102, 92), 1.2)),
    );
    hw_box(
        &painter,
        c,
        308.0,
        46.0,
        176.0,
        96.0,
        2.0,
        Color32::from_rgb(232, 190, 124),
        Some((Color32::from_rgb(96, 72, 40), 1.0)),
    );
    let face = c.rect(312.0, 50.0, 168.0, 88.0);
    // Custom dB meter face -40..+20 dB.
    let ink = Color32::from_rgb(48, 36, 24);
    let pivot = egui::pos2(face.center().x, face.bottom() - face.height() * 0.08);
    let radius = (face.width() * 0.42).min(face.height() * 0.82);
    let start = -std::f32::consts::FRAC_PI_2 - 0.85;
    let end = -std::f32::consts::FRAC_PI_2 + 0.85;
    let angle_for = |db: f32| start + (end - start) * ((db + 40.0) / 60.0).clamp(0.0, 1.0);
    let arc: Vec<Pos2> = (0..=36)
        .map(|step| {
            let a = start + (end - start) * step as f32 / 36.0;
            egui::pos2(pivot.x + a.cos() * radius, pivot.y + a.sin() * radius)
        })
        .collect();
    painter.add(egui::Shape::line(arc, Stroke::new(c.stroke(1.1), ink)));
    for db in [-40.0f32, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0] {
        let a = angle_for(db);
        let dir = egui::vec2(a.cos(), a.sin());
        painter.line_segment(
            [pivot + dir * (radius - c.s(4.0)), pivot + dir * radius],
            Stroke::new(c.stroke(1.0), ink),
        );
        painter.text(
            pivot + dir * (radius - c.s(13.0)),
            Align2::CENTER_CENTER,
            format!("{db:.0}"),
            c.font_small(5.0),
            ink,
        );
    }
    let meter_mode = w
        .values
        .get(3)
        .copied()
        .unwrap_or(1.0)
        .round()
        .clamp(0.0, 2.0) as usize;
    let level = vu_l;
    let needle_db = if meter_mode == 2 {
        level * 60.0 - 40.0
    } else {
        20.0 * level.max(1e-5).log10()
    };
    let a = angle_for(needle_db);
    let tip = pivot + egui::vec2(a.cos(), a.sin()) * (radius - c.s(2.0));
    painter.line_segment(
        [pivot, tip],
        Stroke::new(c.stroke(1.4), Color32::from_rgb(40, 30, 20)),
    );
    painter.circle_filled(pivot, c.s(3.0), ink);
    hw_label(
        &painter,
        c,
        396.0,
        126.0,
        Align2::CENTER_CENTER,
        "DECIBELS",
        5.4,
        ink,
    );
    hw_label(
        &painter,
        c,
        408.0,
        172.0,
        Align2::CENTER_CENTER,
        "DCVA SQUASH 160",
        8.6,
        white,
    );
    hw_label(
        &painter,
        c,
        408.0,
        186.0,
        Align2::CENTER_CENTER,
        "COMPRESSOR / LIMITER",
        5.0,
        Color32::from_rgb(202, 198, 186),
    );

    // Power button and meter selector buttons.
    let power_on = w.values.get(4).copied().unwrap_or(1.0).round() >= 0.5;
    let p_rect = c.rect(36.0, 208.0, 62.0, 26.0);
    let p_resp = ui.interact(
        p_rect,
        ui.scope_id().with(("dbx_power", info.id)),
        egui::Sense::click(),
    );
    if p_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hw_box(
        &painter,
        c,
        36.0,
        208.0,
        62.0,
        26.0,
        2.0,
        Color32::from_rgb(196, 192, 182),
        Some((Color32::from_rgb(92, 88, 80), 1.0)),
    );
    hw_label(
        &painter,
        c,
        67.0,
        221.0,
        Align2::CENTER_CENTER,
        "POWER",
        5.2,
        Color32::from_rgb(40, 38, 34),
    );
    let pl = c.p(108.0, 221.0);
    painter.circle_filled(
        pl,
        c.s(3.6),
        if power_on {
            Color32::from_rgb(240, 68, 46)
        } else {
            Color32::from_rgb(86, 40, 32)
        },
    );
    hw_label(
        &painter,
        c,
        67.0,
        246.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        5.0,
        Color32::from_rgb(200, 196, 184),
    );
    if p_resp.clicked() {
        hw_apply_value(w, info, 4, if power_on { 0.0 } else { 1.0 });
    }
    if p_resp.hovered() {
        p_resp.on_hover_text(format!(
            "{}: {}",
            tr(info.params[4].name),
            tr(info.params[4].options[if power_on { 1 } else { 0 }])
        ));
    }
    let meter_param = &info.params[3];
    for (i, name) in ["INPUT", "OUTPUT", "GAIN CHG"].iter().enumerate() {
        let x = 304.0 + i as f32 * 62.0;
        let rect = c.rect(x, 208.0, 58.0, 26.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("dbx_meter", i)),
            egui::Sense::click(),
        );
        let active = meter_mode == i;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        hw_box(
            &painter,
            c,
            x,
            208.0,
            58.0,
            26.0,
            2.0,
            if active {
                Color32::from_rgb(218, 212, 198)
            } else {
                Color32::from_rgb(42, 42, 40)
            },
            Some((Color32::from_rgb(92, 88, 80), 1.0)),
        );
        hw_label(
            &painter,
            c,
            x + 29.0,
            221.0,
            Align2::CENTER_CENTER,
            name,
            4.8,
            if active {
                Color32::from_rgb(36, 34, 30)
            } else {
                Color32::from_rgb(210, 206, 194)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 3, i as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(meter_param.name),
                tr(meter_param.options[i])
            ));
        }
    }
}

fn vintage_flanger_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 270.0);
    // Black rack ears.
    for x in [0.0f32, 496.0] {
        hw_box(
            &painter,
            c,
            x,
            0.0,
            24.0,
            270.0,
            0.0,
            Color32::from_rgb(22, 22, 22),
            Some((Color32::from_rgb(8, 8, 8), 1.0)),
        );
        hw_box(
            &painter,
            c,
            x + 4.0,
            28.0,
            16.0,
            34.0,
            3.0,
            Color32::from_rgb(10, 10, 10),
            Some((Color32::from_rgb(64, 64, 62), 0.8)),
        );
        hw_box(
            &painter,
            c,
            x + 4.0,
            208.0,
            16.0,
            34.0,
            3.0,
            Color32::from_rgb(10, 10, 10),
            Some((Color32::from_rgb(64, 64, 62), 0.8)),
        );
    }
    hw_brushed(
        &painter,
        c,
        24.0,
        8.0,
        472.0,
        254.0,
        Color32::from_rgb(28, 94, 168),
        true,
        40,
        8,
    );
    hw_box(
        &painter,
        c,
        24.0,
        8.0,
        472.0,
        254.0,
        2.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 40, 76), 1.2)),
    );
    let white = Color32::from_rgb(242, 242, 238);
    hw_outline(&painter, c, 40.0, 22.0, 96.0, 26.0, 3.0, white, 1.2);
    hw_label(
        &painter,
        c,
        88.0,
        35.0,
        Align2::CENTER_CENTER,
        "DCVA FLANGE",
        6.6,
        white,
    );
    hw_label(
        &painter,
        c,
        480.0,
        32.0,
        Align2::RIGHT_CENTER,
        "FLANGER / DOUBLER",
        6.8,
        white,
    );
    let tick = Color32::from_rgb(226, 232, 240);
    let label = Color32::from_rgb(246, 246, 240);
    let pointer = Color32::from_rgb(248, 248, 242);
    let value = Color32::from_rgb(238, 210, 140);
    // Outlined groups.
    hw_outline(&painter, c, 72.0, 104.0, 96.0, 92.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 180.0, 104.0, 136.0, 92.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 328.0, 104.0, 62.0, 92.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 402.0, 104.0, 68.0, 92.0, 3.0, white, 1.0);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Manual"),
            label_y: Some(120.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                0,
                120.0,
                152.0,
                18.0,
                23.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Sweep"),
            label_y: Some(120.0),
            label_size: 5.0,
            value_color: value,
            ..KnobOpts::new(
                1,
                216.0,
                152.0,
                13.0,
                17.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Speed"),
            label_y: Some(120.0),
            label_size: 5.0,
            value_color: value,
            ..KnobOpts::new(
                2,
                280.0,
                152.0,
                13.0,
                17.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Mix"),
            label_y: Some(120.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                3,
                359.0,
                152.0,
                16.0,
                21.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Regen"),
            label_y: Some(120.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                4,
                436.0,
                152.0,
                16.0,
                21.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );

    // Switches bottom.
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        58.0,
        224.0,
        7,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(188, 202, 220),
        Color32::from_rgb(156, 164, 174),
        Color32::from_rgb(240, 240, 234),
    );
    hw_label(
        &painter,
        c,
        58.0,
        254.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.6,
        white,
    );
    let mode_param = &info.params[5];
    let mode = w.values.get(5).copied().unwrap_or(0.0).round() >= 0.5;
    for (i, name) in ["FLANGER", "DOUBLER"].iter().enumerate() {
        let x = 102.0 + i as f32 * 48.0;
        let rect = c.rect(x, 214.0, 42.0, 22.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("fl_mode", i)),
            egui::Sense::click(),
        );
        let active = mode == (i == 1);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let led = c.p(x + 21.0, 208.0);
        painter.circle_filled(
            led,
            c.s(2.6),
            if active {
                Color32::from_rgb(244, 72, 48)
            } else {
                Color32::from_rgb(90, 42, 36)
            },
        );
        hw_box(
            &painter,
            c,
            x,
            214.0,
            42.0,
            22.0,
            2.0,
            if active {
                Color32::from_rgb(232, 226, 210)
            } else {
                Color32::from_rgb(40, 58, 82)
            },
            Some((Color32::from_rgb(210, 216, 224), 1.0)),
        );
        hw_label(
            &painter,
            c,
            x + 21.0,
            225.0,
            Align2::CENTER_CENTER,
            name,
            4.6,
            if active {
                Color32::from_rgb(34, 34, 32)
            } else {
                Color32::from_rgb(228, 232, 238)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 5, i as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(mode_param.name),
                tr(mode_param.options[i])
            ));
        }
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        230.0,
        224.0,
        6,
        "INV",
        "NORM",
        4.8,
        white,
        Color32::from_rgb(188, 202, 220),
        Color32::from_rgb(156, 164, 174),
        Color32::from_rgb(240, 240, 234),
    );
    hw_label(
        &painter,
        c,
        230.0,
        254.0,
        Align2::CENTER_CENTER,
        "INVERT",
        4.6,
        white,
    );
}

fn vintage_gate_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 286.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        286.0,
        Color32::from_rgb(28, 28, 27),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        286.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(10, 10, 10), 1.3)),
    );
    for (x, y) in [
        (16.0f32, 16.0f32),
        (504.0, 16.0),
        (16.0, 270.0),
        (504.0, 270.0),
    ] {
        hw_box(
            &painter,
            c,
            x - 7.0,
            y - 5.0,
            14.0,
            10.0,
            5.0,
            Color32::from_rgb(8, 8, 8),
            Some((Color32::from_rgb(66, 66, 64), 0.8)),
        );
    }
    let white = Color32::from_rgb(240, 238, 230);
    hw_label(
        &painter,
        c,
        22.0,
        24.0,
        Align2::LEFT_CENTER,
        "DCVA GATE 201",
        9.2,
        white,
    );
    hw_label(
        &painter,
        c,
        498.0,
        24.0,
        Align2::RIGHT_CENTER,
        "GATE / DUCKER",
        5.6,
        white,
    );
    // Outlined groups.
    hw_outline(&painter, c, 26.0, 42.0, 144.0, 170.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 184.0, 42.0, 200.0, 170.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 398.0, 42.0, 96.0, 170.0, 3.0, white, 1.0);
    hw_label(
        &painter,
        c,
        98.0,
        54.0,
        Align2::CENTER_CENTER,
        "KEY SOURCE",
        5.2,
        white,
    );
    hw_label(
        &painter,
        c,
        284.0,
        54.0,
        Align2::CENTER_CENTER,
        "FUNCTION",
        5.2,
        white,
    );
    hw_label(
        &painter,
        c,
        446.0,
        54.0,
        Align2::CENTER_CENTER,
        "OUTPUT",
        5.2,
        white,
    );
    let tick = Color32::from_rgb(222, 220, 212);
    let label = Color32::from_rgb(242, 238, 226);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Key Low"),
            label_y: Some(154.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                5,
                68.0,
                112.0,
                13.0,
                17.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Key High"),
            label_y: Some(154.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                6,
                130.0,
                112.0,
                13.0,
                17.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let func = [
        (0usize, 212.0f32, "Threshold"),
        (2, 258.0, "Attack"),
        (3, 304.0, "Hold"),
        (4, 350.0, "Decay"),
    ];
    for (index, cx, name) in func {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(154.0),
                label_size: 5.0,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    112.0,
                    12.5,
                    16.5,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Range"),
            label_y: Some(154.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                1,
                446.0,
                112.0,
                14.0,
                18.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    // LED trio.
    let level = 20.0 * vu_l.max(1e-5).log10();
    let leds = [
        (266.0f32, Color32::from_rgb(232, 64, 46), level > -10.0),
        (
            284.0,
            Color32::from_rgb(236, 196, 62),
            (-25.0..=-10.0).contains(&level),
        ),
        (302.0, Color32::from_rgb(64, 196, 96), level < -25.0),
    ];
    for (x, color, on) in leds {
        let p = c.p(x, 68.0);
        painter.circle_filled(p, c.s(3.2), if on { color } else { dim(color, 0.3) });
    }

    // Mode buttons Gate / Duck.
    let mode_param = &info.params[7];
    let duck = w.values.get(7).copied().unwrap_or(0.0).round() >= 0.5;
    for (i, name) in ["GATE", "DUCK"].iter().enumerate() {
        let x = 202.0 + i as f32 * 56.0;
        let rect = c.rect(x, 232.0, 50.0, 24.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("gate_mode", i)),
            egui::Sense::click(),
        );
        let active = duck == (i == 1);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        hw_box(
            &painter,
            c,
            x,
            232.0,
            50.0,
            24.0,
            2.0,
            if active {
                Color32::from_rgb(228, 222, 206)
            } else {
                Color32::from_rgb(40, 40, 38)
            },
            Some((Color32::from_rgb(104, 102, 96), 1.0)),
        );
        hw_label(
            &painter,
            c,
            x + 25.0,
            244.0,
            Align2::CENTER_CENTER,
            name,
            5.0,
            if active {
                Color32::from_rgb(34, 32, 28)
            } else {
                Color32::from_rgb(220, 216, 204)
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, 7, i as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!(
                "{}: {}",
                tr(mode_param.name),
                tr(mode_param.options[i])
            ));
        }
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        342.0,
        244.0,
        8,
        "ON",
        "OFF",
        5.0,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(170, 168, 158),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        342.0,
        276.0,
        Align2::CENTER_CENTER,
        "KEY LISTEN",
        4.6,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        470.0,
        244.0,
        9,
        "ON",
        "OFF",
        5.0,
        Color32::from_rgb(246, 238, 218),
        Color32::from_rgb(170, 168, 158),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        470.0,
        276.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.6,
        white,
    );
}

// ---------------------------------------------------------------------------
// Vintage Pack 4 faceplates
// ---------------------------------------------------------------------------

fn vintage_drum_echo_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 330.0);
    // Olive-yellow Echorec case.
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        330.0,
        6.0,
        Color32::from_rgb(176, 162, 56),
        Some((Color32::from_rgb(74, 66, 22), 1.4)),
    );
    for index in 0..160 {
        let x = hw_hash(index as u32 + 21) * 520.0;
        let y = hw_hash(index as u32 + 500) * 330.0;
        painter.circle_filled(
            c.p(x, y),
            c.s(0.7),
            if index % 2 == 0 {
                Color32::from_rgba_unmultiplied(255, 255, 210, 10)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 18)
            },
        );
    }
    // Open lid shadow and transparent drum compartment.
    hw_box(
        &painter,
        c,
        20.0,
        10.0,
        480.0,
        150.0,
        5.0,
        Color32::from_rgb(36, 34, 20),
        Some((Color32::from_rgb(16, 15, 8), 1.2)),
    );
    hw_box(
        &painter,
        c,
        138.0,
        18.0,
        348.0,
        134.0,
        4.0,
        Color32::from_rgb(70, 70, 64),
        Some((Color32::from_rgb(160, 158, 146), 1.1)),
    );
    // Magnetic drum disc and motor wheel.
    let speed = w.values.get(5).copied().unwrap_or(100.0).clamp(40.0, 200.0) / 100.0;
    let spin = ui.input(|i| i.time) as f32 * speed * 1.4;
    let drum_center = c.p(366.0, 84.0);
    painter.circle_filled(drum_center, c.s(54.0), Color32::from_rgb(126, 126, 120));
    painter.circle_stroke(
        drum_center,
        c.s(54.0),
        Stroke::new(c.stroke(1.5), Color32::from_rgb(58, 58, 54)),
    );
    painter.circle_filled(drum_center, c.s(47.0), Color32::from_rgb(150, 150, 142));
    for ring in 1..=6 {
        painter.circle_stroke(
            drum_center,
            c.s(47.0 * ring as f32 / 6.0),
            Stroke::new(c.stroke(0.8), Color32::from_rgb(104, 104, 98)),
        );
    }
    for line in 0..12 {
        let a = spin + line as f32 * std::f32::consts::TAU / 12.0;
        let dir = egui::vec2(a.cos(), a.sin());
        painter.line_segment(
            [drum_center + dir * c.s(16.0), drum_center + dir * c.s(45.0)],
            Stroke::new(c.stroke(1.0), Color32::from_rgb(78, 78, 74)),
        );
    }
    painter.circle_filled(drum_center, c.s(13.0), Color32::from_rgb(74, 74, 68));
    painter.circle_filled(drum_center, c.s(4.0), Color32::from_rgb(190, 190, 180));
    let motor = c.p(250.0, 92.0);
    painter.circle_filled(motor, c.s(24.0), Color32::from_rgb(72, 70, 62));
    painter.circle_stroke(
        motor,
        c.s(24.0),
        Stroke::new(c.stroke(1.2), Color32::from_rgb(40, 38, 32)),
    );
    painter.circle_filled(motor, c.s(9.0), Color32::from_rgb(168, 154, 94));
    for line in 0..6 {
        let a = spin * 1.5 + line as f32 * std::f32::consts::TAU / 6.0;
        let dir = egui::vec2(a.cos(), a.sin());
        painter.line_segment(
            [motor + dir * c.s(10.0), motor + dir * c.s(22.0)],
            Stroke::new(c.stroke(1.0), Color32::from_rgb(42, 40, 34)),
        );
    }
    // Read heads around the drum.
    for i in 0..4 {
        let a = -0.9 + i as f32 * 0.6;
        let pos = drum_center + egui::vec2(a.cos(), a.sin()) * c.s(58.0);
        painter.circle_filled(pos, c.s(5.0), Color32::from_rgb(44, 42, 38));
        painter.circle_stroke(
            pos,
            c.s(5.0),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(156, 154, 144)),
        );
    }
    hw_line(
        &painter,
        c,
        146.0,
        26.0,
        480.0,
        26.0,
        1.2,
        Color32::from_rgba_unmultiplied(255, 255, 255, 55),
    );
    hw_label(
        &painter,
        c,
        160.0,
        143.0,
        Align2::LEFT_CENTER,
        "MAGNETIC DRUM",
        5.2,
        Color32::from_rgb(226, 224, 210),
    );
    // Latches and small controls on the lid area.
    hw_box(
        &painter,
        c,
        54.0,
        84.0,
        30.0,
        46.0,
        4.0,
        Color32::from_rgb(210, 204, 190),
        Some((Color32::from_rgb(96, 90, 74), 1.0)),
    );
    hw_box(
        &painter,
        c,
        60.0,
        72.0,
        18.0,
        18.0,
        3.0,
        Color32::from_rgb(78, 120, 170),
        Some((Color32::from_rgb(34, 56, 84), 0.9)),
    );

    // Black front control panel.
    hw_box(
        &painter,
        c,
        20.0,
        170.0,
        480.0,
        146.0,
        4.0,
        Color32::from_rgb(26, 26, 24),
        Some((Color32::from_rgb(10, 10, 9), 1.2)),
    );
    let white = Color32::from_rgb(242, 238, 226);
    hw_label(
        &painter,
        c,
        34.0,
        186.0,
        Align2::LEFT_CENTER,
        "DCVA DRUM ECHO",
        11.0,
        white,
    );
    hw_label(
        &painter,
        c,
        486.0,
        186.0,
        Align2::RIGHT_CENTER,
        "MAGNETIC DRUM ECHO",
        6.0,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        468.0,
        78.0,
        8,
        "ON",
        "OFF",
        4.6,
        Color32::from_rgb(236, 232, 216),
        Color32::from_rgb(150, 148, 138),
        Color32::from_rgb(164, 160, 148),
        Color32::from_rgb(140, 140, 132),
    );
    hw_label(
        &painter,
        c,
        468.0,
        118.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.6,
        Color32::from_rgb(222, 218, 200),
    );
    let tick = Color32::from_rgb(214, 208, 190);
    let label = Color32::from_rgb(242, 236, 218);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let centers = [44.0f32, 104.0, 164.0, 224.0, 284.0, 344.0, 404.0, 464.0];
    let names = [
        "Input", "Swell", "Volume", "Bass", "Treble", "Speed", "Reverb", "Selector",
    ];
    for (i, cx) in centers.iter().enumerate() {
        let opts = KnobOpts {
            tick_count: if i == 7 { 7 } else { 10 },
            dots: i == 7,
            label: Some(names[i]),
            label_y: Some(274.0),
            label_size: 5.2,
            value_color: value,
            ..KnobOpts::new(
                i,
                *cx,
                236.0,
                14.0,
                18.0,
                KnobKind::RevoxSilver,
                tick,
                label,
                pointer,
            )
        };
        hw_knob_widget(ui, w, info, c, &painter, &opts);
    }
}

fn vintage_cassette_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 336.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        336.0,
        Color32::from_rgb(34, 34, 33),
        true,
        60,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        336.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 12, 11), 1.3)),
    );
    for x in [0.0f32, 506.0] {
        hw_brushed(
            &painter,
            c,
            x,
            0.0,
            14.0,
            336.0,
            Color32::from_rgb(186, 187, 182),
            false,
            12,
            10,
        );
        hw_box(
            &painter,
            c,
            x,
            0.0,
            14.0,
            336.0,
            0.0,
            Color32::TRANSPARENT,
            Some((Color32::from_rgb(86, 88, 84), 1.0)),
        );
    }
    let white = Color32::from_rgb(238, 236, 228);
    hw_label(
        &painter,
        c,
        24.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCVA CASSETTE",
        9.4,
        white,
    );
    hw_label(
        &painter,
        c,
        496.0,
        22.0,
        Align2::RIGHT_CENTER,
        "STEREO CASSETTE DECK",
        5.6,
        white,
    );

    // Cassette door window.
    hw_box(
        &painter,
        c,
        28.0,
        42.0,
        194.0,
        146.0,
        5.0,
        Color32::from_rgb(14, 14, 14),
        Some((Color32::from_rgb(92, 92, 88), 1.4)),
    );
    hw_box(
        &painter,
        c,
        38.0,
        52.0,
        174.0,
        126.0,
        3.0,
        Color32::from_rgb(38, 37, 34),
        Some((Color32::from_rgb(74, 72, 66), 0.9)),
    );
    // Cassette shell.
    hw_box(
        &painter,
        c,
        48.0,
        62.0,
        154.0,
        106.0,
        5.0,
        Color32::from_rgb(28, 28, 27),
        Some((Color32::from_rgb(96, 94, 88), 1.0)),
    );
    hw_box(
        &painter,
        c,
        58.0,
        74.0,
        134.0,
        30.0,
        2.0,
        Color32::from_rgb(224, 212, 168),
        Some((Color32::from_rgb(122, 106, 70), 0.8)),
    );
    hw_label(
        &painter,
        c,
        125.0,
        89.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        6.0,
        Color32::from_rgb(62, 52, 36),
    );
    let spin = ui.input(|i| i.time) as f32 * 2.2;
    for (x, phase) in [(88.0f32, spin), (164.0, spin * 0.8 + 0.8)] {
        let center = c.p(x, 136.0);
        painter.circle_filled(center, c.s(17.0), Color32::from_rgb(196, 194, 184));
        painter.circle_stroke(
            center,
            c.s(17.0),
            Stroke::new(c.stroke(1.0), Color32::from_rgb(62, 60, 54)),
        );
        painter.circle_filled(center, c.s(10.0), Color32::from_rgb(46, 38, 28));
        for spoke in 0..6 {
            let a = phase + spoke as f32 * std::f32::consts::TAU / 6.0;
            let dir = egui::vec2(a.cos(), a.sin());
            painter.line_segment(
                [center + dir * c.s(4.0), center + dir * c.s(10.0)],
                Stroke::new(c.stroke(1.0), Color32::from_rgb(200, 198, 188)),
            );
        }
        painter.circle_filled(center, c.s(3.0), Color32::from_rgb(224, 222, 212));
    }
    hw_line(
        &painter,
        c,
        44.0,
        60.0,
        150.0,
        60.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 40),
    );
    // Counter and VU meters.
    hw_box(
        &painter,
        c,
        232.0,
        44.0,
        268.0,
        36.0,
        2.0,
        Color32::from_rgb(16, 14, 12),
        Some((Color32::from_rgb(70, 70, 66), 1.0)),
    );
    let counter = 1200u32 + (ui.input(|i| i.time) as u32 * 7) % 800;
    hw_label(
        &painter,
        c,
        248.0,
        62.0,
        Align2::LEFT_CENTER,
        "TAPE COUNTER",
        5.0,
        Color32::from_rgb(196, 192, 180),
    );
    hw_label(
        &painter,
        c,
        484.0,
        62.0,
        Align2::RIGHT_CENTER,
        &format!("{counter:04}"),
        11.0,
        Color32::from_rgb(104, 226, 140),
    );
    for (i, (level, name)) in [(vu_l, "L"), (vu_r, "R")].into_iter().enumerate() {
        let x = 232.0 + i as f32 * 136.0;
        hw_box(
            &painter,
            c,
            x,
            86.0,
            128.0,
            82.0,
            2.0,
            Color32::from_rgb(40, 40, 37),
            Some((Color32::from_rgb(108, 106, 98), 1.1)),
        );
        hw_box(
            &painter,
            c,
            x + 5.0,
            91.0,
            118.0,
            72.0,
            1.0,
            Color32::from_rgb(238, 222, 184),
            Some((Color32::from_rgb(90, 72, 44), 0.8)),
        );
        let face = c.rect(x + 8.0, 94.0, 112.0, 66.0);
        hw_vu_face(
            &painter,
            c,
            face,
            &[level],
            Color32::from_rgb(240, 224, 186),
            Color32::from_rgb(56, 44, 28),
            Color32::from_rgb(180, 48, 34),
            Some(name),
            None,
            true,
        );
    }
    // Controls: row 1 five knobs, row 2 four knobs + power.
    let tick = Color32::from_rgb(220, 216, 204);
    let label = Color32::from_rgb(242, 238, 226);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let row1 = [
        (6usize, 60.0f32, "Input"),
        (7, 160.0, "Output"),
        (2, 260.0, "Bias"),
        (3, 360.0, "Wow"),
        (4, 460.0, "Head Bump"),
    ];
    for (index, cx, name) in row1 {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(240.0),
                label_size: 5.8,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    210.0,
                    14.0,
                    19.0,
                    KnobKind::RevoxSilver,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    let row2 = [
        (0usize, 74.0f32, "Tape Type"),
        (1, 178.0, "Noise Reduction"),
        (5, 282.0, "Hiss"),
        (8, 386.0, "Pitch"),
    ];
    for (index, cx, name) in row2 {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(308.0),
                label_size: 5.6,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    276.0,
                    13.0,
                    17.0,
                    KnobKind::RevoxSilver,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        470.0,
        276.0,
        9,
        "ON",
        "OFF",
        5.2,
        white,
        Color32::from_rgb(170, 168, 158),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        470.0,
        314.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
}

fn vintage_graphic_eq_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 400.0);
    // Left black slider section and right blue API-style section.
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        340.0,
        400.0,
        Color32::from_rgb(30, 30, 30),
        true,
        55,
        7,
    );
    hw_brushed(
        &painter,
        c,
        340.0,
        0.0,
        180.0,
        400.0,
        Color32::from_rgb(28, 112, 176),
        true,
        45,
        8,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        400.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(10, 12, 14), 1.3)),
    );
    hw_line(
        &painter,
        c,
        340.0,
        0.0,
        340.0,
        400.0,
        1.5,
        Color32::from_rgb(10, 12, 14),
    );
    for (x, y) in [
        (14.0f32, 14.0f32),
        (326.0, 14.0),
        (14.0, 386.0),
        (326.0, 386.0),
        (356.0, 14.0),
        (506.0, 14.0),
        (356.0, 386.0),
        (506.0, 386.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.0,
            Color32::from_rgb(148, 150, 152),
            Color32::from_rgb(54, 56, 58),
            0.6,
        );
    }
    let white = Color32::from_rgb(242, 242, 236);
    hw_label(
        &painter,
        c,
        20.0,
        28.0,
        Align2::LEFT_CENTER,
        "DCVA GRAPHIC",
        8.8,
        white,
    );
    hw_label(
        &painter,
        c,
        176.0,
        28.0,
        Align2::RIGHT_CENTER,
        "560",
        8.8,
        Color32::from_rgb(86, 178, 238),
    );
    for (label, x) in [("-12", 30.0f32), ("0", 170.0), ("+12", 310.0)] {
        hw_label(
            &painter,
            c,
            x,
            50.0,
            Align2::CENTER_CENTER,
            label,
            5.4,
            white,
        );
    }
    let freqs = [
        "31", "63", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
    ];
    for i in 0..10 {
        let x = 34.0 + i as f32 * 31.5;
        hw_vertical_slider(
            ui,
            w,
            info,
            c,
            &painter,
            i,
            x,
            72.0,
            238.0,
            Color32::from_rgb(72, 72, 70),
            Color32::from_rgb(232, 230, 220),
            Color32::from_rgb(40, 40, 38),
            21.0,
            Some(freqs[i]),
            336.0,
            5.2,
            white,
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        74.0,
        368.0,
        11,
        "IN",
        "OUT",
        5.0,
        white,
        Color32::from_rgb(168, 168, 164),
        Color32::from_rgb(148, 150, 148),
        Color32::from_rgb(238, 238, 232),
    );
    // Right blue section: logo and output/power.
    hw_label(
        &painter,
        c,
        430.0,
        78.0,
        Align2::CENTER_CENTER,
        "DONTREE",
        13.0,
        Color32::from_rgb(150, 214, 246),
    );
    hw_label(
        &painter,
        c,
        430.0,
        96.0,
        Align2::CENTER_CENTER,
        "AUDIO",
        6.4,
        white,
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Output"),
            label_y: Some(274.0),
            label_size: 6.4,
            value_color: Color32::from_rgb(240, 230, 180),
            ..KnobOpts::new(
                10,
                430.0,
                224.0,
                22.0,
                28.0,
                KnobKind::BlackBakelite,
                Color32::from_rgb(190, 220, 236),
                white,
                Color32::from_rgb(246, 242, 232),
            )
        },
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        430.0,
        356.0,
        12,
        "ON",
        "OFF",
        5.4,
        white,
        Color32::from_rgb(168, 196, 214),
        Color32::from_rgb(138, 152, 162),
        Color32::from_rgb(238, 238, 232),
    );
}

fn vintage_diode_comp_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 340.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        340.0,
        Color32::from_rgb(76, 92, 108),
        true,
        55,
        8,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        340.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(28, 36, 44), 1.3)),
    );
    for (x, y) in [
        (12.0f32, 14.0f32),
        (508.0, 14.0),
        (12.0, 326.0),
        (508.0, 326.0),
        (420.0, 14.0),
        (420.0, 326.0),
        (350.0, 14.0),
        (350.0, 326.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            2.8,
            Color32::from_rgb(150, 158, 166),
            Color32::from_rgb(52, 60, 68),
            0.6,
        );
    }
    hw_line(
        &painter,
        c,
        420.0,
        10.0,
        420.0,
        330.0,
        1.0,
        Color32::from_rgb(42, 52, 62),
    );
    let white = Color32::from_rgb(240, 240, 234);
    hw_label(
        &painter,
        c,
        24.0,
        28.0,
        Align2::LEFT_CENTER,
        "DCVA DIODE",
        8.8,
        white,
    );
    hw_label(
        &painter,
        c,
        24.0,
        42.0,
        Align2::LEFT_CENTER,
        "LIMITER AND COMPRESSOR",
        5.2,
        white,
    );
    // VU/GR meter.
    hw_box(
        &painter,
        c,
        24.0,
        56.0,
        76.0,
        128.0,
        2.0,
        Color32::from_rgb(36, 42, 48),
        Some((Color32::from_rgb(18, 22, 26), 1.1)),
    );
    hw_box(
        &painter,
        c,
        30.0,
        62.0,
        64.0,
        116.0,
        1.0,
        Color32::from_rgb(238, 224, 190),
        Some((Color32::from_rgb(90, 72, 44), 0.8)),
    );
    let meter_gr = w.values.get(8).copied().unwrap_or(0.0).round() >= 0.5;
    let level = if meter_gr { vu_l } else { vu_l };
    let face = c.rect(32.0, 64.0, 60.0, 112.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[level],
        Color32::from_rgb(240, 226, 192),
        Color32::from_rgb(56, 44, 28),
        Color32::from_rgb(180, 48, 34),
        Some(if meter_gr { "GR" } else { "VU" }),
        None,
        true,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        62.0,
        226.0,
        9,
        "IN",
        "OUT",
        5.2,
        white,
        Color32::from_rgb(168, 178, 190),
        Color32::from_rgb(142, 150, 160),
        Color32::from_rgb(238, 238, 232),
    );
    let tick = Color32::from_rgb(220, 224, 226);
    let label = Color32::from_rgb(242, 240, 232);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let row1 = [
        (2usize, 132.0f32, "Limit Level"),
        (5, 196.0, "Gain Make Up"),
        (1, 260.0, "Ratio"),
        (0, 324.0, "Threshold"),
    ];
    for (index, cx, name) in row1 {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(128.0),
                label_size: 5.4,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    98.0,
                    15.0,
                    20.0,
                    KnobKind::SslGrey,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    let row2 = [
        (3usize, 132.0f32, "Limit Recovery"),
        (4, 196.0, "Comp Recovery"),
        (8, 260.0, "Meter"),
    ];
    for (index, cx, name) in row2 {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(218.0),
                label_size: 5.2,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    188.0,
                    14.0,
                    18.0,
                    KnobKind::SslGrey,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        326.0,
        198.0,
        6,
        "ON",
        "OFF",
        4.8,
        white,
        Color32::from_rgb(168, 178, 190),
        Color32::from_rgb(142, 150, 160),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        326.0,
        232.0,
        Align2::CENTER_CENTER,
        "LIMIT",
        4.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        378.0,
        198.0,
        7,
        "ON",
        "OFF",
        4.8,
        white,
        Color32::from_rgb(168, 178, 190),
        Color32::from_rgb(142, 150, 160),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        378.0,
        232.0,
        Align2::CENTER_CENTER,
        "COMPRESS",
        4.8,
        white,
    );
    // Right section: red jewel and power switch.
    let power_on = w.values.get(10).copied().unwrap_or(1.0).round() >= 0.5;
    let jewel = c.p(468.0, 130.0);
    painter.circle_filled(
        jewel,
        c.s(9.0),
        Color32::from_rgba_unmultiplied(255, 60, 40, if power_on { 55 } else { 10 }),
    );
    painter.circle_filled(
        jewel,
        c.s(5.4),
        if power_on {
            Color32::from_rgb(232, 60, 42)
        } else {
            Color32::from_rgb(92, 44, 38)
        },
    );
    painter.circle_filled(
        jewel + egui::vec2(-c.s(1.4), -c.s(1.4)),
        c.s(1.4),
        Color32::from_rgb(255, 222, 196),
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        468.0,
        196.0,
        10,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(168, 178, 190),
        Color32::from_rgb(142, 150, 160),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        468.0,
        232.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
    hw_label(
        &painter,
        c,
        468.0,
        304.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB",
        5.4,
        white,
    );
    hw_label(
        &painter,
        c,
        468.0,
        318.0,
        Align2::CENTER_CENTER,
        "2254",
        5.8,
        white,
    );
}

fn vintage_exciter_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 340.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        340.0,
        Color32::from_rgb(34, 34, 34),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        340.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(12, 12, 11), 1.3)),
    );
    let white = Color32::from_rgb(242, 240, 232);
    // Two cream VU meters.
    for (i, level) in [(0usize, vu_l), (1usize, vu_r)] {
        let x = 18.0 + i as f32 * 248.0;
        hw_box(
            &painter,
            c,
            x,
            16.0,
            236.0,
            102.0,
            3.0,
            Color32::from_rgb(44, 44, 42),
            Some((Color32::from_rgb(112, 112, 106), 1.2)),
        );
        hw_box(
            &painter,
            c,
            x + 6.0,
            22.0,
            224.0,
            90.0,
            2.0,
            Color32::from_rgb(238, 222, 182),
            Some((Color32::from_rgb(90, 72, 44), 0.9)),
        );
        let face = c.rect(x + 10.0, 26.0, 216.0, 82.0);
        hw_vu_face(
            &painter,
            c,
            face,
            &[level],
            Color32::from_rgb(240, 226, 188),
            Color32::from_rgb(56, 44, 28),
            Color32::from_rgb(190, 48, 34),
            Some("VU"),
            None,
            true,
        );
    }
    hw_outline(&painter, c, 18.0, 128.0, 484.0, 196.0, 3.0, white, 1.2);
    hw_label(
        &painter,
        c,
        26.0,
        140.0,
        Align2::LEFT_CENTER,
        "STEREO",
        7.2,
        white,
    );
    hw_label(
        &painter,
        c,
        494.0,
        140.0,
        Align2::RIGHT_CENTER,
        "DCVA EXCITER",
        8.0,
        white,
    );
    hw_line(&painter, c, 424.0, 132.0, 424.0, 320.0, 1.0, white);
    let tick = Color32::from_rgb(222, 220, 212);
    let label = Color32::from_rgb(242, 240, 232);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let defs = [
        (0usize, 52.0f32, 14.0, 19.0, "Mode"),
        (1, 118.0, 14.0, 19.0, "Meter"),
        (2, 186.0, 16.0, 21.0, "Input"),
        (3, 276.0, 24.0, 30.0, "AX Mix"),
        (4, 370.0, 16.0, 21.0, "Output"),
    ];
    for (index, cx, radius, scale, name) in defs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(268.0),
                label_size: 6.0,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    208.0,
                    radius,
                    scale,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Tune"),
            label_y: Some(232.0),
            label_size: 6.0,
            value_color: value,
            ..KnobOpts::new(
                5,
                458.0,
                190.0,
                12.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        458.0,
        280.0,
        6,
        "ON",
        "OFF",
        4.8,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        458.0,
        314.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.6,
        white,
    );
}

fn vintage_subharmonic_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 260.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        Color32::from_rgb(26, 26, 25),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        260.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(10, 10, 10), 1.3)),
    );
    for (x, y) in [
        (14.0f32, 14.0f32),
        (506.0, 14.0),
        (14.0, 246.0),
        (506.0, 246.0),
    ] {
        hw_box(
            &painter,
            c,
            x - 8.0,
            y - 5.0,
            16.0,
            10.0,
            5.0,
            Color32::from_rgb(8, 8, 8),
            Some((Color32::from_rgb(72, 72, 70), 0.8)),
        );
    }
    let white = Color32::from_rgb(240, 238, 230);
    hw_label(
        &painter,
        c,
        26.0,
        48.0,
        Align2::LEFT_CENTER,
        "DONTREECRAB",
        10.0,
        white,
    );
    hw_label(
        &painter,
        c,
        26.0,
        68.0,
        Align2::LEFT_CENTER,
        "120XP",
        11.0,
        Color32::from_rgb(64, 156, 220),
    );
    hw_label(
        &painter,
        c,
        26.0,
        86.0,
        Align2::LEFT_CENTER,
        "SUBHARMONIC SYNTHESIZER",
        5.4,
        white,
    );
    hw_line(
        &painter,
        c,
        26.0,
        98.0,
        200.0,
        98.0,
        1.0,
        Color32::from_rgb(64, 156, 220),
    );
    let tick = Color32::from_rgb(220, 218, 210);
    let label = Color32::from_rgb(242, 240, 232);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let defs = [
        (0usize, 150.0f32, "Subwoofer"),
        (1, 212.0, "LF Boost"),
        (2, 274.0, "Subharmonics"),
        (5, 336.0, "Crossover"),
        (3, 398.0, "Low Freq"),
        (4, 460.0, "High Freq"),
    ];
    for (index, cx, name) in defs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(158.0),
                label_size: 5.4,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    124.0,
                    15.0,
                    20.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        210.0,
        210.0,
        6,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        210.0,
        240.0,
        Align2::CENTER_CENTER,
        "BYPASS",
        4.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        468.0,
        210.0,
        7,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        468.0,
        240.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
}

fn vintage_transient_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 280.0);
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        280.0,
        4.0,
        Color32::from_rgb(30, 34, 42),
        Some((Color32::from_rgb(10, 12, 16), 1.3)),
    );
    for index in 0..180 {
        let x = hw_hash(index as u32 + 9) * 520.0;
        let y = hw_hash(index as u32 + 200) * 280.0;
        painter.circle_filled(
            c.p(x, y),
            c.s(1.4),
            Color32::from_rgba_unmultiplied(56, 108, 176, 36),
        );
    }
    let white = Color32::from_rgb(242, 242, 236);
    hw_label(
        &painter,
        c,
        24.0,
        28.0,
        Align2::LEFT_CENTER,
        "DCVA",
        9.6,
        white,
    );
    hw_label(
        &painter,
        c,
        24.0,
        45.0,
        Align2::LEFT_CENTER,
        "TRANSIENT",
        7.6,
        white,
    );
    hw_label(
        &painter,
        c,
        24.0,
        59.0,
        Align2::LEFT_CENTER,
        "DESIGNER",
        7.6,
        white,
    );
    hw_outline(&painter, c, 96.0, 22.0, 150.0, 176.0, 3.0, white, 1.0);
    hw_outline(&painter, c, 258.0, 22.0, 150.0, 176.0, 3.0, white, 1.0);
    let tick = Color32::from_rgb(222, 222, 218);
    let label = Color32::from_rgb(242, 242, 236);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Attack"),
            label_y: Some(166.0),
            label_size: 6.2,
            value_color: value,
            ..KnobOpts::new(
                0,
                171.0,
                108.0,
                23.0,
                30.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Sustain"),
            label_y: Some(166.0),
            label_size: 6.2,
            value_color: value,
            ..KnobOpts::new(
                1,
                333.0,
                108.0,
                23.0,
                30.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Output"),
            label_y: Some(126.0),
            label_size: 5.4,
            value_color: value,
            ..KnobOpts::new(
                2,
                466.0,
                84.0,
                13.0,
                17.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        446.0,
        190.0,
        3,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(168, 176, 190),
        Color32::from_rgb(142, 150, 164),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        446.0,
        228.0,
        Align2::CENTER_CENTER,
        "LINK",
        4.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        492.0,
        190.0,
        4,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(168, 176, 190),
        Color32::from_rgb(190, 62, 46),
        Color32::from_rgb(236, 236, 230),
    );
    hw_label(
        &painter,
        c,
        492.0,
        228.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
    hw_label(
        &painter,
        c,
        260.0,
        254.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  TRANSIENT DESIGNER",
        5.2,
        Color32::from_rgb(180, 188, 200),
    );
}

fn vintage_omnipressor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 330.0);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        330.0,
        Color32::from_rgb(28, 28, 27),
        true,
        55,
        7,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        330.0,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(10, 10, 10), 1.3)),
    );
    for (x, y) in [
        (14.0f32, 14.0f32),
        (506.0, 14.0),
        (14.0, 316.0),
        (506.0, 316.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            3.0,
            Color32::from_rgb(78, 78, 76),
            Color32::from_rgb(18, 18, 17),
            0.6,
        );
    }
    let white = Color32::from_rgb(240, 238, 230);
    hw_label(
        &painter,
        c,
        24.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCVA OMNI 74",
        9.0,
        white,
    );
    hw_label(
        &painter,
        c,
        496.0,
        22.0,
        Align2::RIGHT_CENTER,
        "DYNAMIC EFFECTS PROCESSOR",
        5.2,
        white,
    );
    // Dark VU meter.
    hw_box(
        &painter,
        c,
        206.0,
        48.0,
        124.0,
        104.0,
        2.0,
        Color32::from_rgb(42, 42, 40),
        Some((Color32::from_rgb(110, 108, 100), 1.1)),
    );
    hw_box(
        &painter,
        c,
        212.0,
        54.0,
        112.0,
        92.0,
        1.0,
        Color32::from_rgb(30, 30, 30),
        Some((Color32::from_rgb(84, 84, 80), 0.8)),
    );
    let face = c.rect(216.0, 58.0, 104.0, 84.0);
    hw_vu_face(
        &painter,
        c,
        face,
        &[vu_l],
        Color32::from_rgb(34, 34, 34),
        Color32::from_rgb(232, 230, 220),
        Color32::from_rgb(232, 70, 50),
        Some("VU"),
        None,
        true,
    );
    let tick = Color32::from_rgb(220, 218, 210);
    let label = Color32::from_rgb(242, 240, 232);
    let pointer = Color32::from_rgb(246, 242, 232);
    let value = Color32::from_rgb(238, 206, 138);
    let top = [
        (0usize, 54.0f32, "Threshold"),
        (1, 114.0, "Attack"),
        (2, 174.0, "Release"),
    ];
    for (index, cx, name) in top {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(104.0),
                label_size: 5.2,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    76.0,
                    14.0,
                    18.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Function"),
            label_y: Some(138.0),
            label_size: 5.6,
            value_color: value,
            ..KnobOpts::new(
                3,
                382.0,
                98.0,
                22.0,
                28.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Atten Limit"),
            label_y: Some(104.0),
            label_size: 4.8,
            value_color: value,
            ..KnobOpts::new(
                4,
                444.0,
                76.0,
                12.0,
                16.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Gain Limit"),
            label_y: Some(104.0),
            label_size: 4.8,
            value_color: value,
            ..KnobOpts::new(
                5,
                490.0,
                76.0,
                11.0,
                15.0,
                KnobKind::BlackBakelite,
                tick,
                label,
                pointer,
            )
        },
    );
    let bottom = [
        (6usize, 54.0f32, "Input"),
        (8, 114.0, "Bass Cut"),
        (9, 174.0, "Mix"),
        (7, 236.0, "Output"),
    ];
    for (index, cx, name) in bottom {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(262.0),
                label_size: 5.2,
                value_color: value,
                ..KnobOpts::new(
                    index,
                    cx,
                    232.0,
                    14.0,
                    18.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        330.0,
        190.0,
        10,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        330.0,
        228.0,
        Align2::CENTER_CENTER,
        "LINK",
        4.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        392.0,
        190.0,
        12,
        "IN",
        "OUT",
        5.0,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        392.0,
        228.0,
        Align2::CENTER_CENTER,
        "LINE",
        4.8,
        white,
    );
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        460.0,
        190.0,
        11,
        "ON",
        "OFF",
        5.0,
        white,
        Color32::from_rgb(170, 168, 160),
        Color32::from_rgb(142, 144, 138),
        Color32::from_rgb(238, 238, 232),
    );
    hw_label(
        &painter,
        c,
        460.0,
        228.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.8,
        white,
    );
    hw_label(
        &painter,
        c,
        260.0,
        300.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  EVENTIDE-STYLE DYNAMICS",
        5.2,
        Color32::from_rgb(180, 178, 168),
    );
}

/// Compact left/right option stepper used on the DCAMP cabinet panel and
/// other dense hardware faceplates.
#[allow(clippy::too_many_arguments)]
pub(super) fn hw_stepper(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    param_index: usize,
    theme: HwTheme,
    text_size: f32,
) {
    let param = &info.params[param_index];
    let count = param.options.len().max(1);
    let current = w
        .values
        .get(param_index)
        .copied()
        .unwrap_or(param.default)
        .round()
        .clamp(0.0, (count - 1) as f32) as usize;
    let rect = c.rect(x, y, width, height);
    painter.rect_filled(rect, c.s(2.5), Color32::from_rgb(18, 18, 20));
    painter.rect_stroke(
        rect,
        c.s(2.5),
        Stroke::new(c.stroke(0.9), theme.bezel),
        egui::StrokeKind::Inside,
    );
    let arrow_w = (height * 0.9).min(width * 0.25);
    let left = c.rect(x, y, arrow_w, height);
    let right = c.rect(x + width - arrow_w, y, arrow_w, height);
    let left_resp = ui.interact(
        left,
        ui.scope_id().with(("hw_step_l", info.id, param_index)),
        egui::Sense::click(),
    );
    let right_resp = ui.interact(
        right,
        ui.scope_id().with(("hw_step_r", info.id, param_index)),
        egui::Sense::click(),
    );
    for (resp, active) in [
        (&left_resp, current > 0),
        (&right_resp, current + 1 < count),
    ] {
        if resp.hovered() && active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    hw_label(
        painter,
        c,
        x + arrow_w * 0.5,
        y + height * 0.5,
        Align2::CENTER_CENTER,
        "<",
        text_size * 1.25,
        if current > 0 {
            theme.accent
        } else {
            dim(theme.muted, 0.45)
        },
    );
    hw_label(
        painter,
        c,
        x + width - arrow_w * 0.5,
        y + height * 0.5,
        Align2::CENTER_CENTER,
        ">",
        text_size * 1.25,
        if current + 1 < count {
            theme.accent
        } else {
            dim(theme.muted, 0.45)
        },
    );
    let value_text = param.options.get(current).copied().unwrap_or("");
    hw_label(
        painter,
        c,
        x + width * 0.5,
        y + height * 0.5,
        Align2::CENTER_CENTER,
        &tr(value_text),
        text_size,
        theme.text,
    );
    if left_resp.clicked() && current > 0 {
        hw_apply_value(w, info, param_index, (current - 1) as f32);
    }
    if right_resp.clicked() && current + 1 < count {
        hw_apply_value(w, info, param_index, (current + 1) as f32);
    }
    if left_resp.hovered() || right_resp.hovered() {
        left_resp.on_hover_text(format!("{}: {}", tr(param.name), tr(value_text)));
    }
}

/// "Load IR..." button used by the external impulse-response hosts
/// (DCAMP cabinets, DCS Convolution and DCGP Cab Sim).
#[allow(clippy::too_many_arguments)]
pub(super) fn hw_ir_load_button(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: HwTheme,
    text_size: f32,
) {
    let rect = c.rect(x, y, width, height);
    let response = ui.interact(
        rect,
        ui.scope_id().with(("ir_load", info.id)),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if response.hovered() {
        dim(theme.accent, 0.32)
    } else {
        Color32::from_rgb(20, 20, 22)
    };
    painter.rect_filled(rect, c.s(2.5), fill);
    painter.rect_stroke(
        rect,
        c.s(2.5),
        Stroke::new(c.stroke(0.9), theme.accent),
        egui::StrokeKind::Inside,
    );
    hw_label(
        painter,
        c,
        x + width * 0.5,
        y + height * 0.5,
        Align2::CENTER_CENTER,
        &tr("Load IR..."),
        text_size,
        theme.text,
    );
    if response.clicked() {
        if let Some(path) = karaoke_player::native_dialog::dialog_on_top(|| {
            crate::window_policy::file_dialog()
                .set_title(tr("Load impulse response"))
                .add_filter(tr("WAV audio"), &["wav", "WAV"])
                .pick_file()
        }) {
            let path_text = path.to_string_lossy().to_string();
            match w
                .plugin
                .as_ref()
                .map(|plugin| plugin.load_ir_file(&path_text))
            {
                Some(Ok(name)) => {
                    w.message = Some((format!("{}: {}", tr("IR loaded"), name), false));
                }
                Some(Err(error)) => {
                    w.message = Some((format!("{}: {}", tr("Could not load IR"), error), true));
                }
                None => {}
            }
        }
    }
    if response.hovered() {
        response.on_hover_text(tr("Load an external WAV impulse response"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tape_reel_spins_continuously_when_level_changes() {
        let mut phase = 0.0f32;
        let mut speed = 0.0f32;
        let mut last_time = -1.0f64;
        let dt = 1.0 / 60.0;
        let mut now = 100.0f64;
        let mut previous = phase;
        for frame in 0..240 {
            let level = if (frame / 12) % 2 == 0 { 0.0 } else { 1.0 };
            advance_tape_reel(&mut phase, &mut speed, &mut last_time, now, level);
            let step = (phase - previous).rem_euclid(std::f32::consts::TAU);
            let maximum = 1.2 * dt as f32 + 1e-4;
            assert!(
                step > 0.0 && step <= maximum,
                "reel jumped by {step} rad on frame {frame} (max {maximum})"
            );
            previous = phase;
            now += dt;
        }
        assert!(phase.is_finite() && speed.is_finite());
        assert!((0.35..=1.1).contains(&speed), "smoothed speed {speed}");
    }
}
