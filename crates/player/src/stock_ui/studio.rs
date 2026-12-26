//! Studio-series (DCS) rack faceplates.

use super::vintage::*;
use super::*;

fn studio_theme() -> HwTheme {
    HwTheme {
        plate: Color32::from_rgb(40, 47, 56),
        plate_dark: Color32::from_rgb(26, 31, 38),
        text: Color32::from_rgb(246, 249, 252),
        muted: Color32::from_rgb(198, 212, 224),
        accent: Color32::from_rgb(86, 214, 242),
        bezel: Color32::from_rgb(126, 146, 162),
    }
}

const DCS_TEXT: Color32 = Color32::from_rgb(246, 249, 252);
const DCS_MUTED: Color32 = Color32::from_rgb(196, 210, 222);
const DCS_TICK: Color32 = Color32::from_rgb(214, 228, 238);
const DCS_POINTER: Color32 = Color32::from_rgb(255, 255, 255);
const DCS_VALUE: Color32 = Color32::from_rgb(130, 236, 255);
const DCS_ACCENT: Color32 = Color32::from_rgb(86, 214, 242);

/// Draw a DCS faceplate label with a readability boost over the shared
/// hardware canvas font (the studio panels carry much denser text than the
/// vintage faceplates).
#[allow(clippy::too_many_arguments)]
fn dcs_label(
    painter: &egui::Painter,
    c: HwCanvas,
    x: f32,
    y: f32,
    align: Align2,
    text: &str,
    size: f32,
    color: Color32,
) {
    let boosted = if size >= 7.5 {
        size * 1.12
    } else if size >= 5.2 {
        size * 1.32
    } else {
        size * 1.48
    };
    hw_label(painter, c, x, y, align, text, boosted, color);
}

fn dcs_frame(painter: &egui::Painter, c: HwCanvas, height: f32) {
    hw_brushed(
        painter,
        c,
        0.0,
        0.0,
        520.0,
        height,
        Color32::from_rgb(38, 45, 54),
        true,
        64,
        7,
    );
    hw_box(
        painter,
        c,
        0.0,
        0.0,
        520.0,
        height,
        4.0,
        Color32::TRANSPARENT,
        Some((Color32::from_rgb(8, 11, 14), 1.5)),
    );
    for x in [0.0f32, 502.0] {
        hw_brushed(
            painter,
            c,
            x,
            0.0,
            18.0,
            height,
            Color32::from_rgb(96, 114, 130),
            false,
            12,
            9,
        );
        hw_box(
            painter,
            c,
            x,
            0.0,
            18.0,
            height,
            0.0,
            Color32::TRANSPARENT,
            Some((Color32::from_rgb(34, 42, 50), 1.0)),
        );
    }
    hw_line(
        painter,
        c,
        18.0,
        1.5,
        502.0,
        1.5,
        1.2,
        Color32::from_rgb(154, 186, 206),
    );
    hw_line(
        painter,
        c,
        18.0,
        height - 2.0,
        502.0,
        height - 2.0,
        1.0,
        Color32::from_rgb(64, 150, 174),
    );
    for (x, y) in [
        (9.0f32, 12.0f32),
        (511.0, 12.0),
        (9.0, height - 12.0),
        (511.0, height - 12.0),
    ] {
        hw_screw(
            painter,
            c,
            x,
            y,
            2.4,
            Color32::from_rgb(152, 164, 176),
            Color32::from_rgb(42, 48, 56),
            0.7,
        );
    }
}

fn dcs_gr_meter(
    ui: &egui::Ui,
    w: &mut StockEditorWindow,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let gr = w
        .plugin
        .as_ref()
        .map_or(0.0, |plugin| plugin.meter().clamp(0.0, 1.0));
    let now = ui.input(|input| input.time);
    if gr >= w.meter_peak {
        w.meter_peak = gr;
        w.meter_peak_at = now;
    } else if now - w.meter_peak_at > 1.2 {
        w.meter_peak = (w.meter_peak - 0.012).max(gr);
    }
    hw_box(
        painter,
        c,
        x,
        y,
        width,
        height,
        2.0,
        Color32::from_rgb(18, 25, 32),
        Some((Color32::from_rgb(94, 120, 138), 0.9)),
    );
    let fill = ((width - 4.0) * gr).max(0.0);
    if fill > 0.0 {
        let color = if gr > 0.8 {
            Color32::from_rgb(238, 84, 64)
        } else if gr > 0.5 {
            Color32::from_rgb(238, 176, 64)
        } else {
            Color32::from_rgb(84, 204, 128)
        };
        hw_box(
            painter,
            c,
            x + 2.0,
            y + 2.0,
            fill,
            height - 4.0,
            1.0,
            color,
            None,
        );
    }
    let peak_x = x + 2.0 + (width - 4.0) * w.meter_peak.clamp(0.0, 1.0);
    hw_line(
        painter,
        c,
        peak_x,
        y + 1.0,
        peak_x,
        y + height - 1.0,
        1.0,
        DCS_TEXT,
    );
    for tick in 1..4 {
        let tx = x + width * tick as f32 / 4.0;
        hw_line(
            painter,
            c,
            tx,
            y + height - 3.0,
            tx,
            y + height - 0.5,
            0.7,
            Color32::from_rgba_unmultiplied(220, 232, 240, 110),
        );
    }
    dcs_label(
        painter,
        c,
        x,
        y - 6.0,
        Align2::LEFT_CENTER,
        "GAIN REDUCTION",
        4.8,
        DCS_MUTED,
    );
    dcs_label(
        painter,
        c,
        x + width,
        y - 6.0,
        Align2::RIGHT_CENTER,
        &format!("-{:.1} dB", gr * 24.0),
        5.2,
        DCS_TEXT,
    );
}

