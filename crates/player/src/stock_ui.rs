//! Professional Stock FX editor UI: category accents, rotary knobs, preset
//! strip, A/B compare, meters and category-specific visualisations.

use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use karaoke_player::audio::stock::{self, StockParam, StockPluginInfo};
use karaoke_player::i18n::tr;

use crate::gui::StockEditorWindow;

struct Palette {
    bg: Color32,
    card: Color32,
    control: Color32,
    control_hover: Color32,
    input: Color32,
    border_strong: Color32,
    text: Color32,
    muted: Color32,
    ink: Color32,
    row_alt: Color32,
    error: Color32,
    knob: Color32,
    graph_text: Color32,
    graph_active: Color32,
}

const DARK: Palette = Palette {
    bg: Color32::from_rgb(8, 9, 11),
    card: Color32::from_rgb(20, 22, 26),
    control: Color32::from_rgb(27, 30, 35),
    control_hover: Color32::from_rgb(37, 41, 47),
    input: Color32::from_rgb(13, 15, 18),
    border_strong: Color32::from_rgb(70, 77, 84),
    text: Color32::from_rgb(242, 244, 238),
    muted: Color32::from_rgb(154, 161, 152),
    ink: Color32::from_rgb(12, 22, 6),
    row_alt: Color32::from_rgb(17, 19, 23),
    error: Color32::from_rgb(235, 110, 110),
    knob: Color32::from_rgb(27, 30, 35),
    graph_text: Color32::from_rgb(154, 161, 152),
    graph_active: Color32::from_rgb(242, 244, 238),
};

const VINTAGE: Palette = Palette {
    bg: Color32::from_rgb(42, 29, 20),
    card: Color32::from_rgb(226, 213, 183),
    control: Color32::from_rgb(201, 185, 155),
    control_hover: Color32::from_rgb(216, 202, 174),
    input: Color32::from_rgb(35, 27, 20),
    border_strong: Color32::from_rgb(102, 84, 61),
    text: Color32::from_rgb(43, 33, 24),
    muted: Color32::from_rgb(108, 90, 68),
    ink: Color32::from_rgb(28, 20, 13),
    row_alt: Color32::from_rgb(74, 58, 43),
    error: Color32::from_rgb(170, 60, 42),
    knob: Color32::from_rgb(53, 41, 31),
    graph_text: Color32::from_rgb(214, 196, 160),
    graph_active: Color32::from_rgb(255, 240, 210),
};

thread_local! {
    static VINTAGE_UI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn set_vintage_ui(vintage: bool) {
    VINTAGE_UI.with(|flag| flag.set(vintage));
}

fn is_vintage_ui() -> bool {
    VINTAGE_UI.with(|flag| flag.get())
}

fn palette() -> &'static Palette {
    if is_vintage_ui() { &VINTAGE } else { &DARK }
}

fn pal_bg() -> Color32 {
    palette().bg
}
fn pal_card() -> Color32 {
    palette().card
}
fn pal_control() -> Color32 {
    palette().control
}
fn pal_control_hover() -> Color32 {
    palette().control_hover
}
fn pal_input() -> Color32 {
    palette().input
}
fn pal_border_strong() -> Color32 {
    palette().border_strong
}
fn pal_text() -> Color32 {
    palette().text
}
fn pal_muted() -> Color32 {
    palette().muted
}
fn pal_ink() -> Color32 {
    palette().ink
}
fn pal_row_alt() -> Color32 {
    palette().row_alt
}
fn pal_error() -> Color32 {
    palette().error
}
fn pal_knob() -> Color32 {
    palette().knob
}
fn pal_graph_text() -> Color32 {
    palette().graph_text
}
fn pal_graph_active() -> Color32 {
    palette().graph_active
}

fn category_accent(category: &str) -> Color32 {
    match category {
        "Dynamics" => Color32::from_rgb(255, 176, 74),
        "EQ" => Color32::from_rgb(86, 160, 255),
        "Time" => Color32::from_rgb(176, 132, 255),
        "Modulation" => Color32::from_rgb(72, 214, 190),
        "Color" => Color32::from_rgb(255, 116, 132),
        "Stereo" => Color32::from_rgb(92, 200, 255),
        "Utility" => Color32::from_rgb(170, 180, 195),
        "Vintage" => Color32::from_rgb(192, 120, 40),
        "Studio" => Color32::from_rgb(72, 196, 224),
        "Pedal" => Color32::from_rgb(255, 150, 70),
        "Amp" => Color32::from_rgb(255, 172, 84),
        "Cab" => Color32::from_rgb(200, 146, 88),
        _ => Color32::from_rgb(180, 255, 70),
    }
}

fn dim(color: Color32, factor: f32) -> Color32 {
    let f = factor.clamp(0.0, 1.0);
    Color32::from_rgb(
        (f32::from(color.r()) * f) as u8,
        (f32::from(color.g()) * f) as u8,
        (f32::from(color.b()) * f) as u8,
    )
}

