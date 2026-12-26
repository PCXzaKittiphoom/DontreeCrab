//! DCAMP guitar amp head and cabinet faceplates.

use super::vintage::*;
use super::*;

fn amp_theme(info: &StockPluginInfo) -> HwTheme {
    let (plate, accent) = match info.id {
        "dcamp-tweed" => (
            Color32::from_rgb(96, 72, 40),
            Color32::from_rgb(238, 196, 120),
        ),
        "dcamp-blackface" => (
            Color32::from_rgb(30, 30, 32),
            Color32::from_rgb(160, 220, 255),
        ),
        "dcamp-chime" => (
            Color32::from_rgb(58, 28, 26),
            Color32::from_rgb(238, 170, 120),
        ),
        "dcamp-plexi" => (
            Color32::from_rgb(28, 24, 22),
            Color32::from_rgb(238, 196, 96),
        ),
        "dcamp-jcm" => (
            Color32::from_rgb(24, 24, 24),
            Color32::from_rgb(228, 184, 84),
        ),
        "dcamp-modern" => (
            Color32::from_rgb(26, 26, 30),
            Color32::from_rgb(240, 110, 96),
        ),
        "dcamp-bass" => (
            Color32::from_rgb(28, 30, 34),
            Color32::from_rgb(160, 200, 220),
        ),
        "dcamp-dumble" => (
            Color32::from_rgb(58, 42, 28),
            Color32::from_rgb(238, 196, 126),
        ),
        "dcamp-orange" => (
            Color32::from_rgb(24, 24, 24),
            Color32::from_rgb(255, 136, 64),
        ),
        "dcamp-mark" => (
            Color32::from_rgb(22, 24, 30),
            Color32::from_rgb(126, 196, 255),
        ),
        "dcamp-hiwatt" => (
            Color32::from_rgb(30, 34, 36),
            Color32::from_rgb(176, 232, 214),
        ),
        "dcamp-supro" => (
            Color32::from_rgb(44, 38, 48),
            Color32::from_rgb(244, 196, 150),
        ),
        "dcamp-bassman" => (
            Color32::from_rgb(86, 66, 38),
            Color32::from_rgb(238, 210, 150),
        ),
        "dcamp-cab-tweed-112" => (
            Color32::from_rgb(88, 62, 32),
            Color32::from_rgb(236, 200, 128),
        ),
        "dcamp-cab-blackface-112" => (
            Color32::from_rgb(30, 30, 32),
            Color32::from_rgb(190, 214, 236),
        ),
        "dcamp-cab-british-212" => (
            Color32::from_rgb(44, 34, 28),
            Color32::from_rgb(226, 160, 96),
        ),
        "dcamp-cab-greenback-412" => (
            Color32::from_rgb(34, 42, 34),
            Color32::from_rgb(170, 214, 150),
        ),
        "dcamp-cab-v30-412" => (
            Color32::from_rgb(26, 26, 30),
            Color32::from_rgb(240, 120, 96),
        ),
        "dcamp-cab-1x8" => (
            Color32::from_rgb(74, 58, 40),
            Color32::from_rgb(236, 206, 148),
        ),
        "dcamp-cab-1x10" => (
            Color32::from_rgb(66, 54, 40),
            Color32::from_rgb(232, 200, 140),
        ),
        "dcamp-cab-1x15-bass" => (
            Color32::from_rgb(28, 34, 40),
            Color32::from_rgb(150, 200, 226),
        ),
        "dcamp-cab-2x10-bass" => (
            Color32::from_rgb(26, 32, 38),
            Color32::from_rgb(160, 206, 230),
        ),
        "dcamp-cab-2x12-open" => (
            Color32::from_rgb(48, 38, 30),
            Color32::from_rgb(230, 172, 108),
        ),
        "dcamp-cab-4x12-alnico" => (
            Color32::from_rgb(40, 36, 32),
            Color32::from_rgb(228, 190, 130),
        ),
        _ => (
            Color32::from_rgb(28, 36, 46),
            Color32::from_rgb(150, 190, 230),
        ),
    };
    HwTheme {
        plate,
        plate_dark: dim(plate, 0.55),
        text: Color32::from_rgb(244, 240, 228),
        muted: Color32::from_rgb(206, 202, 188),
        accent,
        bezel: Color32::from_rgb(146, 138, 118),
    }
}