fn dcs_output_meter(
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let norm = |v: f32| ((20.0 * v.max(1e-5).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
    for (row, (label, value)) in [("L", vu_l), ("R", vu_r)].into_iter().enumerate() {
        let row_y = y + row as f32 * 9.0;
        dcs_label(
            painter,
            c,
            x - 2.0,
            row_y + 3.0,
            Align2::RIGHT_CENTER,
            label,
            4.8,
            DCS_MUTED,
        );
        hw_box(
            painter,
            c,
            x,
            row_y,
            width,
            6.0,
            1.0,
            Color32::from_rgb(18, 25, 32),
            Some((Color32::from_rgb(86, 108, 126), 0.7)),
        );
        let n = norm(value);
        if n > 0.0 {
            let color = if n > 0.85 {
                Color32::from_rgb(238, 78, 60)
            } else if n > 0.65 {
                Color32::from_rgb(238, 190, 72)
            } else {
                Color32::from_rgb(74, 198, 128)
            };
            hw_box(
                painter,
                c,
                x + 1.0,
                row_y + 1.0,
                (width - 2.0) * n,
                4.0,
                0.8,
                color,
                None,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dcs_knob(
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
    label_y: f32,
    label_size: f32,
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
            label_y: Some(label_y),
            label_size: (label_size * 1.32).max(6.2),
            value_color: DCS_VALUE,
            ..KnobOpts::new(
                index,
                x,
                y,
                radius + 1.5,
                scale_radius + 1.5,
                KnobKind::SslGrey,
                DCS_TICK,
                DCS_TEXT,
                DCS_POINTER,
            )
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn dcs_toggle(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    c: HwCanvas,
    painter: &egui::Painter,
    x: f32,
    y: f32,
    index: usize,
    label: &str,
    label_y: f32,
    label_size: f32,
) {
    hw_hardware_toggle(
        ui,
        w,
        info,
        c,
        painter,
        x,
        y,
        index,
        "ON",
        "OFF",
        (label_size * 1.32).max(6.2),
        DCS_ACCENT,
        Color32::from_rgb(132, 148, 160),
        Color32::from_rgb(76, 90, 104),
        Color32::from_rgb(232, 238, 242),
    );
    dcs_label(
        painter,
        c,
        x,
        label_y,
        Align2::CENTER_CENTER,
        label,
        label_size,
        DCS_TEXT,
    );
}

pub(super) fn stock_studio_editor_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
) {
    let theme = studio_theme();
    hw_nameplate(ui, w, info, theme, width);
    ui.add_space(5.0);
    vintage_preset_strip(ui, w, info, theme, width);
    ui.add_space(5.0);
    let (vu_l, vu_r) = hw_update_vu(ui, w);
    match info.id {
        "dcs-multiband-comp" => dcs_multiband_comp_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-dynamic-eq" => dcs_dynamic_eq_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-truepeak" => dcs_truepeak_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-deesser-pro" => dcs_deesser_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-channel-strip" => dcs_channel_strip_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-multiband-drive" => dcs_multiband_drive_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-denoise" => dcs_denoise_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-dehum" => dcs_dehum_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-declick" => dcs_declick_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-dereverb" => dcs_dereverb_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-phasescope" => dcs_phasescope_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-spectrum" => dcs_spectrum_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-spectrogram" => dcs_spectrogram_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-oscilloscope" => dcs_oscilloscope_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-convolution" => dcs_convolution_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-pitchfix" => dcs_pitchfix_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-shimmer" => dcs_shimmer_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-vocoder" => dcs_vocoder_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-ringmod" => dcs_ringmod_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-loudness" => dcs_loudness_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-harmonizer" => dcs_harmonizer_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-vocal-rider" => dcs_vocal_rider_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-deplosive" => dcs_deplosive_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-ensemble" => dcs_ensemble_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-stereo-delay" => dcs_stereo_delay_ui(ui, w, info, width, vu_l, vu_r),
        "dcs-imager" => dcs_imager_ui(ui, w, info, width, vu_l, vu_r),
        _ => {}
    }
    ui.add_space(5.0);
}

fn dcs_multiband_comp_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 400.0);
    dcs_frame(&painter, c, 400.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS MULTIBAND COMP",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "FOUR-BAND DYNAMICS",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 292.0, 18.0, 204.0, 10.0);
    dcs_output_meter(c, &painter, 310.0, 36.0, 186.0, vu_l, vu_r);
    dcs_toggle(
        ui, w, info, c, &painter, 488.0, 70.0, 6, "POWER", 102.0, 4.4,
    );
    let top = [
        (0usize, 52.0f32, "X-Over 1"),
        (1, 124.0, "X-Over 2"),
        (2, 196.0, "X-Over 3"),
        (3, 268.0, "Attack"),
        (4, 338.0, "Release"),
        (5, 408.0, "Output"),
    ];
    for (index, x, name) in top {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 72.0, 12.0, 16.0, name, 100.0, 5.0,
        );
    }
    let band_names = ["LOW", "LOW-MID", "HIGH-MID", "HIGH"];
    for band in 0..4 {
        let x0 = 18.0 + band as f32 * 122.0;
        let cx = x0 + 55.0;
        hw_box(
            &painter,
            c,
            x0,
            124.0,
            110.0,
            262.0,
            3.0,
            Color32::from_rgb(48, 57, 68),
            Some((Color32::from_rgb(108, 130, 148), 0.9)),
        );
        hw_line(
            &painter,
            c,
            x0 + 8.0,
            146.0,
            x0 + 102.0,
            146.0,
            0.8,
            Color32::from_rgb(108, 130, 148),
        );
        dcs_label(
            &painter,
            c,
            cx,
            136.0,
            Align2::CENTER_CENTER,
            band_names[band],
            5.6,
            DCS_ACCENT,
        );
        let base = 7 + band * 5;
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base,
            cx,
            180.0,
            11.0,
            14.0,
            "Threshold",
            206.0,
            5.0,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 1,
            cx,
            238.0,
            11.0,
            14.0,
            "Ratio",
            264.0,
            5.0,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 2,
            cx,
            296.0,
            11.0,
            14.0,
            "Makeup",
            322.0,
            5.0,
        );
        dcs_toggle(
            ui,
            w,
            info,
            c,
            &painter,
            cx - 25.0,
            352.0,
            base + 3,
            "SOLO",
            382.0,
            4.2,
        );
        dcs_toggle(
            ui,
            w,
            info,
            c,
            &painter,
            cx + 25.0,
            352.0,
            base + 4,
            "BYP",
            382.0,
            4.2,
        );
    }
}

fn dcs_dynamic_eq_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 430.0);
    dcs_frame(&painter, c, 430.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DYNAMIC EQ",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "LEVEL-FOLLOWING EQUALIZER",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 286.0, 18.0, 208.0, 10.0);
    dcs_output_meter(c, &painter, 304.0, 36.0, 190.0, vu_l, vu_r);
    let band_names = ["LOW", "LOW-MID", "HIGH-MID", "HIGH"];
    for band in 0..4 {
        let x0 = 16.0 + band as f32 * 114.0;
        let cx = x0 + 52.0;
        hw_box(
            &painter,
            c,
            x0,
            64.0,
            106.0,
            354.0,
            3.0,
            Color32::from_rgb(48, 57, 68),
            Some((Color32::from_rgb(108, 130, 148), 0.9)),
        );
        dcs_label(
            &painter,
            c,
            cx,
            80.0,
            Align2::CENTER_CENTER,
            band_names[band],
            5.6,
            DCS_ACCENT,
        );
        let base = 2 + band * 6;
        dcs_knob(
            ui, w, info, c, &painter, base, cx, 112.0, 10.0, 13.0, "Freq", 134.0, 4.8,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 1,
            cx,
            166.0,
            10.0,
            13.0,
            "Gain",
            188.0,
            4.8,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 2,
            cx,
            220.0,
            10.0,
            13.0,
            "Thresh",
            242.0,
            4.8,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 3,
            cx,
            274.0,
            10.0,
            13.0,
            "Ratio",
            296.0,
            4.8,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 4,
            cx,
            328.0,
            10.0,
            13.0,
            "Q",
            350.0,
            4.8,
        );
        dcs_toggle(
            ui,
            w,
            info,
            c,
            &painter,
            cx,
            386.0,
            base + 5,
            "BYP",
            416.0,
            4.2,
        );
    }
    dcs_knob(
        ui, w, info, c, &painter, 1, 478.0, 150.0, 12.0, 16.0, "Output", 178.0, 5.0,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 478.0, 252.0, 0, "POWER", 286.0, 4.4,
    );
}

fn dcs_truepeak_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 280.0);
    dcs_frame(&painter, c, 280.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS TRUEPEAK LIMITER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "INTER-SAMPLE PEAK LIMITING",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 40.0, 70.0, 258.0, 14.0);
    dcs_output_meter(c, &painter, 52.0, 104.0, 236.0, vu_l, vu_r);
    let ceiling = w.values.get(1).copied().unwrap_or(-0.1);
    hw_box(
        &painter,
        c,
        326.0,
        58.0,
        162.0,
        54.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        336.0,
        70.0,
        Align2::LEFT_CENTER,
        "CEILING",
        4.8,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        478.0,
        86.0,
        Align2::RIGHT_CENTER,
        &format!("{ceiling:.1} dBTP"),
        9.0,
        DCS_VALUE,
    );
    dcs_label(
        &painter,
        c,
        336.0,
        102.0,
        Align2::LEFT_CENTER,
        "TRUE PEAK",
        4.6,
        DCS_MUTED,
    );
    let knobs = [
        (0usize, 56.0f32, "Input"),
        (1, 138.0, "Ceiling"),
        (2, 220.0, "Release"),
        (3, 302.0, "Lookahead"),
        (4, 384.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 184.0, 15.0, 20.0, name, 214.0, 5.4,
        );
    }
    dcs_toggle(
        ui, w, info, c, &painter, 466.0, 184.0, 5, "POWER", 222.0, 4.6,
    );
}

