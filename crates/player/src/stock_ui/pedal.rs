//! DCGP guitar pedal stompbox faceplates.

use super::vintage::*;
use super::*;

fn pedal_theme(info: &StockPluginInfo) -> HwTheme {
    let (plate, accent) = match info.id {
        "dcgp-overdrive" => (
            Color32::from_rgb(36, 94, 56),
            Color32::from_rgb(128, 232, 150),
        ),
        "dcgp-distortion" => (
            Color32::from_rgb(44, 37, 34),
            Color32::from_rgb(255, 152, 74),
        ),
        "dcgp-fuzz" => (
            Color32::from_rgb(60, 38, 82),
            Color32::from_rgb(226, 154, 255),
        ),
        "dcgp-boost" => (
            Color32::from_rgb(118, 90, 26),
            Color32::from_rgb(255, 218, 108),
        ),
        "dcgp-compressor" => (
            Color32::from_rgb(32, 70, 100),
            Color32::from_rgb(116, 208, 255),
        ),
        "dcgp-chorus" => (
            Color32::from_rgb(28, 86, 96),
            Color32::from_rgb(112, 226, 238),
        ),
        "dcgp-flanger" => (
            Color32::from_rgb(40, 52, 110),
            Color32::from_rgb(142, 168, 255),
        ),
        "dcgp-phaser" => (
            Color32::from_rgb(112, 62, 24),
            Color32::from_rgb(255, 176, 92),
        ),
        "dcgp-tremolo" => (
            Color32::from_rgb(92, 36, 34),
            Color32::from_rgb(255, 124, 104),
        ),
        "dcgp-univibe" => (
            Color32::from_rgb(54, 40, 108),
            Color32::from_rgb(190, 160, 255),
        ),
        "dcgp-autowah" => (
            Color32::from_rgb(62, 74, 28),
            Color32::from_rgb(200, 226, 104),
        ),
        "dcgp-analog-delay" => (
            Color32::from_rgb(34, 74, 66),
            Color32::from_rgb(124, 224, 196),
        ),
        "dcgp-digital-delay" => (
            Color32::from_rgb(28, 58, 104),
            Color32::from_rgb(124, 190, 255),
        ),
        "dcgp-spring-reverb" => (
            Color32::from_rgb(24, 86, 88),
            Color32::from_rgb(112, 232, 224),
        ),
        "dcgp-plate-reverb" => (
            Color32::from_rgb(76, 82, 92),
            Color32::from_rgb(210, 224, 240),
        ),
        "dcgp-octave" => (
            Color32::from_rgb(98, 54, 36),
            Color32::from_rgb(255, 176, 110),
        ),
        "dcgp-graphic-eq" => (
            Color32::from_rgb(42, 46, 44),
            Color32::from_rgb(152, 232, 152),
        ),
        "dcgp-synth" => (
            Color32::from_rgb(26, 62, 74),
            Color32::from_rgb(110, 224, 244),
        ),
        "dcgp-harmonizer" => (
            Color32::from_rgb(44, 42, 104),
            Color32::from_rgb(164, 160, 255),
        ),
        "dcgp-ringmod" => (
            Color32::from_rgb(86, 30, 74),
            Color32::from_rgb(255, 132, 220),
        ),
        "dcgp-bitcrusher" => (
            Color32::from_rgb(46, 54, 42),
            Color32::from_rgb(160, 244, 132),
        ),
        "dcgp-formant" => (
            Color32::from_rgb(92, 50, 26),
            Color32::from_rgb(255, 170, 96),
        ),
        "dcgp-freeze" => (
            Color32::from_rgb(30, 62, 92),
            Color32::from_rgb(156, 220, 255),
        ),
        "dcgp-tuner" => (
            Color32::from_rgb(34, 42, 46),
            Color32::from_rgb(120, 236, 180),
        ),
        "dcgp-buffer" => (
            Color32::from_rgb(54, 62, 70),
            Color32::from_rgb(190, 206, 220),
        ),
        "dcgp-volume" => (
            Color32::from_rgb(40, 40, 44),
            Color32::from_rgb(230, 220, 190),
        ),
        "dcgp-acoustic" => (
            Color32::from_rgb(104, 72, 38),
            Color32::from_rgb(255, 206, 140),
        ),
        "dcgp-bass-driver" => (
            Color32::from_rgb(24, 64, 78),
            Color32::from_rgb(104, 220, 210),
        ),
        "dcgp-bass-preamp" => (
            Color32::from_rgb(44, 48, 96),
            Color32::from_rgb(140, 180, 255),
        ),
        "dcgp-tweed-box" => (
            Color32::from_rgb(128, 92, 38),
            Color32::from_rgb(255, 212, 130),
        ),
        "dcgp-british-box" => (
            Color32::from_rgb(52, 40, 32),
            Color32::from_rgb(255, 160, 86),
        ),
        "dcgp-clean-box" => (
            Color32::from_rgb(50, 86, 112),
            Color32::from_rgb(156, 224, 255),
        ),
        "dcgp-lead-box" => (
            Color32::from_rgb(84, 32, 32),
            Color32::from_rgb(255, 120, 96),
        ),
        "dcgp-modern-box" => (
            Color32::from_rgb(40, 34, 52),
            Color32::from_rgb(196, 140, 255),
        ),
        "dcgp-cab-sim" => (
            Color32::from_rgb(48, 50, 54),
            Color32::from_rgb(232, 190, 112),
        ),
        "dcgp-looper" => (
            Color32::from_rgb(40, 62, 92),
            Color32::from_rgb(126, 206, 255),
        ),
        _ => (
            Color32::from_rgb(54, 58, 64),
            Color32::from_rgb(255, 122, 86),
        ),
    };
    HwTheme {
        plate,
        plate_dark: dim(plate, 0.62),
        text: Color32::from_rgb(246, 248, 244),
        muted: Color32::from_rgb(208, 216, 222),
        accent,
        bezel: Color32::from_rgb(166, 172, 178),
    }
}