fn amp_panel_color(id: &str) -> Color32 {
    match id {
        "dcamp-tweed" => Color32::from_rgb(154, 124, 64),
        "dcamp-blackface" => Color32::from_rgb(60, 64, 72),
        "dcamp-chime" => Color32::from_rgb(82, 40, 36),
        "dcamp-plexi" => Color32::from_rgb(148, 120, 54),
        "dcamp-jcm" => Color32::from_rgb(40, 40, 42),
        "dcamp-modern" => Color32::from_rgb(44, 46, 52),
        "dcamp-dumble" => Color32::from_rgb(122, 92, 54),
        "dcamp-orange" => Color32::from_rgb(30, 30, 32),
        "dcamp-mark" => Color32::from_rgb(34, 38, 46),
        "dcamp-hiwatt" => Color32::from_rgb(46, 52, 54),
        "dcamp-supro" => Color32::from_rgb(62, 48, 62),
        "dcamp-bassman" => Color32::from_rgb(142, 112, 62),
        _ => Color32::from_rgb(38, 48, 58),
    }
}

fn cab_cloth_color(id: &str) -> Color32 {
    match id {
        "dcamp-cab-tweed-112" => Color32::from_rgb(198, 170, 112),
        "dcamp-cab-blackface-112" => Color32::from_rgb(70, 74, 80),
        "dcamp-cab-british-212" => Color32::from_rgb(58, 48, 40),
        "dcamp-cab-greenback-412" => Color32::from_rgb(48, 58, 48),
        "dcamp-cab-v30-412" => Color32::from_rgb(42, 42, 46),
        "dcamp-cab-1x8" => Color32::from_rgb(178, 152, 104),
        "dcamp-cab-1x10" => Color32::from_rgb(164, 142, 100),
        "dcamp-cab-1x15-bass" => Color32::from_rgb(44, 50, 58),
        "dcamp-cab-2x10-bass" => Color32::from_rgb(42, 48, 54),
        "dcamp-cab-2x12-open" => Color32::from_rgb(62, 50, 40),
        "dcamp-cab-4x12-alnico" => Color32::from_rgb(56, 50, 44),
        _ => Color32::from_rgb(42, 48, 56),
    }
}

fn amp_selector(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    index: usize,
    theme: HwTheme,
) {
    let param = &info.params[index];
    let count = param.options.len().max(1);
    hw_label(
        painter,
        c,
        x + width * 0.5,
        y - 12.0,
        Align2::CENTER_CENTER,
        &tr(param.name),
        4.8,
        theme.muted,
    );
    let gap = 4.0f32;
    let bw = (width - gap * (count.saturating_sub(1)) as f32) / count as f32;
    let current = w
        .values
        .get(index)
        .copied()
        .unwrap_or(param.default)
        .round()
        .clamp(0.0, (count - 1) as f32) as usize;
    for option in 0..count {
        let rx = x + option as f32 * (bw + gap);
        let rect = c.rect(rx, y, bw, 22.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("amp_sel", info.id, index, option)),
            egui::Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let active = current == option;
        painter.rect_filled(
            rect,
            c.s(2.0),
            if active {
                theme.accent
            } else {
                Color32::from_rgb(26, 26, 28)
            },
        );
        painter.rect_stroke(
            rect,
            c.s(2.0),
            Stroke::new(c.stroke(1.0), if active { theme.text } else { theme.bezel }),
            egui::StrokeKind::Inside,
        );
        let label = tr(param.options[option]);
        hw_label(
            painter,
            c,
            rx + bw * 0.5,
            y + 11.0,
            Align2::CENTER_CENTER,
            &label,
            4.6,
            if active {
                Color32::from_rgb(24, 20, 14)
            } else {
                theme.text
            },
        );
        if response.clicked() {
            hw_apply_value(w, info, index, option as f32);
        }
        if response.hovered() {
            response.on_hover_text(format!("{}: {}", tr(param.name), label));
        }
    }
}

pub(super) fn stock_amp_editor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let theme = amp_theme(info);
    hw_nameplate(ui, w, info, theme, width);
    ui.add_space(5.0);
    vintage_preset_strip(ui, w, info, theme, width);
    ui.add_space(5.0);
    let (vu_l, vu_r) = hw_update_vu(ui, w);
    dkamp_amp_ui(ui, w, info, width, vu_l, vu_r);
    ui.add_space(5.0);
}