fn card_frame(accent: Color32) -> egui::Frame {
    egui::Frame::NONE
        .fill(pal_card())
        .stroke(Stroke::new(1.0, dim(accent, 0.28)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
}

pub(crate) fn stock_editor_background(id: &str) -> Color32 {
    if stock::stock_plugin_info(id).is_some_and(|info| info.category == "Vintage") {
        VINTAGE.bg
    } else if stock::stock_plugin_info(id).is_some_and(|info| info.category == "Studio") {
        Color32::from_rgb(20, 23, 27)
    } else if stock::stock_plugin_info(id).is_some_and(|info| info.category == "Pedal") {
        Color32::from_rgb(24, 21, 18)
    } else if stock::stock_plugin_info(id).is_some_and(|info| info.category == "Amp") {
        Color32::from_rgb(24, 20, 18)
    } else if stock::stock_plugin_info(id).is_some_and(|info| info.category == "Cab") {
        Color32::from_rgb(26, 21, 17)
    } else {
        DARK.bg
    }
}

pub(crate) fn stock_editor_animates(id: &str) -> bool {
    stock_plugin_has_meter(id)
        || stock::stock_plugin_info(id).is_some_and(|info| {
            info.category == "Vintage"
                || info.category == "Studio"
                || info.category == "Pedal"
                || info.category == "Amp"
        })
}

pub(crate) fn stock_plugin_has_meter(id: &str) -> bool {
    matches!(
        id,
        "dc-limiter"
            | "dc-compressor"
            | "dc-gate"
            | "dc-expander"
            | "dc-deesser"
            | "dc-vocal-strip"
            | "dc-maximizer"
            | "dc-opto"
            | "dc-fet"
            | "dc-bus-comp"
            | "dc-vari-mu"
            | "dc-vca-comp"
            | "dc-diode-comp"
            | "dcs-multiband-comp"
            | "dcs-dynamic-eq"
            | "dcs-truepeak"
            | "dcs-deesser-pro"
            | "dcs-channel-strip"
            | "dcs-multiband-drive"
            | "dcs-denoise"
            | "dcs-dehum"
            | "dcs-declick"
            | "dcs-dereverb"
            | "dcs-phasescope"
            | "dcs-spectrum"
            | "dcs-convolution"
            | "dcs-pitchfix"
            | "dcs-shimmer"
            | "dcs-vocoder"
            | "dcs-ringmod"
            | "dcs-loudness"
            | "dcs-harmonizer"
            | "dcs-vocal-rider"
            | "dcs-deplosive"
            | "dcs-ensemble"
            | "dcs-stereo-delay"
            | "dcs-imager"
            | "dcgp-overdrive"
            | "dcgp-distortion"
            | "dcgp-fuzz"
            | "dcgp-boost"
            | "dcgp-compressor"
            | "dcgp-gate"
            | "dcgp-chorus"
            | "dcgp-flanger"
            | "dcgp-phaser"
            | "dcgp-tremolo"
            | "dcgp-univibe"
            | "dcgp-autowah"
            | "dcgp-analog-delay"
            | "dcgp-digital-delay"
            | "dcgp-spring-reverb"
            | "dcgp-plate-reverb"
            | "dcgp-octave"
            | "dcgp-graphic-eq"
            | "dcgp-synth"
            | "dcgp-harmonizer"
            | "dcgp-ringmod"
            | "dcgp-bitcrusher"
            | "dcgp-formant"
            | "dcgp-freeze"
            | "dcgp-tuner"
            | "dcgp-buffer"
            | "dcgp-volume"
            | "dcgp-acoustic"
            | "dcgp-bass-driver"
            | "dcgp-bass-preamp"
            | "dcgp-tweed-box"
            | "dcgp-british-box"
            | "dcgp-clean-box"
            | "dcgp-lead-box"
            | "dcgp-modern-box"
            | "dcgp-cab-sim"
    )
}

fn format_stock_value(param: &StockParam, value: f32) -> String {
    if param.is_choice() {
        return param
            .options
            .get(value.round().max(0.0) as usize)
            .copied()
            .unwrap_or("")
            .to_owned();
    }
    match param.unit {
        "%" => format!("{value:.0}%"),
        "dB" => format!("{value:.1} dB"),
        "ms" => format!("{value:.0} ms"),
        "Hz" => {
            if value < 10.0 {
                format!("{value:.2} Hz")
            } else {
                format!("{value:.0} Hz")
            }
        }
        "s" => format!("{value:.2} s"),
        ":1" => format!("{value:.1}:1"),
        "bit" => format!("{value:.0} bit"),
        "x" => format!("{value:.0}x"),
        "deg" => format!("{value:.0}°"),
        _ => format!("{value:.1}"),
    }
}

fn param_is_log(param: &StockParam) -> bool {
    param.min > 0.0
        && (param.unit == "Hz"
            || param.unit == "s"
            || (param.unit == "ms" && param.max / param.min >= 50.0))
}

fn param_norm(param: &StockParam, value: f32) -> f32 {
    let value = param.clamp(value);
    if param_is_log(param) {
        (value / param.min).ln() / (param.max / param.min).ln()
    } else if param.max > param.min {
        (value - param.min) / (param.max - param.min)
    } else {
        0.0
    }
}

fn norm_param(param: &StockParam, norm: f32) -> f32 {
    let norm = norm.clamp(0.0, 1.0);
    if param_is_log(param) {
        param.min * (param.max / param.min).powf(norm)
    } else {
        param.min + (param.max - param.min) * norm
    }
}

fn apply_plugin_values(w: &mut StockEditorWindow) {
    if let Some(plugin) = &w.plugin {
        plugin.set_parameters(&w.values);
    }
    let active = w.ab_active.min(1);
    w.ab_values[active] = Some(w.values.clone());
    w.dirty = true;
}

fn selected_preset_for_values(w: &StockEditorWindow) -> Option<usize> {
    w.presets.iter().position(|preset| {
        preset.values.len() == w.values.len()
            && preset
                .values
                .iter()
                .zip(w.values.iter())
                .all(|(left, right)| (left - right).abs() < 1e-4)
    })
}

fn apply_preset(w: &mut StockEditorWindow, info: &StockPluginInfo, index: usize) {
    let Some(preset) = w.presets.get(index) else {
        return;
    };
    let values = stock::normalise_values(info, &preset.values);
    let name = preset.name.clone();
    w.values = values;
    w.selected_preset = Some(index);
    w.preset_name = tr(&name);
    w.message = None;
    apply_plugin_values(w);
}

fn step_preset(w: &mut StockEditorWindow, info: &StockPluginInfo, delta: isize) {
    if w.presets.is_empty() {
        return;
    }
    let len = w.presets.len() as isize;
    let index = match w.selected_preset {
        Some(current) => (current as isize + delta).rem_euclid(len) as usize,
        None => {
            if delta >= 0 {
                0
            } else {
                (len - 1) as usize
            }
        }
    };
    apply_preset(w, info, index);
}

fn switch_ab(w: &mut StockEditorWindow, target: usize) {
    let target = target.min(1);
    if w.ab_active == target {
        return;
    }
    if w.ab_values[target].is_none() {
        w.ab_values[target] = Some(w.values.clone());
    }
    let values = w.ab_values[target]
        .clone()
        .unwrap_or_else(|| w.values.clone());
    w.ab_active = target;
    w.values = values;
    apply_plugin_values(w);
    w.selected_preset = selected_preset_for_values(w);
    w.preset_name = w
        .selected_preset
        .and_then(|index| w.presets.get(index))
        .map(|preset| tr(&preset.name))
        .unwrap_or_default();
    w.message = None;
}

fn stock_button(
    ui: &mut egui::Ui,
    text: &str,
    size: egui::Vec2,
    accent: Color32,
    primary: bool,
) -> egui::Response {
    stock_button_y(ui, text, size, accent, primary, 0.0)
}

fn stock_button_y(
    ui: &mut egui::Ui,
    text: &str,
    size: egui::Vec2,
    accent: Color32,
    primary: bool,
    offset_y: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let rect = rect.translate(egui::vec2(0.0, offset_y));
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if primary {
        if pressed { dim(accent, 0.8) } else { accent }
    } else if pressed {
        dim(accent, 0.35)
    } else if hovered {
        pal_control_hover()
    } else {
        pal_control()
    };
    let text_color = if primary { pal_ink() } else { pal_text() };
    let border = if primary {
        accent
    } else if hovered {
        dim(accent, 0.8)
    } else {
        pal_border_strong()
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, fill);
    painter.rect_stroke(
        rect,
        5.0,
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

fn stock_toggle(ui: &mut egui::Ui, text: &str, active: bool, accent: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let hovered = response.hovered();
    let fill = if active {
        accent
    } else if hovered {
        pal_control_hover()
    } else {
        pal_control()
    };
    let text_color = if active { pal_ink() } else { pal_text() };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, fill);
    painter.rect_stroke(
        rect,
        5.0,
        Stroke::new(
            1.0,
            if active {
                accent
            } else if hovered {
                dim(accent, 0.7)
            } else {
                pal_border_strong()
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

pub(crate) fn stock_editor_ui(ui: &mut egui::Ui, w: &mut StockEditorWindow) {
    set_vintage_ui(false);
    crate::gui::settings_apply_theme(ui);
    ui.set_width(ui.available_width());
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    let Some(info) = stock::stock_plugin_info(&w.plugin_id) else {
        ui.label(
            RichText::new(tr("Unknown stock plug-in"))
                .size(13.0)
                .color(pal_error()),
        );
        return;
    };
    let vintage = info.category == "Vintage";
    let studio = info.category == "Studio";
    let pedal = info.category == "Pedal";
    let amp = info.category == "Amp";
    let cab = info.category == "Cab";
    set_vintage_ui(vintage);
    if vintage {
        let accent = category_accent("Vintage");
        let text = Color32::from_rgb(238, 230, 214);
        let ink = Color32::from_rgb(24, 18, 12);
        let visuals = ui.visuals_mut();
        visuals.window_fill = Color32::from_rgb(34, 30, 26);
        visuals.extreme_bg_color = Color32::from_rgb(18, 17, 15);
        visuals.faint_bg_color = Color32::from_rgb(38, 34, 30);
        visuals.override_text_color = Some(text);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 35, 31);
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 35, 31);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(104, 92, 74));
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(54, 49, 43);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 49, 43);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text);
        visuals.widgets.active.bg_fill = accent;
        visuals.widgets.active.weak_bg_fill = accent;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, ink);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, ink);
        visuals.selection.bg_fill = Color32::from_rgb(176, 118, 48);
        visuals.selection.stroke = Stroke::new(1.0, ink);
        visuals.slider_trailing_fill = true;
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let width = rect.width().max(1.0);
        for index in 0..10 {
            let x = rect.left() + (index as f32 + 0.5) * width / 10.0;
            painter.line_segment(
                [
                    egui::pos2(x, rect.top()),
                    egui::pos2(x + 5.0, rect.bottom()),
                ],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 18)),
            );
        }
        let height = rect.height().max(1.0);
        for index in 0..18 {
            let y = rect.top() + (index as f32 + 0.5) * height / 18.0;
            painter.line_segment(
                [
                    egui::pos2(rect.left(), y),
                    egui::pos2(rect.right(), y + 1.5),
                ],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 10)),
            );
        }
    }
    let accent = category_accent(info.category);
    let width = ui.available_width();
    if vintage {
        stock_vintage_editor_ui(ui, w, info, width);
        return;
    }
    if studio {
        stock_studio_editor_ui(ui, w, info, width);
        return;
    }
    if pedal {
        stock_pedal_editor_ui(ui, w, info, width);
        return;
    }
    if amp {
        stock_amp_editor_ui(ui, w, info, width);
        return;
    }
    if cab {
        stock_cab_editor_ui(ui, w, info, width);
        return;
    }

    stock_header(ui, w, info, accent, width);
    ui.add_space(6.0);
    stock_preset_card(ui, w, info, accent, width);
    ui.add_space(6.0);
    stock_visual(ui, w, info, accent, width);

    let choices: Vec<usize> = info
        .params
        .iter()
        .enumerate()
        .filter(|(_, param)| param.is_choice())
        .map(|(index, _)| index)
        .collect();
    if !choices.is_empty() {
        stock_choices_card(ui, w, info, accent, width, &choices);
        ui.add_space(6.0);
    }

    let continuous: Vec<usize> = info
        .params
        .iter()
        .enumerate()
        .filter(|(_, param)| !param.is_choice())
        .map(|(index, _)| index)
        .collect();
    if !continuous.is_empty() {
        stock_knobs_card(ui, w, info, accent, width, &continuous);
    }
}