fn dcs_deesser_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 300.0);
    dcs_frame(&painter, c, 300.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DEESSER PRO",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "SPLIT-BAND SIBILANCE CONTROL",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 36.0, 56.0, 250.0, 12.0);
    dcs_output_meter(c, &painter, 48.0, 84.0, 228.0, vu_l, vu_r);
    dcs_toggle(
        ui, w, info, c, &painter, 476.0, 64.0, 8, "POWER", 100.0, 4.6,
    );
    let row1 = [
        (0usize, 66.0f32, "Frequency"),
        (1, 194.0, "Q"),
        (2, 322.0, "Threshold"),
        (3, 450.0, "Ratio"),
    ];
    for (index, x, name) in row1 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 132.0, 16.0, 21.0, name, 162.0, 5.4,
        );
    }
    let row2 = [
        (4usize, 66.0f32, "Range"),
        (5, 194.0, "Attack"),
        (6, 322.0, "Release"),
        (7, 450.0, "Output"),
    ];
    for (index, x, name) in row2 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 222.0, 16.0, 21.0, name, 252.0, 5.4,
        );
    }
}

fn dcs_channel_strip_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 372.0);
    dcs_frame(&painter, c, 372.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS CHANNEL STRIP",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "PREAMP / EQ / COMP / GATE",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 294.0, 18.0, 198.0, 10.0);
    dcs_output_meter(c, &painter, 312.0, 36.0, 180.0, vu_l, vu_r);
    dcs_label(
        &painter,
        c,
        28.0,
        54.0,
        Align2::LEFT_CENTER,
        "PREAMP / EQ",
        4.8,
        DCS_ACCENT,
    );
    let row1 = [
        (0usize, "Preamp"),
        (1, "HPF"),
        (2, "Low Freq"),
        (3, "Low Gain"),
        (4, "Mid Freq"),
        (5, "Mid Gain"),
        (6, "Mid Q"),
        (7, "High Freq"),
        (8, "High Gain"),
    ];
    for (i, (index, name)) in row1.into_iter().enumerate() {
        let x = 38.0 + i as f32 * 55.5;
        dcs_knob(
            ui, w, info, c, &painter, index, x, 78.0, 9.5, 12.5, name, 98.0, 4.4,
        );
    }
    dcs_label(
        &painter,
        c,
        28.0,
        118.0,
        Align2::LEFT_CENTER,
        "COMPRESSOR",
        4.8,
        DCS_ACCENT,
    );
    let row2 = [
        (9usize, 80.0f32, "Threshold"),
        (10, 180.0, "Ratio"),
        (11, 280.0, "Attack"),
        (12, 380.0, "Release"),
        (13, 480.0, "Makeup"),
    ];
    for (index, x, name) in row2 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 150.0, 12.0, 16.0, name, 174.0, 5.0,
        );
    }
    dcs_label(
        &painter,
        c,
        28.0,
        194.0,
        Align2::LEFT_CENTER,
        "GATE",
        4.8,
        DCS_ACCENT,
    );
    let row3 = [
        (14usize, 80.0f32, "Threshold"),
        (15, 180.0, "Range"),
        (16, 280.0, "Attack"),
        (17, 380.0, "Release"),
        (21, 480.0, "Output"),
    ];
    for (index, x, name) in row3 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 228.0, 12.0, 16.0, name, 252.0, 5.0,
        );
    }
    dcs_toggle(ui, w, info, c, &painter, 110.0, 306.0, 18, "EQ", 338.0, 4.4);
    dcs_toggle(
        ui, w, info, c, &painter, 220.0, 306.0, 19, "COMP", 338.0, 4.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 330.0, 306.0, 20, "GATE", 338.0, 4.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 450.0, 306.0, 22, "POWER", 338.0, 4.4,
    );
}

fn dcs_multiband_drive_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 344.0);
    dcs_frame(&painter, c, 344.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS MULTIBAND DRIVE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "TAPE / TUBE / EXCITER SATURATION",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 362.0, 20.0, 132.0, vu_l, vu_r);
    let top = [
        (0usize, 48.0f32, "X-Over Low"),
        (1, 112.0, "X-Over High"),
        (2, 176.0, "Mode"),
        (9, 240.0, "Output"),
    ];
    for (index, x, name) in top {
        if index == 2 {
            let mode_labels = [(0.0, "Tape"), (0.5, "Tube"), (1.0, "Exciter")];
            hw_knob_widget(
                ui,
                w,
                info,
                c,
                &painter,
                &KnobOpts {
                    tick_count: 3,
                    dots: true,
                    scale_labels: &mode_labels,
                    label: Some("Mode"),
                    label_y: Some(104.0),
                    label_size: 6.8,
                    value_color: DCS_VALUE,
                    ..KnobOpts::new(
                        2,
                        x,
                        74.0,
                        12.0,
                        16.0,
                        KnobKind::SslGrey,
                        DCS_TICK,
                        DCS_TEXT,
                        DCS_POINTER,
                    )
                },
            );
        } else {
            dcs_knob(
                ui, w, info, c, &painter, index, x, 74.0, 12.0, 16.0, name, 104.0, 5.0,
            );
        }
    }
    dcs_toggle(
        ui, w, info, c, &painter, 304.0, 76.0, 10, "POWER", 112.0, 4.4,
    );
    let band_names = ["LOW", "MID", "HIGH"];
    for band in 0..3 {
        let x0 = 20.0 + band as f32 * 162.0;
        let cx = x0 + 77.0;
        hw_box(
            &painter,
            c,
            x0,
            132.0,
            154.0,
            196.0,
            3.0,
            Color32::from_rgb(48, 57, 68),
            Some((Color32::from_rgb(108, 130, 148), 0.9)),
        );
        hw_line(
            &painter,
            c,
            x0 + 10.0,
            154.0,
            x0 + 144.0,
            154.0,
            0.8,
            Color32::from_rgb(108, 130, 148),
        );
        dcs_label(
            &painter,
            c,
            cx,
            144.0,
            Align2::CENTER_CENTER,
            band_names[band],
            5.8,
            DCS_ACCENT,
        );
        let base = 3 + band * 2;
        dcs_knob(
            ui, w, info, c, &painter, base, cx, 198.0, 15.0, 20.0, "Drive", 228.0, 5.4,
        );
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            base + 1,
            cx,
            274.0,
            15.0,
            20.0,
            "Mix",
            304.0,
            5.4,
        );
    }
}

