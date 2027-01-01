use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Image,
    Layout, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextWrapMode,
    Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};

pub const TEXT: Color32 = Color32::from_rgb(221, 235, 245);
pub const SOFT: Color32 = Color32::from_rgb(195, 200, 209);
pub const MUTED: Color32 = Color32::from_rgb(156, 164, 176);
pub const FAINT: Color32 = Color32::from_rgb(132, 140, 153);
pub const EDGE: Color32 = Color32::from_rgb(58, 59, 60);
pub const ACCENT: Color32 = Color32::from_rgb(186, 255, 229);
pub const ON_ACCENT: Color32 = Color32::from_rgb(18, 38, 32);
pub const SUCCESS: Color32 = Color32::from_rgb(186, 255, 229);
pub const WARN: Color32 = Color32::from_rgb(255, 218, 161);
pub const DANGER: Color32 = Color32::from_rgb(255, 167, 167);

const SEMIBOLD: &str = "Lunareth SemiBold";

pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

pub fn style(ctx: &egui::Context) {
    let fonts_dir =
        std::env::var_os("WINDIR").map(|windows| std::path::PathBuf::from(windows).join("Fonts"));
    let read_font = |name: &str| {
        fonts_dir
            .as_ref()
            .and_then(|dir| std::fs::read(dir.join(name)).ok())
    };
    let mut fonts = FontDefinitions::default();
    let mut proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(font) = read_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("Segoe UI".into(), Arc::new(FontData::from_owned(font)));
        proportional.insert(0, "Segoe UI".into());
    }
    let mut semibold_chain = proportional.clone();
    if let Some(font) = read_font("seguisb.ttf") {
        fonts.font_data.insert(
            "Segoe UI Semibold".into(),
            Arc::new(FontData::from_owned(font)),
        );
        semibold_chain.insert(0, "Segoe UI Semibold".into());
    }
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold_chain);
    ctx.set_fonts(fonts);

    let mut value = (*ctx.global_style()).clone();
    value.visuals = egui::Visuals::dark();
    value.visuals.override_text_color = Some(TEXT);
    value.visuals.panel_fill = Color32::TRANSPARENT;
    value.visuals.window_fill = Color32::from_rgb(31, 34, 40);
    value.visuals.window_stroke = Stroke::new(1.0, EDGE);
    value.visuals.extreme_bg_color = Color32::from_rgb(20, 22, 27);
    value.visuals.faint_bg_color = Color32::from_rgb(30, 33, 39);
    value.visuals.hyperlink_color = ACCENT;
    value.visuals.selection.bg_fill = Color32::from_rgb(44, 76, 65);
    value.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    value.visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(34, 37, 44);
    value.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, EDGE);
    value.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, SOFT);
    value.visuals.widgets.inactive.bg_fill = Color32::from_rgb(40, 43, 50);
    value.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 43, 50);
    value.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, EDGE);
    value.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    value.visuals.widgets.hovered.bg_fill = Color32::from_rgb(54, 55, 56);
    value.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 55, 56);
    value.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(92, 116, 108));
    value.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    value.visuals.widgets.active.bg_fill = Color32::from_rgb(43, 56, 51);
    value.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(43, 56, 51);
    value.visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    value.visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    value.visuals.widgets.open.bg_fill = Color32::from_rgb(50, 51, 52);
    value.visuals.widgets.open.weak_bg_fill = Color32::from_rgb(50, 51, 52);
    value.visuals.widgets.open.bg_stroke = Stroke::new(1.0, Color32::from_rgb(92, 116, 108));
    value.visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
    value.visuals.slider_trailing_fill = true;
    value.spacing.item_spacing = vec2(10.0, 10.0);
    value.spacing.button_padding = vec2(12.0, 7.0);
    value.spacing.slider_width = 120.0;
    value.spacing.interact_size.y = 32.0;
    ctx.set_global_style(value);
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub fn text(painter: &Painter, at: Pos2, align: Align2, label: &str, size: f32, color: Color32) {
    text_family(
        painter,
        at,
        align,
        label,
        size,
        color,
        FontFamily::Proportional,
    );
}