fn stock_header(
    ui: &mut egui::Ui,
    w: &StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    egui::Frame::NONE
        .fill(pal_card())
        .stroke(Stroke::new(1.0, dim(accent, 0.5)))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((width - 28.0).max(120.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                let (badge_rect, _) =
                    ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                let painter = ui.painter_at(badge_rect);
                painter.rect_filled(badge_rect, 8.0, accent);
                painter.rect_stroke(
                    badge_rect,
                    8.0,
                    Stroke::new(1.0, dim(accent, 0.6)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    badge_rect.center(),
                    Align2::CENTER_CENTER,
                    "DC",
                    FontId::proportional(13.0),
                    pal_ink(),
                );

                ui.vertical(|ui| {
                    let text_width = (ui.available_width() - 110.0).max(120.0);
                    ui.set_width(text_width);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new(info.name)
                                .size(16.0)
                                .strong()
                                .color(pal_text()),
                        );
                        let category = tr(info.category);
                        let pill_width = (category.chars().count() as f32 * 6.2 + 20.0).max(76.0);
                        let (pill_rect, _) = ui.allocate_exact_size(
                            egui::vec2(pill_width, 20.0),
                            egui::Sense::hover(),
                        );
                        let painter = ui.painter_at(pill_rect);
                        painter.rect_filled(pill_rect, 10.0, dim(accent, 0.22));
                        painter.rect_stroke(
                            pill_rect,
                            10.0,
                            Stroke::new(1.0, dim(accent, 0.65)),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            pill_rect.center(),
                            Align2::CENTER_CENTER,
                            category,
                            FontId::proportional(10.5),
                            accent,
                        );
                    });
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(tr(info.description))
                                .size(12.0)
                                .color(pal_muted()),
                        )
                        .wrap(),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.vertical(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            ui.label(RichText::new(&w.location).size(9.5).color(pal_muted()));
                        });
                        ui.add_space(5.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            ui.label(
                                RichText::new("DontreeCrab")
                                    .size(9.0)
                                    .color(dim(accent, 0.85)),
                            );
                        });
                    });
                });
            });
        });
}

fn stock_preset_card(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (preset_label, _) =
                ui.allocate_exact_size(egui::vec2(46.0, 24.0), egui::Sense::hover());
            ui.painter().text(
                egui::pos2(preset_label.left(), preset_label.center().y + 1.0),
                Align2::LEFT_CENTER,
                tr("Preset"),
                FontId::proportional(10.5),
                pal_muted(),
            );
            if stock_button_y(ui, "<", egui::vec2(24.0, 24.0), accent, false, 2.0).clicked() {
                step_preset(w, info, -1);
            }
            let current = w
                .selected_preset
                .and_then(|index| w.presets.get(index))
                .map(|preset| tr(&preset.name))
                .unwrap_or_else(|| tr("Custom"));
            let names: Vec<String> = w.presets.iter().map(|preset| tr(&preset.name)).collect();
            let mut chosen: Option<usize> = None;
            egui::ComboBox::from_id_salt("stock_editor_preset")
                .width(158.0)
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
            if stock_button(ui, ">", egui::vec2(24.0, 24.0), accent, false).clicked() {
                step_preset(w, info, 1);
            }
            if stock_button(ui, &tr("Reset"), egui::vec2(58.0, 24.0), accent, false).clicked() {
                w.selected_preset = None;
                w.preset_name.clear();
                w.values = stock::default_values(info);
                w.message = None;
                apply_plugin_values(w);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let b_response = stock_toggle(ui, "B", w.ab_active == 1, accent);
                if b_response.clicked() {
                    switch_ab(w, 1);
                }
                b_response.on_hover_text(tr("Compare A/B"));
                let a_response = stock_toggle(ui, "A", w.ab_active == 0, accent);
                if a_response.clicked() {
                    switch_ab(w, 0);
                }
                a_response.on_hover_text(tr("Compare A/B"));
            });
        });
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let name_width = (ui.available_width() - 104.0).max(120.0);
            ui.add_sized(
                [name_width, 24.0],
                egui::TextEdit::singleline(&mut w.preset_name)
                    .hint_text(tr("Preset name"))
                    .font(FontId::proportional(12.0)),
            );
            if stock_button(ui, &tr("Save preset"), egui::vec2(96.0, 24.0), accent, true).clicked()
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
            ui.add_space(5.0);
            ui.label(RichText::new(message).size(10.0).color(if *is_error {
                pal_error()
            } else {
                accent
            }));
        }
    });
}

fn stock_choices_card(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
    choices: &[usize],
) {
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        for (row_index, &index) in choices.iter().enumerate() {
            let param = &info.params[index];
            let mut value = w.values.get(index).copied().unwrap_or(param.default);
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_sized(
                    [118.0, 22.0],
                    egui::Label::new(RichText::new(tr(param.name)).size(10.5).color(pal_muted())),
                );
                if param.options.len() <= 3 {
                    for (option_index, option) in param.options.iter().enumerate() {
                        let active = value.round().max(0.0) as usize == option_index;
                        if stock_button(ui, &tr(option), egui::vec2(80.0, 22.0), accent, active)
                            .clicked()
                        {
                            value = option_index as f32;
                            changed = true;
                        }
                    }
                } else {
                    let selected = param
                        .options
                        .get(value.round().max(0.0) as usize)
                        .copied()
                        .map(tr)
                        .unwrap_or_default();
                    egui::ComboBox::from_id_salt(("stock_choice", index))
                        .width(180.0)
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for (option_index, option) in param.options.iter().enumerate() {
                                if ui
                                    .selectable_value(&mut value, option_index as f32, tr(option))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                }
            });
            if changed {
                let clamped = param.clamp(value);
                if let Some(slot) = w.values.get_mut(index) {
                    *slot = clamped;
                }
                w.selected_preset = None;
                w.message = None;
                apply_plugin_values(w);
            }
            if row_index + 1 < choices.len() {
                ui.add_space(5.0);
            }
        }
    });
}