fn pedal_model(id: &str) -> &'static str {
    match id {
        "dcgp-overdrive" => "OVERDRIVE",
        "dcgp-distortion" => "DISTORTION",
        "dcgp-fuzz" => "FUZZ",
        "dcgp-boost" => "BOOST",
        "dcgp-compressor" => "COMPRESSOR",
        "dcgp-chorus" => "CHORUS",
        "dcgp-flanger" => "FLANGER",
        "dcgp-phaser" => "PHASER",
        "dcgp-tremolo" => "TREMOLO",
        "dcgp-univibe" => "UNI-VIBE",
        "dcgp-autowah" => "AUTO-WAH",
        "dcgp-analog-delay" => "ANALOG DELAY",
        "dcgp-digital-delay" => "DIGITAL DELAY",
        "dcgp-spring-reverb" => "SPRING REVERB",
        "dcgp-plate-reverb" => "PLATE REVERB",
        "dcgp-octave" => "OCTAVE",
        "dcgp-graphic-eq" => "GRAPHIC EQ",
        "dcgp-synth" => "SYNTH",
        "dcgp-harmonizer" => "HARMONIZER",
        "dcgp-ringmod" => "RINGMOD",
        "dcgp-bitcrusher" => "BITCRUSHER",
        "dcgp-formant" => "FORMANT",
        "dcgp-freeze" => "FREEZE",
        "dcgp-tuner" => "TUNER",
        "dcgp-buffer" => "BUFFER",
        "dcgp-volume" => "VOLUME",
        "dcgp-acoustic" => "ACOUSTIC SIM",
        "dcgp-bass-driver" => "BASS DRIVER",
        "dcgp-bass-preamp" => "BASS PREAMP",
        "dcgp-tweed-box" => "TWEED BOX",
        "dcgp-british-box" => "BRITISH BOX",
        "dcgp-clean-box" => "CLEAN BOX",
        "dcgp-lead-box" => "LEAD BOX",
        "dcgp-modern-box" => "MODERN BOX",
        "dcgp-cab-sim" => "CAB SIM",
        "dcgp-looper" => "LOOPER",
        _ => "NOISE GATE",
    }
}

fn pedal_knob(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    index: usize,
    x: f32,
    y: f32,
    radius: f32,
    scale_radius: f32,
    label: &str,
    theme: HwTheme,
) {
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        painter,
        &KnobOpts {
            tick_count: 10,
            label: Some(label),
            label_y: Some(y + scale_radius + 8.0),
            label_size: 5.4,
            value_color: theme.accent,
            ..KnobOpts::new(
                index,
                x,
                y,
                radius,
                scale_radius,
                KnobKind::BlackBakelite,
                Color32::from_rgb(238, 234, 222),
                Color32::from_rgb(250, 246, 236),
                Color32::from_rgb(252, 248, 238),
            )
        },
    );
}