pub fn text_family(
    painter: &Painter,
    at: Pos2,
    align: Align2,
    label: &str,
    size: f32,
    color: Color32,
    family: FontFamily,
) {
    painter.text(at, align, label, FontId::new(size, family), color);
}

pub fn text_sb(painter: &Painter, at: Pos2, align: Align2, label: &str, size: f32, color: Color32) {
    text_family(painter, at, align, label, size, color, semibold());
}

fn clipped_text_family(
    painter: &Painter,
    r: Rect,
    label: &str,
    size: f32,
    color: Color32,
    family: FontFamily,
) {
    let galley = painter.layout_job(egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: r.width().max(1.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        },
        ..egui::text::LayoutJob::simple_singleline(label.into(), FontId::new(size, family), color)
    });
    painter.galley(
        pos2(r.left(), r.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

pub fn clipped_text(painter: &Painter, r: Rect, label: &str, size: f32, color: Color32) {
    clipped_text_family(painter, r, label, size, color, FontFamily::Proportional);
}

pub fn clipped_text_sb(painter: &Painter, r: Rect, label: &str, size: f32, color: Color32) {
    clipped_text_family(painter, r, label, size, color, semibold());
}

pub fn background(p: &Painter, r: Rect, nav: Rect, inspector: Rect, header: Rect) {
    p.rect_filled(r, 0.0, Color32::from_rgb(23, 25, 29));
    p.rect_filled(nav, 0.0, Color32::from_rgb(28, 30, 35));
    p.rect_filled(header, 0.0, Color32::from_rgb(29, 31, 36));
    let divider = Stroke::new(1.0, EDGE);
    p.line_segment([header.left_bottom(), header.right_bottom()], divider);
    p.line_segment([nav.right_top(), nav.right_bottom()], divider);
    if inspector.width() > 0.0 {
        p.rect_filled(inspector, 0.0, Color32::from_rgb(28, 30, 35));
        p.line_segment([inspector.left_top(), inspector.left_bottom()], divider);
    }
}

pub fn soft_shadow(p: &Painter, r: Rect, radius: u8) {
    p.rect_filled(r.translate(vec2(0.0, 2.0)), radius, Color32::from_black_alpha(18));
}

pub fn panel(p: &Painter, r: Rect, radius: u8) {
    p.rect(
        r,
        radius,
        Color32::from_rgba_unmultiplied(32, 35, 41, 255),
        Stroke::new(1.0, EDGE),
        StrokeKind::Inside,
    );
}

pub fn glass(p: &Painter, r: Rect, radius: u8) {
    p.rect(
        r,
        radius,
        Color32::from_white_alpha(7),
        Stroke::new(1.0, Color32::from_white_alpha(18)),
        StrokeKind::Inside,
    );
}

pub fn accent_fill(p: &Painter, r: Rect, radius: u8, quiet: bool) {
    let fill = if quiet { Color32::from_rgb(42, 62, 55) } else { ACCENT };
    p.rect_filled(r, radius.min(7), fill);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Selected,
    Neutral,
    Ghost,
    Danger,
}

pub fn button(ui: &mut Ui, r: Rect, label: &str, symbol: Option<&str>, tone: Tone) -> Response {
    let response = ui.interact(
        r,
        ui.scope_id().with(("button", label, symbol, tone as u8)),
        Sense::click(),
    );
    let accessible = if label.is_empty() {
        match symbol.unwrap_or_default() {
            "win_minimize" => "Minimize",
            "win_maximize" => "Maximize",
            "win_restore" => "Restore",
            "win_close" => "Close",
            "more_dots" => "Wallpaper options",
            "star_filled" => "Remove from Favorites",
            "star_outline" => "Add to Favorites",
            "play" => "Resume wallpaper",
            "pause" => "Pause wallpaper",
            "next" => "Next wallpaper",
            "sort" => "Sort wallpapers",
            "volume_high" => "Mute wallpaper",
            "volume_mute" => "Unmute wallpaper",
            "shuffle" => "Shuffle",
            "reset" => "Reset",
            "external" => "Open link",
            _ => "",
        }
    } else {
        label
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, accessible));
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        0.10,
    );
    let radius = if r.height() >= 36.0 { 10 } else { 8 };
    let p = ui.painter();
    match tone {
        Tone::Primary => {
            accent_fill(p, r, radius, false);
            if hover > 0.0 {
                p.rect_filled(r, radius, Color32::from_white_alpha((hover * 28.0) as u8));
            }
        }
        Tone::Selected => {
            accent_fill(p, r, radius, true);
            if hover > 0.0 {
                p.rect_filled(r, radius, Color32::from_white_alpha((hover * 22.0) as u8));
            }
        }
        Tone::Neutral => {
            if hover > 0.0 {
                p.rect(
                    r,
                    radius,
                    Color32::from_white_alpha(18 + (hover * 22.0) as u8),
                    Stroke::new(1.0, Color32::from_white_alpha(42)),
                    StrokeKind::Inside,
                );
            } else {
                panel(p, r, radius);
            }
        }
        Tone::Ghost => {
            if hover > 0.0 {
                p.rect_filled(r, radius, Color32::from_white_alpha((hover * 16.0) as u8));
                if response.has_focus() {
                    p.rect_stroke(
                        r,
                        radius,
                        Stroke::new(1.0, Color32::from_white_alpha(50)),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        Tone::Danger => {
            p.rect_filled(r, radius, Color32::from_rgb(208, 68, 92));
            if hover > 0.0 {
                p.rect_filled(r, radius, Color32::from_white_alpha((hover * 26.0) as u8));
            }
        }
    }
    let fg = match tone {
        Tone::Primary => ON_ACCENT,
        Tone::Danger => Color32::WHITE,
        _ => TEXT,
    };
    let size = if r.height() < 30.0 { 11.5 } else { 12.8 };
    let icon_size = if label.is_empty() { 17.0 } else { 15.0 };
    if let Some(symbol) = symbol {
        let text_width = if label.is_empty() {
            0.0
        } else {
            p.layout_no_wrap(label.to_string(), FontId::new(size, semibold()), fg)
                .size()
                .x
        };
        let gap = if label.is_empty() { 0.0 } else { 7.0 };
        let width = icon_size + gap + text_width;
        let x = r.center().x - width / 2.0;
        icon_tinted(
            ui,
            Rect::from_center_size(
                pos2(x + icon_size / 2.0, r.center().y),
                Vec2::splat(icon_size),
            ),
            symbol,
            Some(fg),
        );
        if !label.is_empty() {
            text_family(
                p,
                pos2(x + icon_size + gap, r.center().y),
                Align2::LEFT_CENTER,
                label,
                size,
                fg,
                semibold(),
            );
        }
    } else {
        text_family(
            p,
            r.center(),
            Align2::CENTER_CENTER,
            label,
            size,
            fg,
            semibold(),
        );
    }
    response
}

pub fn window_control(ui: &mut Ui, r: Rect, symbol: &str, close: bool) -> Response {
    let response = ui.interact(r, ui.scope_id().with(("window", symbol)), Sense::click());
    let tip = match symbol {
        "win_minimize" => "Minimize",
        "win_maximize" => "Maximize",
        "win_restore" => "Restore",
        _ => "Close",
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.10);
    if hover > 0.0 {
        let fill = if close {
            Color32::from_rgba_unmultiplied(214, 62, 86, (hover * 235.0) as u8)
        } else {
            Color32::from_white_alpha((hover * 18.0) as u8)
        };
        ui.painter().rect_filled(r.shrink(3.0), 8, fill);
    }
    icon(
        ui,
        Rect::from_center_size(r.center(), Vec2::splat(15.0)),
        symbol,
    );
    response
}

pub fn navigation(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    symbol: &str,
    active: bool,
    badge: Option<&str>,
) -> Response {
    let response = ui.interact(r, ui.scope_id().with(("navigation", label)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
        0.12,
    );
    let p = ui.painter();
    if active {
        accent_fill(p, r, 6, true);
        p.rect_filled(
            rect(r.left(), r.top() + 10.0, 3.0, r.height() - 20.0),
            2,
            Color32::from_rgb(186, 255, 229),
        );
    } else if hover > 0.0 {
        p.rect_filled(r, 6, Color32::from_white_alpha((hover * 12.0) as u8));
    }
    icon_tinted(
        ui,
        rect(r.left() + 16.0, r.center().y - 9.0, 18.0, 18.0),
        symbol,
        if active {
            Some(Color32::from_rgb(221, 235, 245))
        } else {
            None
        },
    );
    let label_color = if active {
        Color32::WHITE
    } else if response.hovered() {
        TEXT
    } else {
        SOFT
    };
    text_family(
        p,
        pos2(r.left() + 44.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        13.8,
        label_color,
        if active {
            semibold()
        } else {
            FontFamily::Proportional
        },
    );
    if let Some(badge) = badge {
        let bw = p
            .layout_no_wrap(badge.into(), FontId::new(10.2, semibold()), SOFT)
            .size()
            .x
            + 14.0;
        let br = rect(r.right() - 10.0 - bw, r.center().y - 9.0, bw, 18.0);
        p.rect_filled(
            br,
            9,
            if active {
                Color32::from_white_alpha(40)
            } else {
                Color32::from_white_alpha(14)
            },
        );
        text_family(
            p,
            br.center(),
            Align2::CENTER_CENTER,
            badge,
            10.2,
            if active { Color32::WHITE } else { SOFT },
            semibold(),
        );
    }
    response
}

pub fn tag(ui: &mut Ui, at: Pos2, label: &str, size: f32) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::new(size, semibold()), SOFT)
        .size()
        .x
        + 16.0;
    let r = rect(at.x, at.y, width, 22.0);
    ui.painter().rect(
        r,
        7,
        Color32::from_white_alpha(8),
        Stroke::new(1.0, Color32::from_white_alpha(14)),
        StrokeKind::Inside,
    );
    text_family(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        label,
        size,
        SOFT,
        semibold(),
    );
    width + 6.0
}

pub fn active(p: &Painter, at: Pos2) {
    let r = rect(at.x, at.y, 64.0, 23.0);
    p.rect(
        r,
        11,
        Color32::from_rgba_unmultiplied(6, 32, 27, 226),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(186, 255, 229, 150)),
        StrokeKind::Inside,
    );
    p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.2, SUCCESS);
    text_family(
        p,
        pos2(r.left() + 21.0, r.center().y),
        Align2::LEFT_CENTER,
        "Active",
        11.0,
        Color32::from_rgb(214, 255, 242),
        semibold(),
    );
}

pub fn toggle(ui: &mut Ui, r: Rect, key: &str, selected: bool) -> Response {
    let id = ui.scope_id().with(("toggle", key));
    let response = ui.interact(r, id, Sense::click());
    let animation = ui
        .ctx()
        .animate_bool_with_time(id.with("position"), selected, 0.16);
    let off = Color32::from_rgb(45, 48, 52);
    let on = Color32::from_rgb(93, 168, 142);
    let fill = egui::lerp(egui::Rgba::from(off)..=egui::Rgba::from(on), animation);
    let radius = (r.height() * 0.5) as u8;
    ui.painter().rect(
        r,
        radius,
        Color32::from(fill),
        Stroke::new(
            1.0,
            if response.hovered() || response.has_focus() {
                Color32::from_white_alpha(84)
            } else {
                Color32::from_white_alpha(24)
            },
        ),
        StrokeKind::Inside,
    );
    let knob = (r.height() * 0.5 - 2.5).max(3.0);
    ui.painter().circle_filled(
        pos2(
            r.left() + r.height() * 0.5 + (r.width() - r.height()) * animation,
            r.center().y,
        ),
        knob,
        Color32::from_rgb(246, 251, 255),
    );
    response
}

pub fn slider(
    ui: &mut Ui,
    r: Rect,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    key: &str,
    label: &str,
) -> Response {
    let id = ui.scope_id().with(("slider", key));
    let response = ui.interact(r, id, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, label));
    let lo = *range.start();
    let hi = *range.end();
    let track = Rect::from_min_max(
        pos2(r.left() + 7.0, r.center().y - 3.0),
        pos2(r.right() - 7.0, r.center().y + 3.0),
    );
    if (response.dragged() || response.clicked() || response.is_pointer_button_down_on())
        && let Some(pos) = response.interact_pointer_pos()
        && hi > lo
    {
        let t = ((pos.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
        let raw = lo + (hi - lo) * t;
        let snapped = if hi - lo >= 20.0 {
            raw.round()
        } else {
            (raw * 100.0).round() / 100.0
        };
        *value = snapped.clamp(lo, hi);
    }
    let t = if hi > lo {
        ((*value - lo) / (hi - lo)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let p = ui.painter();
    p.rect_filled(track, 3, Color32::from_rgb(38, 43, 43));
    if t > 0.0 {
        let fill = Rect::from_min_max(
            track.min,
            pos2(track.left() + track.width() * t, track.bottom()),
        );
        accent_fill(p, fill, 3, false);
    }
    let knob_x = track.left() + track.width() * t;
    let active = response.hovered() || response.dragged() || response.has_focus();
    if active {
        p.circle_filled(
            pos2(knob_x, r.center().y),
            11.0,
            Color32::from_rgba_unmultiplied(186, 255, 229, 42),
        );
    }
    let knob = if response.dragged() { 6.4 } else { 5.4 };
    p.circle_filled(
        pos2(knob_x, r.center().y),
        knob,
        Color32::from_rgb(242, 249, 255),
    );
    if active {
        p.circle_stroke(pos2(knob_x, r.center().y), knob, Stroke::new(1.5, ACCENT));
    }
    response
}

pub fn progress(p: &Painter, r: Rect, fraction: f32) {
    let radius = (r.height() * 0.5) as u8;
    p.rect_filled(r, radius, Color32::from_rgb(38, 43, 43));
    let t = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if t > 0.0 {
        let fill = rect(
            r.left(),
            r.top(),
            (r.width() * t).max(r.height()),
            r.height(),
        );
        accent_fill(p, fill, radius, false);
    }
}

pub fn spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32) {
    let time = ui.input(|i| i.time) as f32;
    let start = time * 3.6;
    let mut points = Vec::with_capacity(18);
    for step in 0..=16 {
        let angle = start + step as f32 / 16.0 * std::f32::consts::PI * 1.45;
        points.push(pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    ui.painter()
        .add(Shape::line(points, Stroke::new(2.0, color)));
}

pub fn mask_top_corners(p: &Painter, r: Rect, radius: f32, color: Color32) {
    let steps = 12;
    let mut mesh = Mesh::default();
    // Top-left corner: fan from the square corner to the rounded edge.
    mesh.colored_vertex(pos2(r.left(), r.top()), color);
    for step in 0..=steps {
        let angle = std::f32::consts::PI + step as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
        mesh.colored_vertex(
            pos2(
                r.left() + radius + radius * angle.cos(),
                r.top() + radius + radius * angle.sin(),
            ),
            color,
        );
    }
    for step in 0..steps {
        mesh.add_triangle(0, 1 + step as u32, 2 + step as u32);
    }
    // Top-right corner.
    let offset = mesh.vertices.len() as u32;
    mesh.colored_vertex(pos2(r.right(), r.top()), color);
    for step in 0..=steps {
        let angle =
            std::f32::consts::PI * 1.5 + step as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
        mesh.colored_vertex(
            pos2(
                r.right() - radius + radius * angle.cos(),
                r.top() + radius + radius * angle.sin(),
            ),
            color,
        );
    }
    for step in 0..steps {
        mesh.add_triangle(offset, offset + 1 + step as u32, offset + 2 + step as u32);
    }
    p.add(Shape::mesh(mesh));
}

pub fn child(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(r));
    child.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
    child
}

pub fn icon(ui: &Ui, r: Rect, name: &str) {
    icon_tinted(ui, r, name, None);
}

pub fn icon_tinted(ui: &Ui, r: Rect, name: &str, tint: Option<Color32>) {
    if name == "more_dots" {
        // Draw the ellipsis directly: zero-length SVG segments render inconsistently at small sizes.
        let color = tint.unwrap_or(TEXT);
        let radius = (r.height() * 0.085).max(1.0);
        let step = r.width() * 0.24;
        for offset in [-step, 0.0, step] {
            ui.painter()
                .circle_filled(pos2(r.center().x + offset, r.center().y), radius, color);
        }
        return;
    }
    let bytes: &'static [u8] = match name {
        "mark" => include_bytes!("../../../assets/brand/lunareth_mark.svg"),
        "library" => include_bytes!("../../../assets/icons/library.svg"),
        "shaders" => include_bytes!("../../../assets/icons/shaders.svg"),
        "gaming" => include_bytes!("../../../assets/icons/gaming.svg"),
        "audio" => include_bytes!("../../../assets/icons/audio.svg"),
        "displays" => include_bytes!("../../../assets/icons/displays.svg"),
        "settings" => include_bytes!("../../../assets/icons/settings.svg"),
        "play" => include_bytes!("../../../assets/icons/play.svg"),
        "pause" => include_bytes!("../../../assets/icons/pause.svg"),
        "next" => include_bytes!("../../../assets/icons/next.svg"),
        "sort" => include_bytes!("../../../assets/icons/sort.svg"),
        "shuffle" => include_bytes!("../../../assets/icons/shuffle.svg"),
        "reset" => include_bytes!("../../../assets/icons/reset.svg"),
        "external" => include_bytes!("../../../assets/icons/external.svg"),
        "info" => include_bytes!("../../../assets/icons/info.svg"),
        "edit" => include_bytes!("../../../assets/icons/edit.svg"),
        "volume_high" => include_bytes!("../../../assets/icons/volume_high.svg"),
        "volume_mute" => include_bytes!("../../../assets/icons/volume_mute.svg"),
        "plus" => include_bytes!("../../../assets/icons/plus.svg"),
        "search" => include_bytes!("../../../assets/icons/search.svg"),
        "star_outline" => include_bytes!("../../../assets/icons/star_outline.svg"),
        "star_filled" => include_bytes!("../../../assets/icons/star_filled.svg"),
        "more_dots" => include_bytes!("../../../assets/icons/more_dots.svg"),
        "folder_open" => include_bytes!("../../../assets/icons/folder_open.svg"),
        "trash" => include_bytes!("../../../assets/icons/trash.svg"),
        "check" => include_bytes!("../../../assets/icons/check.svg"),
        "chevron_down" => include_bytes!("../../../assets/icons/chevron_down.svg"),
        "win_minimize" => include_bytes!("../../../assets/icons/win_minimize.svg"),
        "win_maximize" => include_bytes!("../../../assets/icons/win_maximize.svg"),
        "win_restore" => include_bytes!("../../../assets/icons/win_restore.svg"),
        "win_close" => include_bytes!("../../../assets/icons/win_close.svg"),
        "battery" => include_bytes!("../../../assets/icons/battery.svg"),
        "bolt" => include_bytes!("../../../assets/icons/bolt.svg"),
        _ => return,
    };
    let mut image = Image::from_bytes(format!("bytes://lunareth-{name}.svg"), bytes);
    if let Some(tint) = tint {
        image = image.tint(tint);
    }
    image.paint_at(ui, r);
}

pub fn drag_region(ui: &mut Ui, r: Rect) -> Response {
    let drag = ui.interact(r, ui.scope_id().with("caption"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    drag
}