fn stock_knobs_card(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
    indices: &[usize],
) {
    card_frame(accent).show(ui, |ui| {
        let content_width = (width - 20.0).max(120.0);
        ui.set_min_width(content_width);
        let count = indices.len();
        let columns = if count <= 5 {
            count.max(1)
        } else if count <= 8 {
            4
        } else {
            5
        };
        let spacing = 6.0f32;
        let cell_width = ((content_width - spacing * (columns.saturating_sub(1)) as f32)
            / columns as f32)
            .max(62.0);
        let rows = count.div_ceil(columns);
        let mut cursor = 0usize;
        for row in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for _ in 0..columns {
                    if cursor >= count {
                        break;
                    }
                    let param_index = indices[cursor];
                    cursor += 1;
                    let param = &info.params[param_index];
                    let mut value = w.values.get(param_index).copied().unwrap_or(param.default);
                    let mut changed = false;
                    let cell = egui::vec2(cell_width, 74.0);
                    let (rect, _) = ui.allocate_exact_size(cell, egui::Sense::hover());
                    let response = ui.interact(
                        rect,
                        ui.scope_id().with(("stock_knob", param_index)),
                        egui::Sense::click_and_drag(),
                    );
                    if response.hovered() || response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if response.dragged() {
                        let delta = ui.input(|input| input.pointer.delta());
                        if delta.y != 0.0 {
                            let fine = ui.input(|input| input.modifiers.shift);
                            let sensitivity = if fine { 0.0015 } else { 0.005 };
                            let norm =
                                (param_norm(param, value) - delta.y * sensitivity).clamp(0.0, 1.0);
                            value = norm_param(param, norm);
                            changed = true;
                        }
                    }
                    if response.double_clicked() {
                        value = param.default;
                        changed = true;
                    }
                    if response.hovered() {
                        let notches: f32 = ui.input(|input| {
                            input
                                .events
                                .iter()
                                .filter_map(|event| match event {
                                    egui::Event::MouseWheel { unit, delta, .. } => {
                                        Some(match unit {
                                            egui::MouseWheelUnit::Line => delta.y,
                                            egui::MouseWheelUnit::Point => delta.y / 50.0,
                                            egui::MouseWheelUnit::Page => delta.y,
                                        })
                                    }
                                    _ => None,
                                })
                                .sum()
                        });
                        if notches != 0.0 {
                            let fine = ui.input(|input| input.modifiers.shift);
                            let step = if fine { 0.006 } else { 0.025 };
                            let norm = (param_norm(param, value) + notches * step).clamp(0.0, 1.0);
                            value = norm_param(param, norm);
                            changed = true;
                        }
                    }

                    let painter = ui.painter_at(rect);
                    painter.text(
                        egui::pos2(rect.center().x, rect.top() + 6.0),
                        Align2::CENTER_CENTER,
                        tr(param.name),
                        FontId::proportional(9.5),
                        pal_muted(),
                    );
                    let center = egui::pos2(rect.center().x, rect.top() + 37.0);
                    let start = 0.75 * std::f32::consts::PI;
                    let sweep = 1.5 * std::f32::consts::PI;
                    let arc_radius = 21.0f32;
                    let arc_points = |from: f32, to: f32| -> Vec<Pos2> {
                        let steps = 28usize;
                        (0..=steps)
                            .map(|step| {
                                let angle = from + (to - from) * step as f32 / steps as f32;
                                egui::pos2(
                                    center.x + angle.cos() * arc_radius,
                                    center.y + angle.sin() * arc_radius,
                                )
                            })
                            .collect()
                    };
                    painter.add(egui::Shape::line(
                        arc_points(start, start + sweep),
                        Stroke::new(3.0, pal_input()),
                    ));
                    let norm = param_norm(param, value).clamp(0.0, 1.0);
                    if norm > 0.001 {
                        painter.add(egui::Shape::line(
                            arc_points(start, start + sweep * norm),
                            Stroke::new(3.0, accent),
                        ));
                    }
                    let active = response.hovered() || response.dragged();
                    painter.circle_filled(center, 15.0, pal_knob());
                    painter.circle_stroke(
                        center,
                        15.0,
                        Stroke::new(1.0, if active { accent } else { pal_border_strong() }),
                    );
                    painter.circle_stroke(center, 10.0, Stroke::new(1.0, pal_row_alt()));
                    let angle = start + sweep * norm;
                    let dir = egui::vec2(angle.cos(), angle.sin());
                    painter.line_segment(
                        [center + dir * 5.0, center + dir * 12.0],
                        Stroke::new(1.8, accent),
                    );
                    painter.text(
                        egui::pos2(rect.center().x, rect.top() + 63.0),
                        Align2::CENTER_CENTER,
                        format_stock_value(param, value),
                        FontId::proportional(10.0),
                        accent,
                    );

                    if changed {
                        let clamped = param.clamp(value);
                        if let Some(slot) = w.values.get_mut(param_index) {
                            *slot = clamped;
                        }
                        w.selected_preset = None;
                        w.message = None;
                        apply_plugin_values(w);
                    }
                }
            });
            if row + 1 < rows {
                ui.add_space(6.0);
            }
        }
    });
}

fn stock_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    match info.category {
        "EQ" => stock_eq_visual(ui, w, info, accent, width),
        "Dynamics" => stock_dynamics_visual(ui, w, info, accent, width),
        "Color" => stock_color_visual(ui, w, info, accent, width),
        "Time" => stock_time_visual(ui, w, info, accent, width),
        "Modulation" => stock_modulation_visual(ui, w, info, accent, width),
        "Stereo" | "Utility" => stock_stereo_visual(ui, w, info, accent, width),
        "Special" => stock_special_visual(ui, w, info, accent, width),
        "Vintage" => stock_vintage_visual(ui, w, info, accent, width),
        _ => {}
    }
}

fn draw_grid(
    painter: &egui::Painter,
    rect: Rect,
    x_lines: &[f32],
    y_lines: &[f32],
    x_for: &dyn Fn(f32) -> f32,
    y_for: &dyn Fn(f32) -> f32,
) {
    for &x_value in x_lines {
        let x = x_for(x_value);
        painter.line_segment(
            [
                egui::pos2(x, rect.top() + 1.0),
                egui::pos2(x, rect.bottom() - 1.0),
            ],
            Stroke::new(1.0, pal_row_alt()),
        );
    }
    for &y_value in y_lines {
        let y = y_for(y_value);
        painter.line_segment(
            [
                egui::pos2(rect.left() + 1.0, y),
                egui::pos2(rect.right() - 1.0, y),
            ],
            Stroke::new(
                if y_value.abs() < 0.001 { 1.2 } else { 1.0 },
                if y_value.abs() < 0.001 {
                    pal_border_strong()
                } else {
                    pal_row_alt()
                },
            ),
        );
    }
}

fn graph_rect(ui: &mut egui::Ui, height: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, pal_input());
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, pal_border_strong()),
        egui::StrokeKind::Inside,
    );
    rect
}

fn eq_x_for(rect: Rect, freq: f32) -> f32 {
    let f_min = 20.0f32;
    let f_max = 20_000.0f32;
    rect.left() + rect.width() * ((freq.ln() - f_min.ln()) / (f_max.ln() - f_min.ln()))
}

fn eq_freq_at(rect: Rect, x: f32) -> f32 {
    let f_min = 20.0f32;
    let f_max = 20_000.0f32;
    let t = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    f_min * (f_max / f_min).powf(t)
}

fn eq_y_for(rect: Rect, db: f32) -> f32 {
    rect.bottom() - rect.height() * ((db + 18.0) / 36.0).clamp(0.0, 1.0)
}

fn eq_db_at(rect: Rect, y: f32) -> f32 {
    let t = 1.0 - ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    -18.0 + 36.0 * t
}