const DCS_SPECTRUM_BANDS: usize = 48;

fn dcs_denoise_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 280.0);
    dcs_frame(&painter, c, 280.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DENOISE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "SPECTRAL NOISE REDUCTION",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 66.0, 250.0, vu_l, vu_r);
    hw_box(
        &painter,
        c,
        328.0,
        54.0,
        164.0,
        48.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        340.0,
        68.0,
        Align2::LEFT_CENTER,
        "NOISE PROFILE",
        4.8,
        DCS_MUTED,
    );
    let learning = w.values.get(0).copied().unwrap_or(0.0).round() >= 0.5;
    dcs_label(
        &painter,
        c,
        480.0,
        86.0,
        Align2::RIGHT_CENTER,
        if learning { "LEARNING..." } else { "READY" },
        6.4,
        if learning {
            Color32::from_rgb(238, 176, 64)
        } else {
            DCS_VALUE
        },
    );
    let knobs = [
        (1usize, 68.0f32, "Reduction"),
        (2, 174.0, "Sensitivity"),
        (3, 280.0, "Smoothing"),
        (4, 386.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 174.0, 17.0, 22.0, name, 206.0, 5.4,
        );
    }
    dcs_toggle(
        ui, w, info, c, &painter, 472.0, 132.0, 0, "LEARN", 168.0, 4.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 472.0, 218.0, 5, "POWER", 254.0, 4.4,
    );
}

fn dcs_dehum_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 260.0);
    dcs_frame(&painter, c, 260.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DEHUM",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "MAINS HUM REMOVAL",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 58.0, 250.0, vu_l, vu_r);
    let hum_labels = [(0.0, "50 Hz"), (1.0, "60 Hz")];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 2,
            dots: true,
            scale_labels: &hum_labels,
            label: Some("Hum Frequency"),
            label_y: Some(200.0),
            label_size: 6.9,
            value_color: DCS_VALUE,
            ..KnobOpts::new(
                0,
                68.0,
                166.0,
                16.0,
                21.0,
                KnobKind::SslGrey,
                DCS_TICK,
                DCS_TEXT,
                DCS_POINTER,
            )
        },
    );
    let knobs = [
        (1usize, 178.0f32, "Harmonics"),
        (2, 288.0, "Depth"),
        (3, 398.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 166.0, 16.0, 21.0, name, 200.0, 5.4,
        );
    }
    dcs_toggle(
        ui, w, info, c, &painter, 480.0, 150.0, 4, "POWER", 186.0, 4.4,
    );
}

fn dcs_declick_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 260.0);
    dcs_frame(&painter, c, 260.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DECLICK",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "CLICK / CRACKLE REMOVAL",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 58.0, 250.0, vu_l, vu_r);
    dcs_knob(
        ui,
        w,
        info,
        c,
        &painter,
        0,
        82.0,
        166.0,
        16.0,
        21.0,
        "Threshold",
        200.0,
        5.4,
    );
    let mode_labels = [(0.0, "Clicks"), (1.0, "Crackle")];
    hw_knob_widget(
        ui,
        w,
        info,
        c,
        &painter,
        &KnobOpts {
            tick_count: 2,
            dots: true,
            scale_labels: &mode_labels,
            label: Some("Mode"),
            label_y: Some(200.0),
            label_size: 6.9,
            value_color: DCS_VALUE,
            ..KnobOpts::new(
                1,
                214.0,
                166.0,
                16.0,
                21.0,
                KnobKind::SslGrey,
                DCS_TICK,
                DCS_TEXT,
                DCS_POINTER,
            )
        },
    );
    dcs_knob(
        ui, w, info, c, &painter, 2, 346.0, 166.0, 16.0, 21.0, "Output", 200.0, 5.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 460.0, 150.0, 3, "POWER", 186.0, 4.4,
    );
}

fn dcs_dereverb_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 300.0);
    dcs_frame(&painter, c, 300.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DEREVERB",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "REVERB TAIL REDUCTION",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 292.0, 18.0, 204.0, 10.0);
    dcs_output_meter(c, &painter, 310.0, 38.0, 186.0, vu_l, vu_r);
    let knobs = [
        (0usize, 62.0f32, "Amount"),
        (1, 154.0, "Decay"),
        (2, 246.0, "Threshold"),
        (3, 338.0, "Low Cut"),
        (4, 430.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 178.0, 16.0, 21.0, name, 210.0, 5.4,
        );
    }
    dcs_toggle(
        ui, w, info, c, &painter, 486.0, 174.0, 5, "POWER", 210.0, 4.4,
    );
}

fn dcs_phasescope_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    _vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 360.0);
    dcs_frame(&painter, c, 360.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS PHASESCOPE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "STEREO GONIOMETER",
        4.8,
        DCS_MUTED,
    );
    let (points, corr_norm) = w.plugin.as_ref().map_or((Vec::new(), 0.5), |plugin| {
        (plugin.phase_scope(), plugin.meter().clamp(0.0, 1.0))
    });
    let correlation = corr_norm * 2.0 - 1.0;
    let zoom_db = w.values.get(1).copied().unwrap_or(0.0);
    let zoom = 10.0f32.powf(zoom_db.clamp(-6.0, 6.0) / 20.0);
    let box_x = 28.0;
    let box_y = 58.0;
    let box_w = 286.0;
    let box_h = 282.0;
    hw_box(
        &painter,
        c,
        box_x,
        box_y,
        box_w,
        box_h,
        3.0,
        Color32::from_rgb(14, 21, 28),
        Some((Color32::from_rgb(96, 126, 146), 1.0)),
    );
    let center = c.p(box_x + box_w * 0.5, box_y + box_h * 0.5);
    let radius = c.s(box_h * 0.44);
    for step in -2..=2 {
        let offset = radius * step as f32 / 2.0;
        hw_line(
            &painter,
            c,
            box_x + box_w * 0.5 - radius,
            box_y + box_h * 0.5 + offset / c.scale,
            box_x + box_w * 0.5 + radius,
            box_y + box_h * 0.5 + offset / c.scale,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 64),
        );
        hw_line(
            &painter,
            c,
            box_x + box_w * 0.5 + offset / c.scale,
            box_y + box_h * 0.5 - radius,
            box_x + box_w * 0.5 + offset / c.scale,
            box_y + box_h * 0.5 + radius,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 64),
        );
    }
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(c.stroke(1.0), Color32::from_rgb(96, 130, 150)),
    );
    hw_line(
        &painter,
        c,
        box_x + 14.0,
        box_y + box_h - 18.0,
        box_x + box_w - 14.0,
        box_y + 18.0,
        0.8,
        Color32::from_rgba_unmultiplied(240, 190, 90, 110),
    );
    let scale = radius * 0.86 * zoom;
    for (l, r) in points.iter().step_by(2) {
        let x = (*l - *r) * std::f32::consts::FRAC_1_SQRT_2;
        let y = (*l + *r) * std::f32::consts::FRAC_1_SQRT_2;
        let px = center.x + x * scale;
        let py = center.y - y * scale;
        if (px - center.x).abs() <= radius && (py - center.y).abs() <= radius {
            painter.circle_filled(
                egui::pos2(px, py),
                c.s(1.1),
                Color32::from_rgba_unmultiplied(120, 226, 250, 200),
            );
        }
    }
    painter.circle_filled(center, c.s(1.8), DCS_ACCENT);
    hw_box(
        &painter,
        c,
        342.0,
        58.0,
        160.0,
        62.0,
        3.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        352.0,
        72.0,
        Align2::LEFT_CENTER,
        "CORRELATION",
        4.8,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        492.0,
        92.0,
        Align2::RIGHT_CENTER,
        &format!("{correlation:+.2}"),
        11.0,
        if correlation < -0.1 {
            Color32::from_rgb(238, 96, 72)
        } else {
            DCS_VALUE
        },
    );
    let phase_note = if correlation < 0.0 {
        "OUT OF PHASE"
    } else if correlation.abs() < 0.01 {
        "NEUTRAL"
    } else {
        "IN PHASE"
    };
    dcs_label(
        &painter,
        c,
        352.0,
        108.0,
        Align2::LEFT_CENTER,
        phase_note,
        4.6,
        DCS_MUTED,
    );
    dcs_knob(
        ui, w, info, c, &painter, 0, 382.0, 184.0, 16.0, 21.0, "Decay", 216.0, 5.4,
    );
    dcs_knob(
        ui, w, info, c, &painter, 1, 464.0, 184.0, 16.0, 21.0, "Zoom", 216.0, 5.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 422.0, 278.0, 2, "POWER", 314.0, 4.4,
    );
}