fn pedal_selector(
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
        x,
        y - 13.0,
        Align2::LEFT_CENTER,
        &tr(param.name),
        5.0,
        theme.muted,
    );
    let gap = 3.0f32;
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
            ui.scope_id().with(("pedal_sel", info.id, index, option)),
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
                Color32::from_rgb(24, 25, 28)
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
            4.8,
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

fn pedal_shell(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    theme: HwTheme,
    power_index: usize,
    vu_l: f32,
    vu_r: f32,
) {
    let height = 500.0f32;
    // Wooden floor / pedalboard background.
    hw_box(
        painter,
        c,
        0.0,
        0.0,
        520.0,
        height,
        0.0,
        Color32::from_rgb(74, 50, 30),
        None,
    );
    for plank in 0..10 {
        let x = plank as f32 * 52.0;
        let shade = 0.82 + hw_hash(plank as u32 + 11) * 0.28;
        let col = Color32::from_rgb(
            (94.0 * shade) as u8,
            (64.0 * shade) as u8,
            (37.0 * shade) as u8,
        );
        hw_box(painter, c, x, 0.0, 52.0, height, 0.0, col, None);
        hw_line(
            painter,
            c,
            x,
            0.0,
            x,
            height,
            1.4,
            Color32::from_rgb(40, 25, 14),
        );
        for grain in 0..7 {
            let gy = hw_hash(plank as u32 * 17 + grain as u32 + 50) * height;
            let gx = x + 6.0 + hw_hash(plank as u32 * 31 + grain as u32) * 34.0;
            let len = 8.0 + hw_hash(plank as u32 * 7 + grain as u32 + 100) * 22.0;
            hw_line(
                painter,
                c,
                gx,
                gy,
                (gx + len).min(x + 50.0),
                gy + hw_hash(grain as u32 + plank as u32) * 2.0,
                0.8,
                Color32::from_rgba_unmultiplied(28, 16, 8, 48),
            );
        }
    }
    hw_box(
        painter,
        c,
        0.0,
        0.0,
        520.0,
        height,
        0.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(34, 20, 10), 2.0)),
    );
    hw_line(
        painter,
        c,
        0.0,
        2.0,
        520.0,
        2.0,
        1.0,
        Color32::from_rgba_unmultiplied(255, 220, 170, 26),
    );

    // Pedal enclosure: tall narrow stompbox.
    hw_box(
        painter,
        c,
        143.0,
        21.0,
        240.0,
        464.0,
        14.0,
        Color32::from_rgba_unmultiplied(0, 0, 0, 95),
        None,
    );
    hw_box(
        painter,
        c,
        140.0,
        18.0,
        240.0,
        464.0,
        14.0,
        theme.plate,
        Some((dim(theme.plate, 0.35), 2.0)),
    );
    hw_box(
        painter,
        c,
        145.0,
        23.0,
        230.0,
        454.0,
        11.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgba_unmultiplied(255, 255, 255, 26), 1.0)),
    );
    for line in 0..14 {
        let x = 151.0 + line as f32 * 17.0;
        hw_line(
            painter,
            c,
            x,
            25.0,
            x,
            475.0,
            0.8,
            Color32::from_rgba_unmultiplied(255, 255, 255, 8),
        );
    }
    for (x, y) in [
        (154.0f32, 32.0f32),
        (366.0, 32.0),
        (154.0, 468.0),
        (366.0, 468.0),
    ] {
        hw_screw(
            painter,
            c,
            x,
            y,
            2.2,
            Color32::from_rgb(190, 194, 198),
            Color32::from_rgb(48, 50, 54),
            0.7,
        );
    }
    hw_label(
        painter,
        c,
        260.0,
        48.0,
        Align2::CENTER_CENTER,
        pedal_model(info.id),
        8.2,
        theme.text,
    );
    hw_label(
        painter,
        c,
        260.0,
        63.0,
        Align2::CENTER_CENTER,
        "DCGP · GUITAR PEDAL",
        4.4,
        theme.muted,
    );
    hw_line(
        painter,
        c,
        158.0,
        75.0,
        362.0,
        75.0,
        1.0,
        dim(theme.accent, 0.8),
    );

    let power_param = &info.params[power_index];
    let power_on = w
        .values
        .get(power_index)
        .copied()
        .unwrap_or(power_param.default)
        .round()
        >= 0.5;
    let led_center = c.p(260.0, 94.0);
    painter.circle_filled(led_center, c.s(11.0), Color32::from_rgb(24, 24, 26));
    painter.circle_stroke(
        led_center,
        c.s(11.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(150, 154, 160)),
    );
    if power_on {
        let pulse = (0.55 + 0.45 * (vu_l.max(vu_r) * 2.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        painter.circle_filled(
            led_center,
            c.s(17.0),
            Color32::from_rgba_unmultiplied(255, 80, 48, (38.0 * pulse) as u8),
        );
        painter.circle_filled(led_center, c.s(6.5), Color32::from_rgb(255, 76, 52));
        painter.circle_filled(
            led_center + egui::vec2(-c.s(2.0), -c.s(2.2)),
            c.s(2.0),
            Color32::from_rgb(255, 214, 190),
        );
    } else {
        painter.circle_filled(led_center, c.s(6.5), Color32::from_rgb(96, 44, 38));
    }

    // Footswitch toggles power.
    let switch_center = c.p(260.0, 404.0);
    let switch_rect = c.rect(228.0, 372.0, 64.0, 64.0);
    let response = ui.interact(
        switch_rect,
        ui.scope_id().with(("pedal_fs", info.id)),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        hw_apply_value(w, info, power_index, if power_on { 0.0 } else { 1.0 });
    }
    if response.hovered() {
        let option = power_param
            .options
            .get(if power_on { 1 } else { 0 })
            .copied()
            .unwrap_or("");
        response.on_hover_text(format!("{}: {}", tr(power_param.name), tr(option)));
    }
    painter.circle_filled(
        switch_center + egui::vec2(c.s(0.8), c.s(1.6)),
        c.s(30.0),
        Color32::from_rgba_unmultiplied(0, 0, 0, 70),
    );
    painter.circle_filled(switch_center, c.s(28.0), Color32::from_rgb(34, 34, 36));
    painter.circle_stroke(
        switch_center,
        c.s(28.0),
        Stroke::new(c.stroke(1.2), Color32::from_rgb(166, 170, 174)),
    );
    painter.circle_filled(switch_center, c.s(22.0), Color32::from_rgb(172, 174, 178));
    painter.circle_stroke(
        switch_center,
        c.s(22.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(62, 64, 68)),
    );
    painter.circle_filled(
        switch_center + egui::vec2(-c.s(5.0), -c.s(5.5)),
        c.s(8.0),
        Color32::from_rgba_unmultiplied(255, 255, 255, 34),
    );
    painter.circle_filled(switch_center, c.s(9.0), Color32::from_rgb(124, 126, 130));
    painter.circle_stroke(
        switch_center,
        c.s(9.0),
        Stroke::new(c.stroke(1.0), Color32::from_rgb(44, 46, 50)),
    );
    for index in 0..6 {
        let angle = index as f32 * std::f32::consts::TAU / 6.0 + 0.3;
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.circle_filled(
            switch_center + dir * c.s(25.0),
            c.s(1.8),
            Color32::from_rgb(74, 76, 80),
        );
    }
    hw_label(
        painter,
        c,
        260.0,
        450.0,
        Align2::CENTER_CENTER,
        "BYPASS",
        4.8,
        theme.muted,
    );
    hw_label(
        painter,
        c,
        260.0,
        470.0,
        Align2::CENTER_CENTER,
        "DONTREECRAB  ·  DCGP",
        4.4,
        dim(theme.text, 0.8),
    );
}

pub(super) fn stock_pedal_editor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let theme = pedal_theme(info);
    hw_nameplate(ui, w, info, theme, width);
    ui.add_space(5.0);
    vintage_preset_strip(ui, w, info, theme, width);
    ui.add_space(5.0);
    let (vu_l, vu_r) = hw_update_vu(ui, w);
    match info.id {
        "dcgp-overdrive" => dcgp_overdrive_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-distortion" => dcgp_distortion_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-fuzz" => dcgp_fuzz_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-boost" => dcgp_boost_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-compressor" => dcgp_compressor_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-gate" => dcgp_gate_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-chorus" => dcgp_chorus_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-flanger" => dcgp_flanger_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-phaser" => dcgp_phaser_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-tremolo" => dcgp_tremolo_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-univibe" => dcgp_univibe_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-autowah" => dcgp_autowah_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-analog-delay" => dcgp_analog_delay_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-digital-delay" => dcgp_digital_delay_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-spring-reverb" => dcgp_spring_reverb_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-plate-reverb" => dcgp_plate_reverb_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-octave" => dcgp_octave_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-graphic-eq" => dcgp_graphic_eq_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-synth" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Wave"),
                (1, "Filter"),
                (2, "Resonance"),
                (3, "Mix"),
                (4, "Level"),
            ],
        ),
        "dcgp-harmonizer" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Key"),
                (1, "Scale"),
                (2, "Voice"),
                (3, "Mix"),
                (4, "Level"),
            ],
        ),
        "dcgp-ringmod" => dcgp_four_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            4,
            &[(0, "Frequency"), (1, "Waveform"), (2, "Mix"), (3, "Level")],
        ),
        "dcgp-bitcrusher" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Bits"),
                (1, "Downsample"),
                (2, "Tone"),
                (3, "Mix"),
                (4, "Level"),
            ],
        ),
        "dcgp-formant" => {
            let (_r, c, p) = hw_begin_face(ui, width, 350.0);
            let th = pedal_theme(info);
            pedal_shell(ui, w, info, c, &p, th, 6, vu_l, vu_r);
            dcgp_five_knobs(
                ui,
                w,
                info,
                c,
                &p,
                th,
                &[
                    (1, "Sweep"),
                    (2, "Rate"),
                    (3, "Resonance"),
                    (4, "Mix"),
                    (5, "Level"),
                ],
            );
            pedal_selector(ui, w, info, c, &p, 8.0, 300.0, 124.0, 0, th);
        }
        "dcgp-freeze" => {
            let (_r, c, p) = hw_begin_face(ui, width, 350.0);
            let th = pedal_theme(info);
            pedal_shell(ui, w, info, c, &p, th, 5, vu_l, vu_r);
            dcgp_four_knobs(
                ui,
                w,
                info,
                c,
                &p,
                th,
                &[(1, "Size"), (2, "Tone"), (3, "Mix"), (4, "Level")],
            );
            pedal_selector(ui, w, info, c, &p, 8.0, 300.0, 124.0, 0, th);
        }
        "dcgp-tuner" => dcgp_tuner_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-buffer" => dcgp_four_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            4,
            &[(0, "Level"), (1, "Tone"), (2, "Low Cut"), (3, "Presence")],
        ),
        "dcgp-volume" => dcgp_four_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            4,
            &[(0, "Volume"), (1, "Minimum"), (2, "Tone"), (3, "Curve")],
        ),
        "dcgp-acoustic" => dcgp_four_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            4,
            &[(0, "Body"), (1, "Air"), (2, "Tone"), (3, "Level")],
        ),
        "dcgp-bass-driver" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Drive"),
                (1, "Blend"),
                (2, "Low Boost"),
                (3, "Tone"),
                (4, "Level"),
            ],
        ),
        "dcgp-bass-preamp" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Drive"),
                (1, "Bass"),
                (2, "Mid"),
                (3, "Treble"),
                (4, "Level"),
            ],
        ),
        "dcgp-tweed-box" | "dcgp-british-box" | "dcgp-clean-box" | "dcgp-lead-box"
        | "dcgp-modern-box" => dcgp_five_ui(
            ui,
            w,
            info,
            width,
            vu_l,
            vu_r,
            5,
            &[
                (0, "Drive"),
                (1, "Bass"),
                (2, "Mid"),
                (3, "Treble"),
                (4, "Level"),
            ],
        ),
        "dcgp-cab-sim" => dcgp_cab_sim_ui(ui, w, info, width, vu_l, vu_r),
        "dcgp-looper" => dcgp_looper_ui(ui, w, info, width, vu_l, vu_r),
        _ => {}
    }
    ui.add_space(5.0);
}