fn stock_eq_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    let mut changed = false;
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Frequency response"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(tr("Drag points to adjust"))
                        .size(10.0)
                        .color(dim(accent, 0.85)),
                );
            });
        });
        ui.add_space(5.0);
        let rect = graph_rect(ui, 112.0);
        let painter = ui.painter_at(rect);
        draw_grid(
            &painter,
            rect,
            &[50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0],
            &[-12.0, 0.0, 12.0],
            &|freq| eq_x_for(rect, freq),
            &|db| eq_y_for(rect, db),
        );
        let points: Vec<Pos2> = (0..180)
            .map(|index| {
                let t = index as f32 / 179.0;
                let freq = 20.0 * 1000.0f32.powf(t);
                let db = stock::frequency_response_db(info.id, &w.values, freq, 48_000.0)
                    .unwrap_or(0.0)
                    .clamp(-18.0, 18.0);
                egui::pos2(eq_x_for(rect, freq), eq_y_for(rect, db))
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, accent)));
        for (freq, label) in [(100.0f32, "100"), (1000.0, "1k"), (10000.0, "10k")] {
            painter.text(
                egui::pos2(eq_x_for(rect, freq) + 3.0, rect.bottom() - 8.0),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(8.5),
                pal_graph_text(),
            );
        }

        if info.id == "dc-parametric-eq" {
            let handles: [(usize, usize, usize, &str); 3] =
                [(0, 1, 0, "Low"), (2, 3, 1, "Mid"), (5, 6, 2, "High")];
            for (freq_index, gain_index, band, label) in handles {
                let freq = w
                    .values
                    .get(freq_index)
                    .copied()
                    .unwrap_or(info.params[freq_index].default);
                let gain = w
                    .values
                    .get(gain_index)
                    .copied()
                    .unwrap_or(info.params[gain_index].default);
                let point = egui::pos2(eq_x_for(rect, freq), eq_y_for(rect, gain));
                let hit = Rect::from_center_size(point, egui::vec2(24.0, 24.0));
                let response = ui.interact(
                    hit,
                    ui.scope_id().with(("stock_eq_handle", band)),
                    egui::Sense::click_and_drag(),
                );
                if response.dragged()
                    && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
                {
                    let new_freq = eq_freq_at(rect, pointer.x)
                        .clamp(info.params[freq_index].min, info.params[freq_index].max);
                    let new_gain = eq_db_at(rect, pointer.y)
                        .clamp(info.params[gain_index].min, info.params[gain_index].max);
                    if let Some(slot) = w.values.get_mut(freq_index) {
                        *slot = new_freq;
                    }
                    if let Some(slot) = w.values.get_mut(gain_index) {
                        *slot = new_gain;
                    }
                    changed = true;
                }
                if response.double_clicked() {
                    if let Some(slot) = w.values.get_mut(freq_index) {
                        *slot = info.params[freq_index].default;
                    }
                    if let Some(slot) = w.values.get_mut(gain_index) {
                        *slot = info.params[gain_index].default;
                    }
                    changed = true;
                }
                if band == 1 && response.hovered() {
                    let notches: f32 = ui.input(|input| {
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
                    });
                    if notches != 0.0 {
                        let param = &info.params[4];
                        let current = w.values.get(4).copied().unwrap_or(param.default);
                        let norm = (param_norm(param, current) + notches * 0.03).clamp(0.0, 1.0);
                        if let Some(slot) = w.values.get_mut(4) {
                            *slot = param.clamp(norm_param(param, norm));
                        }
                        changed = true;
                    }
                }
                let active = response.hovered() || response.dragged();
                painter.circle_filled(point, if active { 7.0 } else { 5.5 }, accent);
                painter.circle_stroke(
                    point,
                    if active { 7.0 } else { 5.5 },
                    Stroke::new(1.5, if active { pal_text() } else { pal_bg() }),
                );
                painter.text(
                    egui::pos2(point.x, point.y - 13.0),
                    Align2::CENTER_CENTER,
                    tr(label),
                    FontId::proportional(9.5),
                    if active {
                        pal_graph_active()
                    } else {
                        pal_graph_text()
                    },
                );
            }
        } else if info.id == "dc-tilt-eq" {
            let pivot = w.values.get(1).copied().unwrap_or(1000.0);
            let tilt = w.values.get(0).copied().unwrap_or(0.0);
            let point = egui::pos2(eq_x_for(rect, pivot), eq_y_for(rect, tilt / 100.0 * 12.0));
            let hit = Rect::from_center_size(point, egui::vec2(24.0, 24.0));
            let response = ui.interact(
                hit,
                ui.scope_id().with("stock_eq_handle_tilt"),
                egui::Sense::click_and_drag(),
            );
            if response.dragged()
                && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
            {
                let pivot_param = &info.params[1];
                let tilt_param = &info.params[0];
                let new_pivot = eq_freq_at(rect, pointer.x).clamp(pivot_param.min, pivot_param.max);
                let new_tilt = (eq_db_at(rect, pointer.y) / 12.0 * 100.0)
                    .clamp(tilt_param.min, tilt_param.max);
                if let Some(slot) = w.values.get_mut(1) {
                    *slot = new_pivot;
                }
                if let Some(slot) = w.values.get_mut(0) {
                    *slot = new_tilt;
                }
                changed = true;
            }
            if response.double_clicked() {
                if let Some(slot) = w.values.get_mut(1) {
                    *slot = info.params[1].default;
                }
                if let Some(slot) = w.values.get_mut(0) {
                    *slot = info.params[0].default;
                }
                changed = true;
            }
            let active = response.hovered() || response.dragged();
            painter.circle_filled(point, if active { 7.0 } else { 5.5 }, accent);
            painter.circle_stroke(
                point,
                if active { 7.0 } else { 5.5 },
                Stroke::new(1.5, if active { pal_text() } else { pal_bg() }),
            );
        } else if info.id == "dc-filter" {
            let cutoff = w.values.get(1).copied().unwrap_or(1000.0);
            let resonance = w.values.get(2).copied().unwrap_or(0.707);
            let res_param = &info.params[2];
            let norm = param_norm(res_param, resonance);
            let point = egui::pos2(
                eq_x_for(rect, cutoff),
                rect.top() + 16.0 + (1.0 - norm) * (rect.height() - 32.0),
            );
            let hit = Rect::from_center_size(point, egui::vec2(24.0, 24.0));
            let response = ui.interact(
                hit,
                ui.scope_id().with("stock_eq_handle_filter"),
                egui::Sense::click_and_drag(),
            );
            if response.dragged()
                && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
            {
                let cutoff_param = &info.params[1];
                let new_cutoff =
                    eq_freq_at(rect, pointer.x).clamp(cutoff_param.min, cutoff_param.max);
                let y_norm = (1.0
                    - (pointer.y - rect.top() - 16.0) / (rect.height() - 32.0).max(1.0))
                .clamp(0.0, 1.0);
                if let Some(slot) = w.values.get_mut(1) {
                    *slot = new_cutoff;
                }
                if let Some(slot) = w.values.get_mut(2) {
                    *slot = res_param.clamp(norm_param(res_param, y_norm));
                }
                changed = true;
            }
            if response.double_clicked() {
                if let Some(slot) = w.values.get_mut(1) {
                    *slot = info.params[1].default;
                }
                if let Some(slot) = w.values.get_mut(2) {
                    *slot = info.params[2].default;
                }
                changed = true;
            }
            painter.line_segment(
                [
                    egui::pos2(point.x, rect.top() + 1.0),
                    egui::pos2(point.x, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0, dim(accent, 0.5)),
            );
            let active = response.hovered() || response.dragged();
            painter.circle_filled(point, if active { 7.0 } else { 5.5 }, accent);
            painter.circle_stroke(
                point,
                if active { 7.0 } else { 5.5 },
                Stroke::new(1.5, if active { pal_text() } else { pal_bg() }),
            );
        }
    });
    if changed {
        w.selected_preset = None;
        w.message = None;
        apply_plugin_values(w);
    }
    ui.add_space(6.0);
}