fn dkamp_amp_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 300.0);
    let theme = amp_theme(info);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        300.0,
        theme.plate,
        false,
        60,
        6,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        300.0,
        8.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(14, 12, 10), 2.0)),
    );
    for (x, y) in [
        (16.0f32, 16.0f32),
        (504.0, 16.0),
        (16.0, 284.0),
        (504.0, 284.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            2.6,
            Color32::from_rgb(186, 190, 194),
            Color32::from_rgb(48, 50, 54),
            0.7,
        );
    }
    let panel = amp_panel_color(info.id);
    hw_brushed(&painter, c, 18.0, 30.0, 484.0, 162.0, panel, true, 34, 10);
    hw_box(
        &painter,
        c,
        18.0,
        30.0,
        484.0,
        162.0,
        3.0,
        Color32::TRANSPARENT,
        Some((dim(panel, 0.4), 1.4)),
    );
    hw_line(
        &painter,
        c,
        20.0,
        31.5,
        500.0,
        31.5,
        1.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 40),
    );
    hw_label(
        &painter,
        c,
        34.0,
        48.0,
        Align2::LEFT_CENTER,
        info.name,
        7.6,
        theme.text,
    );
    hw_label(
        &painter,
        c,
        486.0,
        48.0,
        Align2::RIGHT_CENTER,
        match info.id {
            "dcamp-bass" => "DCAMP · BASS HEAD",
            "dcamp-bassman" => "DCAMP · BASSMAN",
            "dcamp-dumble" => "DCAMP · BOUTIQUE",
            "dcamp-orange" => "DCAMP · ORANGE",
            "dcamp-mark" => "DCAMP · MARK",
            "dcamp-hiwatt" => "DCAMP · HIWATT",
            "dcamp-supro" => "DCAMP · SUPRO",
            _ => "DCAMP · AMP HEAD",
        },
        4.8,
        theme.accent,
    );
    hw_line(
        &painter,
        c,
        28.0,
        60.0,
        492.0,
        60.0,
        1.0,
        dim(theme.accent, 0.75),
    );
    let tick = Color32::from_rgb(238, 230, 208);
    let label = Color32::from_rgb(250, 244, 226);
    let pointer = Color32::from_rgb(252, 248, 236);
    let knobs = [
        (0usize, 60.0f32, "Gain"),
        (1, 140.0, "Bass"),
        (2, 220.0, "Mid"),
        (3, 300.0, "Treble"),
        (4, 380.0, "Presence"),
        (5, 460.0, "Master"),
    ];
    for (index, x, name) in knobs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(146.0),
                label_size: 5.4,
                value_color: theme.accent,
                ..KnobOpts::new(
                    index,
                    x,
                    112.0,
                    20.0,
                    26.0,
                    KnobKind::BlackBakelite,
                    tick,
                    label,
                    pointer,
                )
            },
        );
    }

    let power_on = w.values.get(7).copied().unwrap_or(1.0).round() >= 0.5;
    let jewel = c.p(70.0, 232.0);
    painter.circle_filled(jewel, c.s(12.0), Color32::from_rgb(24, 24, 26));
    painter.circle_stroke(
        jewel,
        c.s(12.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(156, 150, 132)),
    );
    if power_on {
        let pulse = (0.6 + 0.4 * (vu_l.max(vu_r) * 2.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        painter.circle_filled(
            jewel,
            c.s(18.0),
            Color32::from_rgba_unmultiplied(255, 96, 48, (42.0 * pulse) as u8),
        );
        painter.circle_filled(jewel, c.s(7.0), Color32::from_rgb(255, 88, 48));
        painter.circle_filled(
            jewel + egui::vec2(-c.s(2.2), -c.s(2.4)),
            c.s(2.2),
            Color32::from_rgb(255, 220, 190),
        );
    } else {
        painter.circle_filled(jewel, c.s(7.0), Color32::from_rgb(92, 44, 36));
    }
    hw_label(
        &painter,
        c,
        70.0,
        258.0,
        Align2::CENTER_CENTER,
        "PILOT",
        4.2,
        theme.muted,
    );
    amp_selector(ui, w, info, c, &painter, 206.0, 224.0, 108.0, 6, theme);
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        &painter,
        452.0,
        232.0,
        7,
        "ON",
        "OFF",
        4.4,
        theme.accent,
        Color32::from_rgb(168, 162, 150),
        Color32::from_rgb(120, 118, 112),
        Color32::from_rgb(238, 236, 228),
    );
    hw_label(
        &painter,
        c,
        452.0,
        268.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.2,
        theme.muted,
    );
}