fn dcgp_four_knobs(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    theme: HwTheme,
    knobs: &[(usize, &str)],
) {
    let centers = [
        (210.0f32, 162.0f32),
        (310.0, 162.0),
        (210.0, 258.0),
        (310.0, 258.0),
    ];
    for (slot, (index, label)) in knobs.iter().enumerate() {
        let (x, y) = centers[slot];
        pedal_knob(
            ui, w, info, c, painter, *index, x, y, 18.0, 23.0, label, theme,
        );
    }
}

fn dcgp_five_knobs(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    theme: HwTheme,
    knobs: &[(usize, &str)],
) {
    let centers = [
        (180.0f32, 154.0f32),
        (260.0, 154.0),
        (340.0, 154.0),
        (220.0, 248.0),
        (300.0, 248.0),
    ];
    for (slot, (index, label)) in knobs.iter().enumerate() {
        let (x, y) = centers[slot];
        pedal_knob(
            ui, w, info, c, painter, *index, x, y, 16.0, 20.5, label, theme,
        );
    }
}

fn dcgp_overdrive_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Input"), (1, "Drive"), (2, "Tone"), (3, "Level")],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 4, theme);
}

fn dcgp_distortion_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Input"), (1, "Distortion"), (2, "Filter"), (3, "Level")],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 4, theme);
}

