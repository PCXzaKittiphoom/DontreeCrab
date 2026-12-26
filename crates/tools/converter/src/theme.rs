//! Dark converter theme matching the player's Settings window.
//!
//! The unified tools window uses the same neutral surface palette for every
//! page; each tool keeps its own accent colour: blue for MKC/CBK, yellow for
//! MKG, orange for GTMID and purple for KMID.

#![allow(dead_code)]

use eframe::egui::{self, Color32, FontId, RichText, Sense, Stroke, Ui};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub input: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_ink: Color32,
    pub accent_dim: Color32,
    pub accent_wash: Color32,
    pub error: Color32,
    pub success: Color32,
}

const fn palette(
    accent: [u8; 3],
    accent_soft: [u8; 3],
    accent_ink: [u8; 3],
    accent_dim: [u8; 3],
    accent_wash: [u8; 3],
) -> Palette {
    Palette {
        bg: Color32::from_rgb(8, 9, 11),
        sidebar: Color32::from_rgb(12, 13, 16),
        card: Color32::from_rgb(20, 22, 26),
        control: Color32::from_rgb(27, 30, 35),
        control_hover: Color32::from_rgb(37, 41, 47),
        input: Color32::from_rgb(13, 15, 18),
        border: Color32::from_rgb(45, 49, 55),
        border_strong: Color32::from_rgb(70, 77, 84),
        text: Color32::from_rgb(242, 244, 238),
        muted: Color32::from_rgb(154, 161, 152),
        accent: Color32::from_rgb(accent[0], accent[1], accent[2]),
        accent_soft: Color32::from_rgb(accent_soft[0], accent_soft[1], accent_soft[2]),
        accent_ink: Color32::from_rgb(accent_ink[0], accent_ink[1], accent_ink[2]),
        accent_dim: Color32::from_rgb(accent_dim[0], accent_dim[1], accent_dim[2]),
        accent_wash: Color32::from_rgb(accent_wash[0], accent_wash[1], accent_wash[2]),
        error: Color32::from_rgb(235, 110, 110),
        success: Color32::from_rgb(128, 210, 158),
    }
}

/// Default tools chrome and the MKC / CBK page: blue accent.
pub const BLUE: Palette = palette(
    [86, 160, 255],
    [56, 98, 152],
    [6, 14, 24],
    [26, 44, 70],
    [16, 25, 38],
);
pub const TOOLS: Palette = BLUE;

/// MKG page: yellow accent.
pub const YELLOW: Palette = palette(
    [245, 200, 66],
    [168, 138, 48],
    [24, 18, 4],
    [62, 52, 20],
    [34, 29, 14],
);

/// GTMID page: orange accent.
pub const ORANGE: Palette = palette(
    [255, 150, 64],
    [178, 104, 46],
    [26, 12, 4],
    [68, 42, 22],
    [37, 24, 15],
);

/// KMID Info page: purple accent.
pub const PURPLE: Palette = palette(
    [178, 150, 255],
    [120, 100, 184],
    [16, 10, 30],
    [46, 36, 74],
    [26, 21, 40],
);

/// MKP page: teal accent.
pub const TEAL: Palette = palette(
    [86, 220, 198],
    [56, 148, 134],
    [5, 22, 20],
    [24, 66, 60],
    [14, 36, 33],
);

pub const WARNING: Color32 = Color32::from_rgb(255, 170, 60);

fn apply_visuals(visuals: &mut egui::Visuals, p: &Palette) {
    visuals.dark_mode = true;
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.bg;
    visuals.extreme_bg_color = p.input;
    visuals.faint_bg_color = p.card;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent_dim;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.slider_trailing_fill = true;

    let radius = egui::CornerRadius::same(6);
    visuals.widgets.noninteractive.bg_fill = p.bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.input;
    visuals.widgets.inactive.weak_bg_fill = p.control;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = radius;

    visuals.widgets.hovered.bg_fill = p.control_hover;
    visuals.widgets.hovered.weak_bg_fill = p.control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent_soft);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.hovered.corner_radius = radius;

    visuals.widgets.active.bg_fill = p.accent_dim;
    visuals.widgets.active.weak_bg_fill = p.accent_dim;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.active.corner_radius = radius;

    visuals.widgets.open = visuals.widgets.hovered;
    visuals.widgets.open.bg_fill = p.input;
    visuals.widgets.open.weak_bg_fill = p.control;
}

fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        foreground_color: true,
        bar_width: 5.0,
        bar_inner_margin: 4.0,
        bar_outer_margin: 2.0,
        ..egui::style::ScrollStyle::solid()
    }
}