fn dcs_spectrum_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    _vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 400.0);
    dcs_frame(&painter, c, 400.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS SPECTRUM",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "48-BAND ANALYSER",
        4.8,
        DCS_MUTED,
    );
    let bands = w
        .plugin
        .as_ref()
        .map_or_else(Vec::new, |plugin| plugin.spectrum());
    let box_x = 26.0;
    let box_y = 54.0;
    let box_w = 468.0;
    let box_h = 244.0;
    hw_box(
        &painter,
        c,
        box_x,
        box_y,
        box_w,
        box_h,
        3.0,
        Color32::from_rgb(13, 20, 27),
        Some((Color32::from_rgb(96, 126, 146), 1.0)),
    );
    for line in 1..4 {
        let y = box_y + box_h * line as f32 / 4.0;
        hw_line(
            &painter,
            c,
            box_x + 2.0,
            y,
            box_x + box_w - 2.0,
            y,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 64),
        );
    }
    for (index, level) in bands.iter().enumerate() {
        let level = *level;
        let slot = box_w / DCS_SPECTRUM_BANDS as f32;
        let bar_x = box_x + 4.0 + index as f32 * (slot - 0.2);
        let bar_w = (slot - 2.2).max(2.0);
        let h = (box_h - 8.0) * level.clamp(0.0, 1.0);
        if h > 0.5 {
            let color = if level > 0.85 {
                Color32::from_rgb(238, 84, 64)
            } else if level > 0.6 {
                Color32::from_rgb(238, 190, 72)
            } else {
                Color32::from_rgb(72, 196, 224)
            };
            hw_box(
                &painter,
                c,
                bar_x,
                box_y + box_h - 4.0 - h,
                bar_w,
                h,
                1.0,
                color,
                None,
            );
        }
    }
    let labels = [
        ("20", 0.0f32),
        ("100", 0.24),
        ("500", 0.47),
        ("1k", 0.60),
        ("4k", 0.80),
        ("20k", 1.0),
    ];
    for (label, t) in labels {
        let x = box_x + 4.0 + (box_w - 8.0) * t;
        dcs_label(
            &painter,
            c,
            x,
            box_y + box_h + 10.0,
            Align2::CENTER_CENTER,
            label,
            4.6,
            DCS_MUTED,
        );
    }
    dcs_knob(
        ui, w, info, c, &painter, 0, 80.0, 342.0, 15.0, 20.0, "Decay", 372.0, 5.2,
    );
    dcs_knob(
        ui, w, info, c, &painter, 1, 184.0, 342.0, 15.0, 20.0, "Gain", 372.0, 5.2,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 282.0, 340.0, 2, "POWER", 376.0, 4.4,
    );
}

fn dcs_convolution_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 360.0);
    dcs_frame(&painter, c, 360.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS CONVOLUTION",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "IMPULSE RESPONSE REVERB · BUILT-IN OR EXTERNAL IR",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 210.0, vu_l, vu_r);
    let space = w
        .values
        .get(0)
        .copied()
        .unwrap_or(2.0)
        .round()
        .clamp(0.0, 5.0) as usize;
    let spaces = ["ROOM", "PLATE", "HALL", "CATHEDRAL", "CHAMBER", "SPRING"];
    let decay = w.values.get(1).copied().unwrap_or(1.8);
    hw_box(
        &painter,
        c,
        300.0,
        54.0,
        146.0,
        42.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        310.0,
        68.0,
        Align2::LEFT_CENTER,
        "IR SPACE",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        438.0,
        82.0,
        Align2::RIGHT_CENTER,
        &format!("{} · {:.1}s", spaces[space], decay),
        6.0,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 124.0, 6, "POWER", 160.0, 4.4,
    );
    let knobs = [
        (0usize, 54.0f32, "Space"),
        (1, 138.0, "Decay"),
        (2, 222.0, "Pre-Delay"),
        (3, 306.0, "Tone"),
        (4, 390.0, "Mix"),
        (5, 474.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 212.0, 15.0, 20.0, name, 244.0, 5.2,
        );
    }
    dcs_label(
        &painter,
        c,
        139.0,
        276.0,
        Align2::CENTER_CENTER,
        &tr("IR Mode"),
        4.6,
        DCS_MUTED,
    );
    hw_stepper(
        ui,
        w,
        info,
        c,
        &painter,
        54.0,
        284.0,
        170.0,
        24.0,
        7,
        studio_theme(),
        4.8,
    );
    hw_ir_load_button(
        ui,
        w,
        info,
        c,
        &painter,
        236.0,
        284.0,
        132.0,
        24.0,
        studio_theme(),
        4.6,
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
    let status: String = status.chars().take(76).collect();
    dcs_label(
        &painter,
        c,
        54.0,
        326.0,
        Align2::LEFT_CENTER,
        &status,
        4.4,
        if ir_name.is_empty() {
            DCS_MUTED
        } else {
            DCS_VALUE
        },
    );
}

fn dcs_pitchfix_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 300.0);
    dcs_frame(&painter, c, 300.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS PITCHFIX",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "MONOPHONIC VOCAL PITCH CORRECTION",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 62.0, 210.0, vu_l, vu_r);
    let keys = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let scales = ["MAJOR", "MINOR", "CHROMATIC"];
    let key = w
        .values
        .get(0)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 11.0) as usize;
    let scale = w
        .values
        .get(1)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 2.0) as usize;
    hw_box(
        &painter,
        c,
        300.0,
        54.0,
        152.0,
        42.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        310.0,
        68.0,
        Align2::LEFT_CENTER,
        "TARGET SCALE",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        442.0,
        82.0,
        Align2::RIGHT_CENTER,
        &format!("{} {}", keys[key], scales[scale]),
        6.2,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 128.0, 5, "POWER", 164.0, 4.4,
    );
    let knobs = [
        (0usize, 60.0f32, "Key"),
        (1, 165.0, "Scale"),
        (2, 270.0, "Retune Speed"),
        (3, 375.0, "Formant"),
        (4, 474.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 202.0, 16.0, 21.0, name, 234.0, 5.2,
        );
    }
}