fn dcgp_fuzz_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Input"), (1, "Sustain"), (2, "Tone"), (3, "Level")],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 4, theme);
}

fn dcgp_boost_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Input"), (1, "Boost"), (2, "Tone"), (4, "Output")],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 3, theme);
}

fn dcgp_compressor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Input"),
            (1, "Sustain"),
            (2, "Attack"),
            (3, "Level"),
            (4, "Tone"),
        ],
    );
}

fn dcgp_gate_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 4, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Threshold"), (1, "Decay"), (2, "Range"), (3, "Output")],
    );
}

fn dcgp_chorus_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 4, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Rate"), (1, "Depth"), (2, "Mix"), (3, "Level")],
    );
}

fn dcgp_flanger_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Rate"),
            (1, "Depth"),
            (2, "Feedback"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
}

fn dcgp_phaser_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Rate"),
            (1, "Depth"),
            (2, "Feedback"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
}

fn dcgp_tremolo_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 4, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Rate"), (1, "Depth"), (2, "Waveform"), (3, "Level")],
    );
}

fn dcgp_univibe_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Rate"), (1, "Depth"), (2, "Tone"), (4, "Level")],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 3, theme);
}

fn dcgp_autowah_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_four_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Sensitivity"),
            (1, "Resonance"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 2, theme);
}