pub(super) fn stock_cab_editor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let theme = amp_theme(info);
    hw_nameplate(ui, w, info, theme, width);
    ui.add_space(5.0);
    vintage_preset_strip(ui, w, info, theme, width);
    ui.add_space(5.0);
    dkamp_cab_ui(ui, w, info, width);
    ui.add_space(5.0);
}

fn dkamp_cab_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 400.0);
    let theme = amp_theme(info);
    hw_brushed(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        400.0,
        theme.plate,
        false,
        55,
        6,
    );
    hw_box(
        &painter,
        c,
        0.0,
        0.0,
        520.0,
        400.0,
        8.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(14, 12, 10), 2.0)),
    );
    for (x, y) in [
        (16.0f32, 16.0f32),
        (504.0, 16.0),
        (16.0, 384.0),
        (504.0, 384.0),
    ] {
        hw_screw(
            &painter,
            c,
            x,
            y,
            2.6,
            Color32::from_rgb(186, 190, 194),
            Color32::from_rgb(48, 50, 54),
            0.7,
        );
    }
    let cloth = cab_cloth_color(info.id);
    hw_box(
        &painter,
        c,
        22.0,
        24.0,
        476.0,
        212.0,
        4.0,
        cloth,
        Some((dim(cloth, 0.35), 1.4)),
    );
    let speaker = |cx: f32, cy: f32, r: f32| {
        let center = c.p(cx, cy);
        painter.circle_filled(center, c.s(r), dim(cloth, 0.55));
        painter.circle_stroke(center, c.s(r), Stroke::new(c.stroke(1.2), dim(cloth, 0.32)));
        painter.circle_filled(center, c.s(r * 0.72), dim(cloth, 0.48));
        painter.circle_stroke(
            center,
            c.s(r * 0.72),
            Stroke::new(c.stroke(1.0), dim(cloth, 0.36)),
        );
        painter.circle_filled(center, c.s(r * 0.28), dim(cloth, 0.74));
        painter.circle_stroke(
            center,
            c.s(r * 0.28),
            Stroke::new(c.stroke(1.0), dim(cloth, 0.38)),
        );
        painter.circle_filled(
            center + egui::vec2(-c.s(r * 0.08), -c.s(r * 0.09)),
            c.s(r * 0.10),
            dim(cloth, 0.9),
        );
    };
    match info.id {
        "dcamp-cab-tweed-112" | "dcamp-cab-blackface-112" => speaker(260.0, 130.0, 82.0),
        "dcamp-cab-british-212" | "dcamp-cab-2x12-open" => {
            speaker(162.0, 130.0, 64.0);
            speaker(358.0, 130.0, 64.0);
        }
        "dcamp-cab-greenback-412" | "dcamp-cab-v30-412" | "dcamp-cab-4x12-alnico" => {
            for (sx, sy) in [(166.0, 98.0), (354.0, 98.0), (166.0, 166.0), (354.0, 166.0)] {
                speaker(sx, sy, 50.0);
            }
        }
        "dcamp-cab-1x8" => speaker(260.0, 130.0, 62.0),
        "dcamp-cab-1x10" => speaker(260.0, 130.0, 70.0),
        "dcamp-cab-1x15-bass" => speaker(260.0, 130.0, 88.0),
        "dcamp-cab-2x10-bass" => {
            speaker(198.0, 130.0, 54.0);
            speaker(322.0, 130.0, 54.0);
        }
        _ => {
            for sx in [128.0f32, 216.0, 304.0, 392.0] {
                speaker(sx, 130.0, 36.0);
            }
        }
    }
    for i in 0..80 {
        let x = 22.0 + i as f32 * 6.0;
        hw_line(
            &painter,
            c,
            x,
            24.0,
            x,
            236.0,
            0.8,
            if i % 2 == 0 {
                Color32::from_rgba_unmultiplied(0, 0, 0, 32)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            },
        );
    }
    for i in 0..36 {
        let y = 24.0 + i as f32 * 6.0;
        hw_line(
            &painter,
            c,
            22.0,
            y,
            498.0,
            y,
            0.8,
            if i % 2 == 0 {
                Color32::from_rgba_unmultiplied(0, 0, 0, 30)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 12)
            },
        );
    }
    hw_box(
        &painter,
        c,
        206.0,
        34.0,
        108.0,
        22.0,
        3.0,
        Color32::from_rgb(20, 20, 22),
        Some((theme.accent, 0.9)),
    );
    hw_label(
        &painter,
        c,
        260.0,
        45.0,
        Align2::CENTER_CENTER,
        "DCAMP",
        7.0,
        theme.accent,
    );

    hw_brushed(
        &painter,
        c,
        22.0,
        244.0,
        476.0,
        144.0,
        Color32::from_rgb(34, 34, 36),
        true,
        24,
        8,
    );
    hw_box(
        &painter,
        c,
        22.0,
        244.0,
        476.0,
        144.0,
        3.0,
        Color32::TRANSPARENT,
        Some((dim(theme.bezel, 0.7), 1.3)),
    );
    hw_label(
        &painter,
        c,
        36.0,
        258.0,
        Align2::LEFT_CENTER,
        info.name,
        6.4,
        theme.text,
    );
    hw_label(
        &painter,
        c,
        436.0,
        258.0,
        Align2::RIGHT_CENTER,
        "DCAMP · CABINET",
        4.4,
        theme.muted,
    );
    hw_label(
        &painter,
        c,
        113.0,
        274.0,
        Align2::CENTER_CENTER,
        &tr("Mic"),
        4.2,
        theme.muted,
    );
    hw_stepper(
        ui, w, info, c, &painter, 36.0, 281.0, 154.0, 23.0, 0, theme, 4.6,
    );
    hw_label(
        &painter,
        c,
        276.0,
        274.0,
        Align2::CENTER_CENTER,
        &tr("IR Mode"),
        4.2,
        theme.muted,
    );
    hw_stepper(
        ui, w, info, c, &painter, 202.0, 281.0, 148.0, 23.0, 6, theme, 4.4,
    );
    hw_ir_load_button(
        ui, w, info, c, &painter, 362.0, 281.0, 124.0, 23.0, theme, 4.4,
    );
    let ir_name = w
        .plugin
        .as_ref()
        .map_or_else(String::new, |plugin| plugin.ir_name());
    let status = if let Some((message, _)) = &w.message {
        message.clone()
    } else if ir_name.is_empty() {
        tr("No external IR loaded").to_owned()
    } else {
        format!("IR: {ir_name}")
    };
    let status: String = status.chars().take(72).collect();
    hw_label(
        &painter,
        c,
        36.0,
        318.0,
        Align2::LEFT_CENTER,
        &status,
        4.2,
        if ir_name.is_empty() {
            theme.muted
        } else {
            theme.accent
        },
    );

    let tick = Color32::from_rgb(236, 230, 212);
    let label = Color32::from_rgb(248, 244, 230);
    let pointer = Color32::from_rgb(252, 248, 236);
    let knobs = [
        (1usize, 78.0f32, "Position"),
        (2, 178.0, "Distance"),
        (3, 278.0, "Room"),
        (4, 378.0, "Level"),
    ];
    for (index, x, name) in knobs {
        hw_knob_widget(
            ui,
            w,
            info,
            c,
            &painter,
            &KnobOpts {
                tick_count: 10,
                label: Some(name),
                label_y: Some(375.0),
                label_size: 4.8,
                value_color: theme.accent,
                ..KnobOpts::new(
                    index,
                    x,
                    344.0,
                    16.0,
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
        468.0,
        344.0,
        5,
        "ON",
        "OFF",
        4.2,
        theme.accent,
        Color32::from_rgb(168, 162, 150),
        Color32::from_rgb(120, 118, 112),
        Color32::from_rgb(238, 236, 228),
    );
    hw_label(
        &painter,
        c,
        468.0,
        378.0,
        Align2::CENTER_CENTER,
        "POWER",
        4.2,
        theme.muted,
    );
}