fn dcs_shimmer_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 340.0);
    dcs_frame(&painter, c, 340.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS SHIMMER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "SHIMMER / FREEZE REVERB",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 66.0, 200.0, vu_l, vu_r);
    let interval = w
        .values
        .get(0)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 3.0) as usize;
    let intervals = ["OCTAVE", "FIFTH", "OCTAVE+5TH", "TWO OCTAVES"];
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        46.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "PITCH FEEDBACK",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        86.0,
        Align2::RIGHT_CENTER,
        intervals[interval],
        6.2,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 478.0, 74.0, 2, "FREEZE", 112.0, 4.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 478.0, 232.0, 7, "POWER", 270.0, 4.4,
    );
    let knobs = [
        (0usize, 92.0f32, 160.0f32, "Interval"),
        (1, 220.0, 160.0, "Shimmer"),
        (3, 348.0, 160.0, "Size"),
        (4, 92.0, 264.0, "Tone"),
        (5, 220.0, 264.0, "Mix"),
        (6, 348.0, 264.0, "Output"),
    ];
    for (index, x, y, name) in knobs {
        dcs_knob(
            ui,
            w,
            info,
            c,
            &painter,
            index,
            x,
            y,
            19.0,
            24.0,
            name,
            y + 34.0,
            5.4,
        );
    }
}

fn dcs_vocoder_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 310.0);
    dcs_frame(&painter, c, 310.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS VOCODER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "MULTI-BAND VOCODER",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 62.0, 200.0, vu_l, vu_r);
    let carriers = ["SAW", "NOISE", "STEREO R", "SIDECHAIN"];
    let band_counts = ["8 BANDS", "16 BANDS", "24 BANDS"];
    let carrier = w
        .values
        .get(0)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 3.0) as usize;
    let bands = w
        .values
        .get(1)
        .copied()
        .unwrap_or(1.0)
        .round()
        .clamp(0.0, 2.0) as usize;
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        42.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "CARRIER / BANDS",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        82.0,
        Align2::RIGHT_CENTER,
        &format!("{} · {}", carriers[carrier], band_counts[bands]),
        5.6,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 128.0, 6, "POWER", 164.0, 4.4,
    );
    let knobs = [
        (0usize, 52.0f32, "Carrier"),
        (1, 138.0, "Bands"),
        (2, 224.0, "Attack"),
        (3, 310.0, "Release"),
        (4, 396.0, "Mix"),
        (5, 474.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 208.0, 14.0, 18.0, name, 240.0, 5.0,
        );
    }
}

fn dcs_ringmod_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 280.0);
    dcs_frame(&painter, c, 280.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS RINGMOD",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "RING MODULATOR",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 220.0, vu_l, vu_r);
    let waveform = w
        .values
        .get(2)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 2.0) as usize;
    let waves = ["SINE", "SQUARE", "TRIANGLE"];
    hw_box(
        &painter,
        c,
        310.0,
        54.0,
        144.0,
        42.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        320.0,
        68.0,
        Align2::LEFT_CENTER,
        "CARRIER WAVE",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        82.0,
        Align2::RIGHT_CENTER,
        waves[waveform],
        6.4,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 126.0, 4, "POWER", 162.0, 4.4,
    );
    let knobs = [
        (0usize, 70.0f32, "Frequency"),
        (1, 190.0, "Mix"),
        (2, 310.0, "Waveform"),
        (3, 430.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 184.0, 16.0, 21.0, name, 216.0, 5.4,
        );
    }
}

fn dcs_loudness_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 340.0);
    dcs_frame(&painter, c, 340.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS LOUDNESS",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "LUFS / TRUE PEAK METER",
        4.8,
        DCS_MUTED,
    );
    let (short, integrated, peak) = w
        .plugin
        .as_ref()
        .map_or((-100.0, -100.0, -100.0), |plugin| plugin.loudness());
    let target = w.values.get(0).copied().unwrap_or(-14.0);
    let fmt_lufs = |value: f32| -> String {
        if value <= -90.0 {
            "-inf".to_owned()
        } else {
            format!("{value:.1}")
        }
    };
    let panels = [
        ("SHORT-TERM", format!("{} LUFS", fmt_lufs(short))),
        ("INTEGRATED", format!("{} LUFS", fmt_lufs(integrated))),
        ("TRUE PEAK", format!("{peak:.1} dBTP")),
    ];
    for (index, (label, value)) in panels.iter().enumerate() {
        let x = 30.0 + index as f32 * 158.0;
        hw_box(
            &painter,
            c,
            x,
            56.0,
            148.0,
            70.0,
            3.0,
            Color32::from_rgb(14, 21, 28),
            Some((Color32::from_rgb(96, 126, 146), 0.9)),
        );
        dcs_label(
            &painter,
            c,
            x + 10.0,
            70.0,
            Align2::LEFT_CENTER,
            label,
            4.6,
            DCS_MUTED,
        );
        dcs_label(
            &painter,
            c,
            x + 138.0,
            102.0,
            Align2::RIGHT_CENTER,
            value,
            9.0,
            DCS_VALUE,
        );
    }
    let bar_x = 34.0;
    let bar_y = 150.0;
    let bar_w = 452.0;
    let bar_h = 18.0;
    hw_box(
        &painter,
        c,
        bar_x,
        bar_y,
        bar_w,
        bar_h,
        2.0,
        Color32::from_rgb(14, 21, 28),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    let pos_for = |lufs: f32| ((lufs + 40.0) / 40.0).clamp(0.0, 1.0);
    if short > -90.0 {
        let x = bar_x + 2.0 + (bar_w - 4.0) * pos_for(short);
        hw_line(
            &painter,
            c,
            x,
            bar_y + 1.0,
            x,
            bar_y + bar_h - 1.0,
            1.5,
            Color32::from_rgb(238, 190, 72),
        );
    }
    if integrated > -90.0 {
        let x = bar_x + 2.0 + (bar_w - 4.0) * pos_for(integrated);
        hw_line(
            &painter,
            c,
            x,
            bar_y + 1.0,
            x,
            bar_y + bar_h - 1.0,
            1.2,
            DCS_ACCENT,
        );
    }
    let target_x = bar_x + 2.0 + (bar_w - 4.0) * pos_for(target);
    hw_line(
        &painter,
        c,
        target_x,
        bar_y - 3.0,
        target_x,
        bar_y + bar_h + 3.0,
        1.4,
        Color32::from_rgb(238, 96, 72),
    );
    for tick in [-40.0f32, -30.0, -20.0, -10.0, 0.0] {
        let x = bar_x + 2.0 + (bar_w - 4.0) * pos_for(tick);
        dcs_label(
            &painter,
            c,
            x,
            bar_y + bar_h + 10.0,
            Align2::CENTER_CENTER,
            &format!("{tick:.0}"),
            4.4,
            DCS_MUTED,
        );
    }
    dcs_label(
        &painter,
        c,
        56.0,
        208.0,
        Align2::LEFT_CENTER,
        "PASS-THROUGH ANALYSER · AUDIO UNCHANGED",
        4.6,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 360.0, 202.0, 110.0, vu_l, vu_r);
    dcs_knob(
        ui, w, info, c, &painter, 0, 90.0, 274.0, 16.0, 21.0, "Target", 306.0, 5.4,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 468.0, 270.0, 1, "POWER", 306.0, 4.4,
    );
}