fn dcgp_analog_delay_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Time"),
            (1, "Feedback"),
            (2, "Mod"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
}

fn dcgp_digital_delay_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 6, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Time"),
            (1, "Feedback"),
            (2, "Tone"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 5, theme);
}

fn dcgp_spring_reverb_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Dwell"),
            (1, "Decay"),
            (2, "Tone"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
}

fn dcgp_plate_reverb_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[
            (0, "Decay"),
            (1, "Tone"),
            (2, "Pre-Delay"),
            (3, "Mix"),
            (4, "Level"),
        ],
    );
}

fn dcgp_octave_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    dcgp_five_knobs(
        ui,
        w,
        info,
        c,
        &painter,
        theme,
        &[(0, "Dry"), (1, "Sub"), (2, "Up"), (3, "Up 2"), (4, "Tone")],
    );
}

fn dcgp_graphic_eq_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 8, vu_l, vu_r);
    let labels = ["100", "200", "400", "800", "1.6k", "3.2k", "6.4k"];
    let centers = [164.0f32, 196.0, 228.0, 260.0, 292.0, 324.0, 356.0];
    hw_line(
        &painter,
        c,
        150.0,
        188.0,
        370.0,
        188.0,
        1.0,
        dim(theme.accent, 0.6),
    );
    for (index, label) in labels.iter().enumerate() {
        hw_vertical_slider(
            ui,
            w,
            info,
            c,
            &painter,
            index,
            centers[index],
            136.0,
            104.0,
            Color32::from_rgb(20, 24, 24),
            theme.accent,
            Color32::from_rgb(24, 20, 14),
            15.0,
            Some(label),
            256.0,
            4.6,
            theme.text,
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
            label: Some("Output"),
            label_y: Some(344.0),
            label_size: 5.2,
            value_color: theme.accent,
            ..KnobOpts::new(
                7,
                260.0,
                314.0,
                17.0,
                22.0,
                KnobKind::BlackBakelite,
                Color32::from_rgb(238, 234, 222),
                Color32::from_rgb(250, 246, 236),
                Color32::from_rgb(252, 248, 238),
            )
        },
    );
}