fn stock_meter_card(ui: &mut egui::Ui, w: &mut StockEditorWindow, accent: Color32, width: f32) {
    let meter = w
        .plugin
        .as_ref()
        .map_or(0.0, |plugin| plugin.meter().clamp(0.0, 1.0));
    let now = ui.input(|input| input.time);
    if meter >= w.meter_peak {
        w.meter_peak = meter;
        w.meter_peak_at = now;
    } else if now - w.meter_peak_at > 1.2 {
        w.meter_peak = (w.meter_peak - 0.012).max(meter);
    }
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Gain reduction"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.1} dB", -meter * 60.0))
                        .size(11.0)
                        .strong()
                        .color(if meter > 0.01 { accent } else { pal_muted() }),
                );
            });
        });
        ui.add_space(5.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 11.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, pal_input());
        let fill_width = rect.width() * meter;
        if fill_width > 0.5 {
            let fill = Rect::from_min_size(rect.min, egui::vec2(fill_width, rect.height()));
            let color = if meter > 0.65 { pal_error() } else { accent };
            painter.rect_filled(fill, 4.0, color);
        }
        if w.meter_peak > 0.005 {
            let x = rect.left() + rect.width() * w.meter_peak;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                Stroke::new(1.5, pal_text()),
            );
        }
        ui.add_space(3.0);
        let (scale_rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
        let painter = ui.painter_at(scale_rect);
        for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0, 0.0] {
            let t = (-db / 60.0).clamp(0.0, 1.0);
            let x = scale_rect.left() + scale_rect.width() * t;
            painter.line_segment(
                [
                    egui::pos2(x, scale_rect.top()),
                    egui::pos2(x, scale_rect.top() + 3.0),
                ],
                Stroke::new(1.0, pal_border_strong()),
            );
            let align = if db <= -60.0 {
                Align2::LEFT_TOP
            } else if db >= 0.0 {
                Align2::RIGHT_TOP
            } else {
                Align2::CENTER_TOP
            };
            painter.text(
                egui::pos2(x, scale_rect.top() + 3.0),
                align,
                format!("{db:.0}"),
                FontId::proportional(8.5),
                pal_muted(),
            );
        }
    });
}

fn stock_dynamics_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    if info.id == "dc-compressor" || info.id == "dc-expander" {
        let values = w.values.clone();
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(
                RichText::new(tr("Transfer curve"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.add_space(4.0);
            let rect = graph_rect(ui, 68.0);
            let painter = ui.painter_at(rect);
            let x_for = |db: f32| rect.left() + rect.width() * ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            let y_for =
                |db: f32| rect.bottom() - rect.height() * ((db + 60.0) / 66.0).clamp(0.0, 1.0);
            draw_grid(
                &painter,
                rect,
                &[-48.0, -36.0, -24.0, -12.0],
                &[-48.0, -36.0, -24.0, -12.0, 0.0],
                &x_for,
                &y_for,
            );
            let threshold = values.first().copied().unwrap_or(-18.0);
            let ratio = values.get(1).copied().unwrap_or(4.0).max(1.0);
            let makeup = if info.id == "dc-compressor" {
                values.get(4).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let range = if info.id == "dc-expander" {
                values.get(4).copied().unwrap_or(-30.0)
            } else {
                -60.0
            };
            let points: Vec<Pos2> = (0..=120)
                .map(|index| {
                    let input = -60.0 + 60.0 * index as f32 / 120.0;
                    let output = if info.id == "dc-compressor" {
                        let compressed = if input > threshold {
                            threshold + (input - threshold) / ratio
                        } else {
                            input
                        };
                        compressed + makeup
                    } else {
                        let reduction = if input < threshold {
                            ((input - threshold) * (ratio - 1.0)).max(range)
                        } else {
                            0.0
                        };
                        input + reduction
                    };
                    egui::pos2(x_for(input), y_for(output.clamp(-60.0, 6.0)))
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(2.0, accent)));
            painter.text(
                egui::pos2(rect.left() + 5.0, rect.top() + 9.0),
                Align2::LEFT_CENTER,
                tr("IN"),
                FontId::proportional(8.5),
                pal_graph_text(),
            );
            painter.text(
                egui::pos2(rect.right() - 5.0, rect.bottom() - 8.0),
                Align2::RIGHT_CENTER,
                tr("OUT"),
                FontId::proportional(8.5),
                pal_graph_text(),
            );
        });
        ui.add_space(6.0);
    }
    if stock_plugin_has_meter(info.id) {
        stock_meter_card(ui, w, accent, width);
        ui.add_space(6.0);
    }
}

fn waveshape_for_visual(id: &str, values: &[f32], x: f32) -> f32 {
    let drive = 10.0f32.powf(values.get(1).copied().unwrap_or(0.0) / 20.0);
    if id == "dc-saturation" {
        let mode = values.first().copied().unwrap_or(0.0).round() as usize;
        match mode {
            0 => (x * drive).tanh(),
            1 => {
                let v = (x * drive).tanh();
                v - 0.12 * v * v
            }
            2 => (x * drive + 0.18).tanh() - 0.18f32.tanh(),
            _ => x + (x * drive * 2.0).tanh() * 0.8,
        }
    } else {
        let mode = values.first().copied().unwrap_or(0.0).round() as usize;
        match mode {
            1 => (x * drive).clamp(-1.0, 1.0),
            2 => {
                let v = (x * drive).clamp(-20.0, 20.0);
                let t = (v + 1.0).rem_euclid(4.0);
                if t <= 2.0 { t - 1.0 } else { 3.0 - t }
            }
            _ => (x * drive).tanh(),
        }
    }
}

fn stock_color_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    if info.id == "dc-saturation" || info.id == "dc-distortion" {
        let values = w.values.clone();
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(
                RichText::new(tr("Waveshaper"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.add_space(4.0);
            let rect = graph_rect(ui, 68.0);
            let painter = ui.painter_at(rect);
            let x_for = |v: f32| rect.left() + rect.width() * ((v + 1.0) / 2.0);
            let y_for = |v: f32| rect.bottom() - rect.height() * ((v + 1.2) / 2.4);
            draw_grid(
                &painter,
                rect,
                &[-0.5, 0.5],
                &[-1.0, 0.0, 1.0],
                &x_for,
                &y_for,
            );
            let points: Vec<Pos2> = (0..=160)
                .map(|index| {
                    let x = -1.0 + 2.0 * index as f32 / 160.0;
                    let y = waveshape_for_visual(info.id, &values, x).clamp(-1.2, 1.2);
                    egui::pos2(x_for(x), y_for(y))
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(2.0, accent)));
        });
        ui.add_space(6.0);
    } else if info.id == "dc-bitcrusher" {
        let values = w.values.clone();
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(
                RichText::new(tr("Waveshaper"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.add_space(4.0);
            let rect = graph_rect(ui, 82.0);
            let painter = ui.painter_at(rect);
            let x_for = |v: f32| rect.left() + rect.width() * ((v + 1.0) / 2.0);
            let y_for = |v: f32| rect.bottom() - rect.height() * ((v + 1.1) / 2.2);
            draw_grid(
                &painter,
                rect,
                &[-0.5, 0.5],
                &[-1.0, 0.0, 1.0],
                &x_for,
                &y_for,
            );
            let bits = values
                .first()
                .copied()
                .unwrap_or(8.0)
                .round()
                .clamp(2.0, 16.0);
            let levels = 2.0f32.powf(bits - 1.0);
            let steps = 80usize;
            let mut points = Vec::new();
            for index in 0..=steps {
                let x = -1.0 + 2.0 * index as f32 / steps as f32;
                let y = (x * levels).round() / levels;
                points.push(egui::pos2(x_for(x), y_for(y.clamp(-1.1, 1.1))));
            }
            painter.add(egui::Shape::line(points, Stroke::new(1.8, accent)));
        });
        ui.add_space(6.0);
    }
}

fn stock_time_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    let values = w.values.clone();
    if info.id == "dc-delay" {
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(RichText::new(tr("Echoes")).size(10.5).color(pal_muted()));
            ui.add_space(4.0);
            let rect = graph_rect(ui, 78.0);
            let painter = ui.painter_at(rect);
            let sync = values.first().copied().unwrap_or(0.0).round() as usize;
            let time_l = values.get(1).copied().unwrap_or(250.0).max(1.0);
            let time_r = values.get(2).copied().unwrap_or(375.0).max(1.0);
            let feedback = (values.get(3).copied().unwrap_or(35.0) / 100.0).clamp(0.0, 0.95);
            let pingpong = values.get(6).copied().unwrap_or(0.0).round() >= 0.5;
            let (delay_l, delay_r) = if sync > 0 {
                let beat_ms = 60_000.0 / stock::host_tempo().max(1.0);
                let division = match sync {
                    1 => 1.0,
                    2 => 0.5,
                    3 => 0.25,
                    4 => 1.5,
                    _ => 0.75,
                };
                let left = (beat_ms * division).clamp(1.0, 2000.0);
                let right = if pingpong {
                    left
                } else {
                    (left * (time_r / time_l).clamp(0.25, 4.0)).clamp(1.0, 2000.0)
                };
                (left, right)
            } else {
                (time_l, time_r)
            };
            let span = (delay_l.max(delay_r) * 4.0).max(100.0);
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 6.0, rect.bottom() - 12.0),
                    egui::pos2(rect.right() - 6.0, rect.bottom() - 12.0),
                ],
                Stroke::new(1.0, pal_border_strong()),
            );
            for echo in 1..=4 {
                let strength = feedback.powi(echo - 1).clamp(0.05, 1.0);
                let bar_height = (rect.height() - 28.0) * strength;
                for (is_left, delay, color) in
                    [(true, delay_l, accent), (false, delay_r, dim(accent, 0.55))]
                {
                    if pingpong {
                        let left_echo = (echo % 2) == 1;
                        if left_echo != is_left {
                            continue;
                        }
                    }
                    let time = delay * echo as f32;
                    let x =
                        rect.left() + 6.0 + (rect.width() - 12.0) * (time / span).clamp(0.0, 1.0);
                    let bar = Rect::from_min_size(
                        egui::pos2(x - 2.0, rect.bottom() - 12.0 - bar_height),
                        egui::vec2(4.0, bar_height),
                    );
                    painter.rect_filled(bar, 2.0, color);
                }
            }
            painter.text(
                egui::pos2(rect.right() - 8.0, rect.top() + 10.0),
                Align2::RIGHT_CENTER,
                format!("{:.0} ms", delay_l),
                FontId::proportional(9.5),
                pal_graph_text(),
            );
        });
        ui.add_space(6.0);
    } else if info.id == "dc-reverb" {
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(RichText::new(tr("Decay")).size(10.5).color(pal_muted()));
            ui.add_space(4.0);
            let rect = graph_rect(ui, 78.0);
            let painter = ui.painter_at(rect);
            let decay = values.get(2).copied().unwrap_or(2.0).max(0.1);
            let predelay = values.get(3).copied().unwrap_or(20.0).max(0.0);
            let total = predelay + decay * 1000.0;
            let points: Vec<Pos2> = (0..=120)
                .map(|index| {
                    let t_ms = total * index as f32 / 120.0;
                    let amplitude = if t_ms < predelay {
                        0.0
                    } else {
                        (-(t_ms - predelay) / (decay * 1000.0) * 5.0).exp()
                    };
                    let x = rect.left() + rect.width() * index as f32 / 120.0;
                    let y = rect.bottom() - 8.0 - (rect.height() - 16.0) * amplitude;
                    egui::pos2(x, y)
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(2.0, accent)));
            painter.text(
                egui::pos2(rect.right() - 8.0, rect.top() + 10.0),
                Align2::RIGHT_CENTER,
                format!("{decay:.2} s"),
                FontId::proportional(9.5),
                pal_graph_text(),
            );
        });
        ui.add_space(6.0);
    }
}