fn dcs_harmonizer_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 350.0);
    dcs_frame(&painter, c, 350.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS HARMONIZER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "DIATONIC VOCAL HARMONY",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 200.0, vu_l, vu_r);
    let keys = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let scales = ["MAJOR", "MINOR", "CHROMATIC"];
    let key = w
        .values
        .get(0)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 11.0) as usize;
    let scale = w
        .values
        .get(1)
        .copied()
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 2.0) as usize;
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        46.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "TARGET SCALE",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        86.0,
        Align2::RIGHT_CENTER,
        &format!("{} {}", keys[key], scales[scale]),
        6.2,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 74.0, 8, "POWER", 112.0, 4.4,
    );
    let row1 = [
        (0usize, 80.0f32, "Key"),
        (1, 194.0, "Scale"),
        (2, 308.0, "Voice 1"),
        (3, 422.0, "Voice 2"),
    ];
    for (index, x, name) in row1 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 168.0, 17.0, 22.0, name, 200.0, 5.2,
        );
    }
    let row2 = [
        (4usize, 80.0f32, "Formant"),
        (5, 194.0, "Spread"),
        (6, 308.0, "Mix"),
        (7, 422.0, "Output"),
    ];
    for (index, x, name) in row2 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 270.0, 17.0, 22.0, name, 302.0, 5.2,
        );
    }
}

fn dcs_vocal_rider_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 280.0);
    dcs_frame(&painter, c, 280.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS VOCAL RIDER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "AUTOMATIC LEVEL RIDER",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 200.0, vu_l, vu_r);
    let rider_gain = w.plugin.as_ref().map_or(0.0, |plugin| plugin.rider_gain());
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        54.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "RIDER GAIN",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        90.0,
        Align2::RIGHT_CENTER,
        &format!("{rider_gain:+.1} dB"),
        8.6,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 78.0, 5, "POWER", 116.0, 4.4,
    );
    let knobs = [
        (0usize, 64.0f32, "Target"),
        (1, 158.0, "Speed"),
        (2, 252.0, "Max Gain"),
        (3, 346.0, "Gate"),
        (4, 440.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 190.0, 16.0, 21.0, name, 222.0, 5.2,
        );
    }
}

fn dcs_deplosive_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 290.0);
    dcs_frame(&painter, c, 290.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS DEPLOSIVE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "PLOSIVE / BREATH CONTROL",
        4.8,
        DCS_MUTED,
    );
    dcs_gr_meter(ui, w, c, &painter, 36.0, 56.0, 250.0, 12.0);
    dcs_output_meter(c, &painter, 48.0, 84.0, 228.0, vu_l, vu_r);
    dcs_toggle(
        ui, w, info, c, &painter, 476.0, 64.0, 5, "POWER", 100.0, 4.4,
    );
    let knobs = [
        (0usize, 66.0f32, "Frequency"),
        (1, 164.0, "Threshold"),
        (2, 262.0, "Depth"),
        (3, 360.0, "Q"),
        (4, 458.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 196.0, 17.0, 22.0, name, 228.0, 5.2,
        );
    }
}

fn dcs_ensemble_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 340.0);
    dcs_frame(&painter, c, 340.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS ENSEMBLE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "MULTI-VOICE STEREO CHORUS",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 200.0, vu_l, vu_r);
    let rate = w.values.get(0).copied().unwrap_or(0.4);
    let voices_idx = w
        .values
        .get(2)
        .copied()
        .unwrap_or(3.0)
        .round()
        .clamp(0.0, 3.0) as usize;
    let voice_labels = ["2 VOICES", "4 VOICES", "6 VOICES", "8 VOICES"];
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        46.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "VOICES / RATE",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        86.0,
        Align2::RIGHT_CENTER,
        &format!("{} · {:.2} Hz", voice_labels[voices_idx], rate),
        6.0,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 74.0, 7, "POWER", 112.0, 4.4,
    );
    let row1 = [
        (0usize, 74.0f32, "Rate"),
        (1, 186.0, "Depth"),
        (2, 298.0, "Voices"),
        (3, 410.0, "Width"),
    ];
    for (index, x, name) in row1 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 166.0, 17.0, 22.0, name, 198.0, 5.2,
        );
    }
    let row2 = [
        (4usize, 130.0f32, "Tone"),
        (5, 260.0, "Mix"),
        (6, 390.0, "Output"),
    ];
    for (index, x, name) in row2 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 268.0, 17.0, 22.0, name, 300.0, 5.2,
        );
    }
}

fn dcs_stereo_delay_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 360.0);
    dcs_frame(&painter, c, 360.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS STEREO DELAY",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "DUAL-CHANNEL DELAY",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 200.0, vu_l, vu_r);
    let time_l = w.values.get(0).copied().unwrap_or(250.0);
    let time_r = w.values.get(1).copied().unwrap_or(375.0);
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        46.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "DELAY TIME",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        86.0,
        Align2::RIGHT_CENTER,
        &format!("L {time_l:.0} · R {time_r:.0} ms"),
        5.8,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 74.0, 9, "POWER", 112.0, 4.4,
    );
    let row1 = [
        (0usize, 70.0f32, "Time L"),
        (1, 170.0, "Time R"),
        (2, 270.0, "Feedback"),
        (3, 370.0, "Cross"),
        (4, 470.0, "Low Cut"),
    ];
    for (index, x, name) in row1 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 168.0, 16.0, 21.0, name, 200.0, 5.2,
        );
    }
    let row2 = [
        (5usize, 125.0f32, "High Cut"),
        (6, 235.0, "Mod"),
        (7, 345.0, "Mix"),
        (8, 455.0, "Output"),
    ];
    for (index, x, name) in row2 {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 272.0, 16.0, 21.0, name, 304.0, 5.2,
        );
    }
}

fn dcs_imager_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    vu_l: f32,
    vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 300.0);
    dcs_frame(&painter, c, 300.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS STEREO IMAGER",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "THREE-BAND WIDTH / MONO BASS",
        4.8,
        DCS_MUTED,
    );
    dcs_output_meter(c, &painter, 56.0, 64.0, 200.0, vu_l, vu_r);
    let bass_mono = w.values.get(3).copied().unwrap_or(120.0);
    hw_box(
        &painter,
        c,
        286.0,
        54.0,
        168.0,
        46.0,
        2.0,
        Color32::from_rgb(15, 22, 29),
        Some((Color32::from_rgb(96, 126, 146), 0.9)),
    );
    dcs_label(
        &painter,
        c,
        296.0,
        68.0,
        Align2::LEFT_CENTER,
        "MONO BASS",
        4.6,
        DCS_MUTED,
    );
    dcs_label(
        &painter,
        c,
        444.0,
        86.0,
        Align2::RIGHT_CENTER,
        &format!("{bass_mono:.0} Hz"),
        6.4,
        DCS_VALUE,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 484.0, 74.0, 5, "POWER", 112.0, 4.4,
    );
    let knobs = [
        (0usize, 66.0f32, "Low Width"),
        (1, 164.0, "Mid Width"),
        (2, 262.0, "High Width"),
        (3, 360.0, "Mono Bass"),
        (4, 458.0, "Output"),
    ];
    for (index, x, name) in knobs {
        dcs_knob(
            ui, w, info, c, &painter, index, x, 196.0, 17.0, 22.0, name, 228.0, 5.2,
        );
    }
}