fn dcgp_four_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
    power: usize,
    knobs: &[(usize, &str)],
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, power, vu_l, vu_r);
    dcgp_four_knobs(ui, w, info, c, &painter, theme, knobs);
}

fn dcgp_five_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
    power: usize,
    knobs: &[(usize, &str)],
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, power, vu_l, vu_r);
    dcgp_five_knobs(ui, w, info, c, &painter, theme, knobs);
}

fn dcgp_tuner_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 2, vu_l, vu_r);
    let (freq, midi, cents) = w
        .plugin
        .as_ref()
        .map_or((0.0, 0.0, 0.0), |plugin| plugin.tuner());
    hw_box(
        &painter,
        c,
        158.0,
        122.0,
        204.0,
        152.0,
        4.0,
        Color32::from_rgb(10, 16, 15),
        Some((dim(theme.accent, 0.85), 1.2)),
    );
    hw_label(
        &painter,
        c,
        260.0,
        134.0,
        Align2::CENTER_CENTER,
        "CHROMATIC TUNER",
        4.6,
        theme.muted,
    );
    if freq > 0.0 {
        let notes = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        let note_index = midi.round() as i32;
        let note = notes[note_index.rem_euclid(12) as usize];
        let octave = note_index.div_euclid(12) - 1;
        hw_label(
            &painter,
            c,
            260.0,
            166.0,
            Align2::CENTER_CENTER,
            &format!("{note}{octave}"),
            20.0,
            theme.accent,
        );
        let in_tune = cents.abs() < 5.0;
        hw_label(
            &painter,
            c,
            260.0,
            196.0,
            Align2::CENTER_CENTER,
            &format!("{cents:+.1} cents · {freq:.1} Hz"),
            5.0,
            if in_tune {
                Color32::from_rgb(120, 236, 150)
            } else {
                theme.text
            },
        );
        let bar_x = 172.0;
        let bar_y = 222.0;
        let bar_w = 176.0;
        hw_box(
            &painter,
            c,
            bar_x,
            bar_y,
            bar_w,
            12.0,
            2.0,
            Color32::from_rgb(18, 26, 24),
            Some((theme.bezel, 0.8)),
        );
        hw_line(
            &painter,
            c,
            bar_x + bar_w * 0.5,
            bar_y + 1.0,
            bar_x + bar_w * 0.5,
            bar_y + 11.0,
            1.2,
            theme.muted,
        );
        let cx = bar_x + bar_w * 0.5 + (cents / 50.0).clamp(-1.0, 1.0) * (bar_w * 0.46);
        hw_line(
            &painter,
            c,
            cx,
            bar_y + 1.0,
            cx,
            bar_y + 11.0,
            2.2,
            if in_tune {
                Color32::from_rgb(120, 236, 150)
            } else {
                theme.accent
            },
        );
    } else {
        hw_label(
            &painter,
            c,
            260.0,
            170.0,
            Align2::CENTER_CENTER,
            "--",
            18.0,
            theme.muted,
        );
        hw_label(
            &painter,
            c,
            260.0,
            202.0,
            Align2::CENTER_CENTER,
            "NO SIGNAL",
            4.8,
            theme.muted,
        );
    }
    pedal_selector(ui, w, info, c, &painter, 8.0, 300.0, 124.0, 0, theme);
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 10,
            label: Some("Reference"),
            label_y: Some(352.0),
            label_size: 5.0,
            value_color: theme.accent,
            ..KnobOpts::new(
                1,
                260.0,
                320.0,
                17.0,
                22.0,
                KnobKind::BlackBakelite,
                Color32::from_rgb(238, 234, 222),
                Color32::from_rgb(250, 246, 236),
                Color32::from_rgb(252, 248, 238),
            )
        },
    );
}