fn lfo_wave(phase: f32, shape: usize) -> f32 {
    match shape {
        1 => {
            let t = (phase / std::f32::consts::TAU).rem_euclid(1.0);
            4.0 * (t - 0.5).abs() - 1.0
        }
        2 => {
            if phase.sin() >= 0.0 {
                1.0
            } else {
                -1.0
            }
        }
        _ => phase.sin(),
    }
}

fn stock_modulation_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    let values = w.values.clone();
    let (rate, shape) = match info.id {
        "dc-tremolo" => (
            values.first().copied().unwrap_or(4.5),
            values.get(2).copied().unwrap_or(0.0).round() as usize,
        ),
        "dc-autopan" => (
            values.first().copied().unwrap_or(0.5),
            values.get(2).copied().unwrap_or(0.0).round() as usize,
        ),
        _ => (values.first().copied().unwrap_or(0.5), 0),
    };
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("LFO waveform"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{rate:.2} Hz"))
                        .size(10.0)
                        .color(dim(accent, 0.9)),
                );
            });
        });
        ui.add_space(4.0);
        let rect = graph_rect(ui, 68.0);
        let painter = ui.painter_at(rect);
        let center_y = rect.center().y;
        painter.line_segment(
            [
                egui::pos2(rect.left() + 6.0, center_y),
                egui::pos2(rect.right() - 6.0, center_y),
            ],
            Stroke::new(1.0, pal_row_alt()),
        );
        let points: Vec<Pos2> = (0..=160)
            .map(|index| {
                let t = index as f32 / 160.0;
                let phase = t * 2.0 * std::f32::consts::TAU;
                let y = center_y - lfo_wave(phase, shape) * (rect.height() * 0.5 - 12.0);
                egui::pos2(rect.left() + 6.0 + t * (rect.width() - 12.0), y)
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, accent)));
    });
    ui.add_space(6.0);
}

fn stock_stereo_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    let values = w.values.clone();
    let (left, right, spread) = match info.id {
        "dc-width" => {
            let width = values.first().copied().unwrap_or(100.0) / 100.0;
            let pan = values.get(2).copied().unwrap_or(0.0) / 100.0;
            let left = (1.0 - pan).clamp(0.0, 1.0);
            let right = (1.0 + pan).clamp(0.0, 1.0);
            (left, right, (width / 2.0).clamp(0.0, 1.0))
        }
        "dc-mid-side" => {
            let mid = 10.0f32.powf(values.first().copied().unwrap_or(0.0) / 20.0);
            let side = 10.0f32.powf(values.get(1).copied().unwrap_or(0.0) / 20.0);
            let mode = values.get(2).copied().unwrap_or(0.0).round() as usize;
            let left = if mode == 2 { 0.3 } else { (mid + side) * 0.5 };
            let right = if mode == 2 { 0.3 } else { (mid + side) * 0.5 };
            (
                left.clamp(0.0, 1.0),
                right.clamp(0.0, 1.0),
                (side * 0.5).clamp(0.0, 1.0),
            )
        }
        "dc-mono-maker" => {
            let amount = values.get(1).copied().unwrap_or(100.0) / 100.0;
            (0.85, 0.85, (1.0 - amount) * 0.5)
        }
        "dc-gain-phase" => {
            let gain = 10.0f32.powf(values.first().copied().unwrap_or(0.0) / 20.0);
            let channel = values.get(2).copied().unwrap_or(0.0).round() as usize;
            let (left, right) = match channel {
                1 => (0.75, 0.75),
                2 => (1.0, 0.0),
                3 => (0.0, 1.0),
                _ => (1.0, 1.0),
            };
            (
                (left * gain).clamp(0.0, 1.0),
                (right * gain).clamp(0.0, 1.0),
                0.5,
            )
        }
        _ => (0.75, 0.75, 0.5),
    };
    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        ui.label(
            RichText::new(tr("Stereo image"))
                .size(10.5)
                .color(pal_muted()),
        );
        ui.add_space(5.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let center = rect.center().x;
        painter.line_segment(
            [
                egui::pos2(center, rect.top() + 4.0),
                egui::pos2(center, rect.bottom() - 4.0),
            ],
            Stroke::new(1.0, pal_border_strong()),
        );
        let bar_width = (rect.width() * 0.5 - 20.0).max(20.0) * spread.clamp(0.05, 1.0);
        let left_rect = Rect::from_min_size(
            egui::pos2(center - 8.0 - bar_width, rect.center().y - 6.0),
            egui::vec2(bar_width, 12.0),
        );
        let right_rect = Rect::from_min_size(
            egui::pos2(center + 8.0, rect.center().y - 6.0),
            egui::vec2(bar_width, 12.0),
        );
        painter.rect_filled(left_rect, 4.0, dim(accent, left.clamp(0.2, 1.0)));
        painter.rect_filled(right_rect, 4.0, dim(accent, right.clamp(0.2, 1.0)));
        painter.text(
            egui::pos2(left_rect.left() - 4.0, rect.center().y),
            Align2::RIGHT_CENTER,
            tr("L"),
            FontId::proportional(10.0),
            pal_muted(),
        );
        painter.text(
            egui::pos2(right_rect.right() + 4.0, rect.center().y),
            Align2::LEFT_CENTER,
            tr("R"),
            FontId::proportional(10.0),
            pal_muted(),
        );
    });
    ui.add_space(6.0);
}