fn dcs_spectrogram_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    _vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 400.0);
    dcs_frame(&painter, c, 400.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS SPECTROGRAM",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "SCROLLING 48-BAND WATERFALL",
        4.8,
        DCS_MUTED,
    );
    let history = w
        .plugin
        .as_ref()
        .map_or_else(Vec::new, |plugin| plugin.spectrogram());
    let box_x = 26.0;
    let box_y = 54.0;
    let box_w = 468.0;
    let box_h = 244.0;
    hw_box(
        &painter,
        c,
        box_x,
        box_y,
        box_w,
        box_h,
        3.0,
        Color32::from_rgb(8, 12, 18),
        Some((Color32::from_rgb(96, 126, 146), 1.0)),
    );
    let cols = 64usize;
    let rows = 48usize;
    if history.len() >= cols * rows {
        let col_w = box_w / cols as f32;
        let row_h = box_h / (rows / 2) as f32;
        for col in 0..cols {
            for pair in 0..(rows / 2) {
                let b0 = pair * 2;
                let v = ((history[col * rows + b0] + history[col * rows + b0 + 1]) * 0.5)
                    .clamp(0.0, 1.0);
                if v <= 0.02 {
                    continue;
                }
                let color = if v > 0.82 {
                    Color32::from_rgb(246, 92, 64)
                } else if v > 0.62 {
                    Color32::from_rgb(246, 198, 86)
                } else if v > 0.38 {
                    Color32::from_rgb(86, 206, 226)
                } else {
                    Color32::from_rgb(34, 92, 152)
                };
                let x = box_x + col as f32 * col_w;
                let y = box_y + box_h - (pair + 1) as f32 * row_h;
                painter.rect_filled(c.rect(x, y, col_w - 0.4, row_h + 0.4), 0.0, color);
            }
        }
    }
    for line in 1..4 {
        let y = box_y + box_h * line as f32 / 4.0;
        hw_line(
            &painter,
            c,
            box_x + 2.0,
            y,
            box_x + box_w - 2.0,
            y,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 42),
        );
    }
    let labels = [
        ("20", 0.0f32),
        ("100", 0.24),
        ("500", 0.47),
        ("1k", 0.60),
        ("4k", 0.80),
        ("16k", 1.0),
    ];
    for (label, t) in labels {
        let x = box_x + (box_w - 8.0) * t + 4.0;
        dcs_label(
            &painter,
            c,
            x,
            box_y + box_h + 10.0,
            Align2::CENTER_CENTER,
            label,
            4.6,
            DCS_MUTED,
        );
    }
    dcs_knob(
        ui, w, info, c, &painter, 0, 96.0, 342.0, 15.0, 20.0, "Decay", 372.0, 5.2,
    );
    dcs_knob(
        ui, w, info, c, &painter, 1, 216.0, 342.0, 15.0, 20.0, "Gain", 372.0, 5.2,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 340.0, 340.0, 2, "POWER", 376.0, 4.4,
    );
}

fn dcs_oscilloscope_ui(
    ui: &mut egui::Ui,
    w: &mut StockEditorWindow,
    info: &'static StockPluginInfo,
    width: f32,
    _vu_l: f32,
    _vu_r: f32,
) {
    let (_rect, c, painter) = hw_begin_face_studio(ui, width, 400.0);
    dcs_frame(&painter, c, 400.0);
    dcs_label(
        &painter,
        c,
        28.0,
        22.0,
        Align2::LEFT_CENTER,
        "DCS OSCILLOSCOPE",
        8.2,
        DCS_TEXT,
    );
    dcs_label(
        &painter,
        c,
        28.0,
        36.0,
        Align2::LEFT_CENTER,
        "WAVEFORM MONITOR",
        4.8,
        DCS_MUTED,
    );
    let wave = w
        .plugin
        .as_ref()
        .map_or_else(Vec::new, |plugin| plugin.waveform());
    let box_x = 26.0;
    let box_y = 54.0;
    let box_w = 468.0;
    let box_h = 244.0;
    hw_box(
        &painter,
        c,
        box_x,
        box_y,
        box_w,
        box_h,
        3.0,
        Color32::from_rgb(10, 18, 14),
        Some((Color32::from_rgb(96, 126, 146), 1.0)),
    );
    for line in 1..8 {
        let y = box_y + box_h * line as f32 / 8.0;
        hw_line(
            &painter,
            c,
            box_x + 2.0,
            y,
            box_x + box_w - 2.0,
            y,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 34),
        );
    }
    for line in 1..10 {
        let x = box_x + box_w * line as f32 / 10.0;
        hw_line(
            &painter,
            c,
            x,
            box_y + 2.0,
            x,
            box_y + box_h - 2.0,
            0.7,
            Color32::from_rgba_unmultiplied(150, 205, 225, 34),
        );
    }
    hw_line(
        &painter,
        c,
        box_x + 2.0,
        box_y + box_h * 0.5,
        box_x + box_w - 2.0,
        box_y + box_h * 0.5,
        0.9,
        Color32::from_rgba_unmultiplied(120, 226, 250, 110),
    );
    let time_ms = w.values.get(0).copied().unwrap_or(5.0).clamp(1.0, 20.0);
    let gain = w.values.get(1).copied().unwrap_or(50.0).clamp(0.0, 100.0) / 100.0;
    let scale = 0.25 + gain * 2.75;
    let want = ((time_ms * 0.001 * 48_000.0) as usize).clamp(48, wave.len().max(1));
    if wave.len() >= 2 {
        let n = want.min(wave.len());
        let start = wave.len() - n;
        let mut points = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / (n - 1).max(1) as f32;
            let x = box_x + 4.0 + t * (box_w - 8.0);
            let sample = (wave[start + i] * scale).clamp(-1.0, 1.0);
            let y = box_y + box_h * 0.5 - sample * (box_h * 0.44);
            points.push(c.p(x, y));
        }
        painter.add(egui::Shape::line(
            points,
            Stroke::new(c.stroke(1.5), Color32::from_rgb(120, 236, 160)),
        ));
    }
    dcs_knob(
        ui, w, info, c, &painter, 0, 96.0, 342.0, 15.0, 20.0, "Time", 372.0, 5.2,
    );
    dcs_knob(
        ui, w, info, c, &painter, 1, 216.0, 342.0, 15.0, 20.0, "Gain", 372.0, 5.2,
    );
    dcs_toggle(
        ui, w, info, c, &painter, 340.0, 340.0, 2, "POWER", 376.0, 4.4,
    );
}