fn dcgp_cab_sim_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    hw_label(
        &painter,
        c,
        158.0,
        112.0,
        Align2::LEFT_CENTER,
        &tr("IR Mode"),
        4.4,
        theme.muted,
    );
    hw_stepper(
        ui, w, info, c, &painter, 158.0, 118.0, 100.0, 21.0, 6, theme, 4.0,
    );
    hw_ir_load_button(
        ui, w, info, c, &painter, 262.0, 118.0, 100.0, 21.0, theme, 4.0,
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
    let status: String = status.chars().take(38).collect();
    hw_label(
        &painter,
        c,
        260.0,
        150.0,
        Align2::CENTER_CENTER,
        &status,
        4.0,
        if ir_name.is_empty() {
            theme.muted
        } else {
            theme.accent
        },
    );
    let row1 = [
        (0usize, 180.0f32, "Cab"),
        (1, 260.0, "Mic"),
        (2, 340.0, "Tone"),
    ];
    for (index, x, label) in row1 {
        pedal_knob(
            ui, w, info, c, &painter, index, x, 190.0, 16.0, 20.5, label, theme,
        );
    }
    let row2 = [(3usize, 220.0f32, "Mix"), (4, 300.0, "Level")];
    for (index, x, label) in row2 {
        pedal_knob(
            ui, w, info, c, &painter, index, x, 274.0, 16.0, 20.5, label, theme,
        );
    }
}

fn dcgp_looper_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face(ui, width, 500.0);
    let theme = pedal_theme(info);
    pedal_shell(ui, w, info, c, &painter, theme, 5, vu_l, vu_r);
    hw_box(
        &painter,
        c,
        158.0,
        122.0,
        204.0,
        84.0,
        4.0,
        Color32::from_rgb(10, 16, 22),
        Some((dim(theme.accent, 0.85), 1.2)),
    );
    let record = w.values.get(0).copied().unwrap_or(0.0).round() >= 0.5;
    let play = w.values.get(1).copied().unwrap_or(0.0).round() >= 0.5;
    let (loop_secs, pos_secs) = w
        .plugin
        .as_ref()
        .map_or((0.0, 0.0), |plugin| plugin.looper_progress());
    hw_label(
        &painter,
        c,
        260.0,
        134.0,
        Align2::CENTER_CENTER,
        "LOOPER · 25 SEC",
        4.4,
        theme.muted,
    );
    let mode = if record && play {
        "OVERDUB"
    } else if record {
        "RECORD"
    } else if play && loop_secs > 0.01 {
        "PLAY"
    } else {
        "READY"
    };
    hw_label(
        &painter,
        c,
        260.0,
        162.0,
        Align2::CENTER_CENTER,
        mode,
        11.5,
        theme.accent,
    );
    hw_label(
        &painter,
        c,
        260.0,
        190.0,
        Align2::CENTER_CENTER,
        &format!("{:.1}s / {:.1}s", pos_secs, loop_secs),
        5.0,
        theme.text,
    );
    pedal_knob(
        ui,
        w,
        info,
        c,
        &painter,
        3,
        210.0,
        242.0,
        16.0,
        20.5,
        "Loop Level",
        theme,
    );
    pedal_knob(
        ui,
        w,
        info,
        c,
        &painter,
        4,
        310.0,
        242.0,
        16.0,
        20.5,
        "Dry Level",
        theme,
    );
    let buttons = [(0usize, "REC"), (1, "PLAY"), (2, "CLEAR")];
    for (slot, (index, label)) in buttons.iter().enumerate() {
        let x = 158.0 + slot as f32 * 69.0;
        let rect = c.rect(x, 304.0, 65.0, 34.0);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("looper_btn", info.id, *index)),
            egui::Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let active = if *index == 2 {
            false
        } else {
            w.values.get(*index).copied().unwrap_or(0.0).round() >= 0.5
        };
        painter.rect_filled(
            rect,
            c.s(3.0),
            if active {
                theme.accent
            } else if response.hovered() {
                dim(theme.plate, 1.25)
            } else {
                Color32::from_rgb(20, 22, 26)
            },
        );
        painter.rect_stroke(
            rect,
            c.s(3.0),
            Stroke::new(c.stroke(1.0), if active { theme.text } else { theme.bezel }),
            egui::StrokeKind::Inside,
        );
        hw_label(
            &painter,
            c,
            x + 32.5,
            321.0,
            Align2::CENTER_CENTER,
            &tr(label),
            4.6,
            if active {
                Color32::from_rgb(16, 18, 22)
            } else {
                theme.text
            },
        );
        if response.clicked() {
            if *index == 2 {
                if let Some(plugin) = w.plugin.as_ref() {
                    plugin.looper_clear();
                }
            } else {
                let current = w.values.get(*index).copied().unwrap_or(0.0).round() >= 0.5;
                hw_apply_value(w, info, *index, if current { 0.0 } else { 1.0 });
            }
        }
        if response.hovered() {
            let param = &info.params[*index];
            response.on_hover_text(tr(param.name));
        }
    }
}