/// Install the global base style (dark surfaces + blue accent).
pub fn install_style(ctx: &egui::Context, p: &Palette) {
    ctx.all_styles_mut(|style| {
        apply_visuals(&mut style.visuals, p);
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.scroll = scroll_style();
    });
}

/// Apply the palette to the current subtree (cards, controls, popups).
pub fn apply_theme(ui: &mut Ui, p: &Palette) {
    apply_visuals(ui.visuals_mut(), p);
    ui.spacing_mut().scroll = scroll_style();
}

/// Page identity header: accent bar, big code, localized title, description.
pub fn page_header(ui: &mut Ui, p: &Palette, code: &str, title: &str, description: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 44.0), Sense::hover());
        ui.painter().rect_filled(bar, 1.5, p.accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(code).size(22.0).strong().color(p.accent));
            ui.add_space(1.0);
            ui.label(RichText::new(title).size(13.0).strong().color(p.text));
            ui.add_space(1.0);
            ui.label(RichText::new(description).size(10.5).color(p.muted));
        });
    });
}

/// Rounded section card with the theme's surface/border.
pub fn card<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    egui::Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_min_width((width - 28.0 - 2.0).max(120.0));
            let result = add(ui);
            ui.add_space(1.0);
            result
        })
        .inner
}

/// Accent section title used at the top of every card.
pub fn section_title(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).size(13.0).strong().color(p.accent));
}

/// Muted helper text under a section title.
pub fn section_note(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(10.5).color(p.muted));
}

pub const PATH_HEIGHT: f32 = 28.0;

/// Dark path/input box with a single-line ellipsized path.
pub fn path_box(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    text: &str,
    placeholder: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width.max(24.0), PATH_HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, p.input);
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    let inner = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 9.0, rect.top()),
        egui::pos2(rect.right() - 9.0, rect.bottom()),
    );
    let color = if placeholder { p.muted } else { p.text };
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::monospace(10.8), color);
    job.wrap = egui::text::TextWrapping {
        max_width: inner.width().max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let pos = egui::pos2(inner.left(), rect.center().y - galley.size().y * 0.5);
    painter.with_clip_rect(inner).galley(pos, galley, color);
    response
}

pub fn primary_button(ui: &mut Ui, p: &Palette, text: &str, size: egui::Vec2) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if enabled {
        (p.accent, p.accent, p.accent_ink)
    } else {
        (p.control, p.border, p.muted)
    };
    ui.add_sized(
        size,
        egui::Button::new(RichText::new(text).size(12.5).strong().color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(6.0),
    )
}

pub fn dark_button(ui: &mut Ui, p: &Palette, text: &str, size: egui::Vec2) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if enabled {
        (p.control, p.border_strong, p.text)
    } else {
        (p.input, p.border, p.muted)
    };
    ui.add_sized(
        size,
        egui::Button::new(RichText::new(text).size(11.5).color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(6.0),
    )
}

/// Accent-outline secondary button (safe, non-primary actions).
pub fn accent_button(ui: &mut Ui, p: &Palette, text: &str, size: egui::Vec2) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if enabled {
        (p.accent_wash, p.accent_soft, p.accent)
    } else {
        (p.input, p.border, p.muted)
    };
    ui.add_sized(
        size,
        egui::Button::new(RichText::new(text).size(11.5).color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(6.0),
    )
}

/// Themed checkbox (same geometry as the Settings checkbox).
pub fn checkbox(ui: &mut Ui, p: &Palette, checked: &mut bool, label: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.0), p.text);
    let height = galley.size().y.max(18.0);
    let width = 26.0 + galley.size().x;
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let enabled = ui.is_enabled();
    if response.clicked() && enabled {
        *checked = !*checked;
        response.mark_changed();
    }
    if enabled {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    let box_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    let fill = if !enabled {
        p.input
    } else if *checked {
        p.accent_dim
    } else {
        p.input
    };
    let stroke = if !enabled {
        Stroke::new(1.0, p.border)
    } else if *checked || hovered {
        Stroke::new(1.5, p.accent)
    } else {
        Stroke::new(1.0, p.border_strong)
    };
    painter.rect_filled(box_rect, 4.0, fill);
    painter.rect_stroke(box_rect, 4.0, stroke, egui::StrokeKind::Inside);
    if *checked {
        let p0 = egui::pos2(box_rect.left() + 3.5, box_rect.center().y);
        let p1 = egui::pos2(box_rect.center().x - 0.5, box_rect.bottom() - 4.0);
        let p2 = egui::pos2(box_rect.right() - 3.0, box_rect.top() + 4.0);
        let check = Stroke::new(2.0, if enabled { p.accent } else { p.muted });
        painter.line_segment([p0, p1], check);
        painter.line_segment([p1, p2], check);
    }
    painter.text(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if !enabled {
            p.muted
        } else if hovered {
            Color32::WHITE
        } else {
            p.text
        },
    );
    response
}