fn stock_special_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
    if info.id == "dc-vocal-strip" {
        card_frame(accent).show(ui, |ui| {
            ui.set_min_width((width - 20.0).max(120.0));
            ui.label(
                RichText::new(tr("Signal chain"))
                    .size(10.5)
                    .color(pal_muted()),
            );
            ui.add_space(6.0);
            let steps = ["HPF", "Presence", "Compressor", "Makeup"];
            let step_width = (ui.available_width() - 4.0 * 3.0) / 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (index, step) in steps.iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(step_width.max(40.0), 24.0),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 7.0, dim(accent, 0.14));
                    painter.rect_stroke(
                        rect,
                        7.0,
                        Stroke::new(1.0, dim(accent, 0.55)),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        tr(*step),
                        FontId::proportional(9.5),
                        accent,
                    );
                    if index + 1 < steps.len() {
                        painter.text(
                            egui::pos2(rect.right() + 3.0, rect.center().y),
                            Align2::CENTER_CENTER,
                            ">",
                            FontId::proportional(10.0),
                            pal_muted(),
                        );
                    }
                }
            });
        });
        ui.add_space(6.0);
    }
    if stock_plugin_has_meter(info.id) {
        stock_meter_card(ui, w, accent, width);
        ui.add_space(6.0);
    }
}

fn stock_vintage_visual(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    accent: Color32,
    width: f32,
) {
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

    card_frame(accent).show(ui, |ui| {
        ui.set_min_width((width - 20.0).max(120.0));
        let (face, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 100.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(face);
        painter.rect_filled(face, 8.0, Color32::from_rgb(168, 132, 74));
        let inner = face.shrink(3.0);
        painter.rect_filled(inner, 6.0, Color32::from_rgb(245, 236, 208));
        painter.rect_stroke(
            inner,
            6.0,
            Stroke::new(1.0, Color32::from_rgb(92, 74, 48)),
            egui::StrokeKind::Inside,
        );
        let pivot = egui::pos2(inner.center().x, inner.bottom() - 10.0);
        let radius = (inner.height() - 24.0).max(28.0);
        let start_angle = -std::f32::consts::FRAC_PI_2 - 0.85;
        let end_angle = -std::f32::consts::FRAC_PI_2 + 0.85;
        let angle_for = |vu_db: f32| {
            let t = ((vu_db + 20.0) / 23.0).clamp(0.0, 1.0);
            start_angle + (end_angle - start_angle) * t
        };
        let arc_points = |from: f32, to: f32| -> Vec<Pos2> {
            (0..=36)
                .map(|step| {
                    let angle = from + (to - from) * step as f32 / 36.0;
                    egui::pos2(
                        pivot.x + angle.cos() * radius,
                        pivot.y + angle.sin() * radius,
                    )
                })
                .collect()
        };
        let ink = Color32::from_rgb(60, 46, 32);
        let red = Color32::from_rgb(180, 52, 36);
        painter.add(egui::Shape::line(
            arc_points(start_angle, end_angle),
            Stroke::new(1.5, ink),
        ));
        painter.add(egui::Shape::line(
            arc_points(angle_for(0.0), angle_for(3.0)),
            Stroke::new(3.0, red),
        ));
        for (vu, label) in [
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
        ] {
            let angle = angle_for(vu);
            let dir = egui::vec2(angle.cos(), angle.sin());
            painter.line_segment(
                [pivot + dir * (radius - 5.0), pivot + dir * radius],
                Stroke::new(1.2, ink),
            );
            painter.text(
                pivot + dir * (radius - 17.0),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(7.5),
                Color32::from_rgb(70, 54, 38),
            );
        }
        painter.text(
            egui::pos2(inner.center().x, inner.top() + 12.0),
            Align2::CENTER_CENTER,
            "VU",
            FontId::proportional(11.0),
            Color32::from_rgb(70, 54, 38),
        );
        let vu_db = |level: f32| 20.0 * level.max(1e-5).log10() + 12.0;
        let needle = |level: f32, color: Color32| {
            let angle = angle_for(vu_db(level));
            let tip = pivot + egui::vec2(angle.cos(), angle.sin()) * (radius - 2.0);
            painter.line_segment([pivot, tip], Stroke::new(1.6, color));
        };
        needle(w.vu_r, Color32::from_rgb(184, 108, 36));
        needle(w.vu_l, Color32::from_rgb(48, 36, 26));
        painter.circle_filled(pivot, 4.0, ink);
        painter.circle_filled(pivot, 1.6, Color32::from_rgb(196, 160, 92));
        painter.text(
            egui::pos2(inner.left() + 10.0, inner.bottom() - 9.0),
            Align2::LEFT_CENTER,
            tr("L"),
            FontId::proportional(8.0),
            ink,
        );
        painter.text(
            egui::pos2(inner.right() - 10.0, inner.bottom() - 9.0),
            Align2::RIGHT_CENTER,
            tr("R"),
            FontId::proportional(8.0),
            Color32::from_rgb(184, 108, 36),
        );
    });
    ui.add_space(6.0);
    if matches!(info.id, "dc-opto" | "dc-fet" | "dc-bus-comp") {
        stock_meter_card(ui, w, accent, width);
        ui.add_space(6.0);
    }
}
// ---------------------------------------------------------------------------
// Vintage hardware faceplates (Vintage Pack)

#[path = "stock_ui/vintage.rs"]
mod vintage;
use vintage::stock_vintage_editor_ui;
#[path = "stock_ui/studio.rs"]
mod studio;
use studio::stock_studio_editor_ui;
#[path = "stock_ui/pedal.rs"]
mod pedal;
use pedal::stock_pedal_editor_ui;
#[path = "stock_ui/amp.rs"]
mod amp;
use amp::{stock_amp_editor_ui, stock_cab_editor_ui};

#[cfg(test)]
mod tests {
    use super::*;
    use karaoke_player::audio::stock::StockPresetData;

    #[test]
    fn every_stock_editor_renders() {
        let ctx = egui::Context::default();
        for info in stock::stock_plugins() {
            let plugin = stock::create_stock_plugin(info.id, 48_000.0, 64).unwrap();
            let values = stock::default_values(info);
            plugin.set_parameters(&values);
            let presets: Vec<StockPresetData> = info
                .presets
                .iter()
                .map(|preset| StockPresetData {
                    name: preset.name.to_owned(),
                    values: stock::normalise_values(info, preset.values),
                })
                .collect();
            let mut w = StockEditorWindow {
                open: true,
                plugin_id: info.id.to_owned(),
                plugin: Some(plugin),
                location: "Test · Slot 1".to_owned(),
                values: values.clone(),
                presets,
                ab_values: [Some(values), None],
                ..StockEditorWindow::default()
            };
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(560.0, 800.0)));
            raw.time = Some(0.0);
            let mut output = ctx.run_ui(raw, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| stock_editor_ui(ui, &mut w));
                    });
            });
            let mut overflow = None;
            for clipped in &output.shapes {
                let rect = clipped.shape.visual_bounding_rect();
                if rect.right().is_finite() && rect.right() > 560.5 {
                    overflow.get_or_insert((info.id, rect));
                }
            }
            output.textures_delta.clear();
            assert!(
                overflow.is_none(),
                "editor overflows horizontally: {overflow:?}"
            );
        }
    }
}