/// Themed radio button (same geometry as the Settings radio).
pub fn radio(ui: &mut Ui, p: &Palette, active: bool, label: &str) -> egui::Response {
    let enabled = ui.is_enabled();
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.0), p.text);
    let height = galley.size().y.max(18.0);
    let width = 24.0 + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    let center = egui::pos2(rect.left() + 8.0, rect.center().y);
    let fill = if !enabled {
        p.input
    } else if active {
        p.accent_dim
    } else {
        p.input
    };
    let stroke = if !enabled {
        Stroke::new(1.0, p.border)
    } else if active || hovered {
        Stroke::new(1.5, p.accent)
    } else {
        Stroke::new(1.0, p.border_strong)
    };
    painter.circle_filled(center, 7.5, fill);
    painter.circle_stroke(center, 7.5, stroke);
    if active {
        painter.circle_filled(center, 3.5, if enabled { p.accent } else { p.muted });
    }
    painter.text(
        egui::pos2(rect.left() + 24.0, center.y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if !enabled {
            p.muted
        } else if hovered {
            Color32::WHITE
        } else {
            p.text
        },
    );
    response
}

/// Custom progress bar with the theme's input track and accent fill.
pub fn progress_bar(ui: &mut Ui, p: &Palette, progress: f32, width: f32) {
    let progress = progress.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 20.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, p.input);
    if progress > 0.0 {
        let fill =
            egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * progress, rect.height()));
        painter.rect_filled(fill, 6.0, p.accent_soft);
    }
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.0}%", progress * 100.0),
        FontId::proportional(11.5),
        p.text,
    );
}

/// Dark inset frame used for logs and text outputs.
pub fn input_frame<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    egui::Frame::NONE
        .fill(p.input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_width((width - 16.0 - 2.0).max(80.0));
            add(ui)
        })
        .inner
}

/// Pill tab button with per-tool accent highlight.
pub fn tab_button(ui: &mut Ui, p: &Palette, label: &str, selected: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.5), p.text);
    let width = (galley.size().x + 30.0).max(92.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let (fill, stroke, color) = if selected {
        (p.accent_dim, p.accent, p.accent)
    } else if hovered {
        (p.control_hover, p.accent_soft, p.text)
    } else {
        (p.control, p.border, p.muted)
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        Stroke::new(if selected { 1.5 } else { 1.0 }, stroke),
        egui::StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(12.5), color);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, color);
    response
}

/// Auto-width accent-outline button (used by the KMID copy/save actions).
pub fn accent_button_auto(ui: &mut Ui, p: &Palette, text: &str, height: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if enabled {
        (p.accent_wash, p.accent_soft, p.accent)
    } else {
        (p.input, p.border, p.muted)
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(11.5).color(color))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(6.0)
            .min_size(egui::vec2(0.0, height)),
    )
}

/// Card-based log panel shared by the GTMID page.
pub fn log_card<'a>(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    title: &str,
    clear_label: &str,
    empty_text: &str,
    row_count: usize,
    clear_enabled: bool,
    height: f32,
    line_at: impl Fn(usize) -> (&'a str, bool),
) -> bool {
    let mut clear = false;
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            section_title(ui, p, title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(clear_enabled, |ui| {
                    if dark_button(ui, p, clear_label, egui::vec2(68.0, 24.0)).clicked() {
                        clear = true;
                    }
                });
            });
        });
        ui.add_space(6.0);
        input_frame(ui, p, |ui| {
            let rows = row_count.max(1);
            egui::ScrollArea::vertical()
                .id_salt(id_salt)
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show_rows(ui, 16.0, rows, |ui, range| {
                    if row_count == 0 {
                        ui.label(RichText::new(empty_text).size(11.0).color(p.muted));
                        return;
                    }
                    for index in range {
                        let (text, error) = line_at(index);
                        let color = if error { p.error } else { p.success };
                        ui.add(
                            egui::Label::new(
                                RichText::new(text).monospace().size(10.5).color(color),
                            )
                            .truncate(),
                        )
                        .on_hover_text(text);
                    }
                });
        });
    });
    clear
}
