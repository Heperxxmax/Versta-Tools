use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};

pub const INK: Color32 = Color32::from_gray(247);
pub const MUTED: Color32 = Color32::from_gray(189);
pub const ELEVATED: Color32 = Color32::from_gray(12);
pub const PANEL: Color32 = Color32::from_gray(20);
pub const FIELD: Color32 = Color32::from_gray(10);
pub const LINE: Color32 = Color32::from_gray(38);
pub const BORDER: Color32 = Color32::from_gray(61);
pub const HOVER: Color32 = Color32::from_gray(31);
pub const ACCENT: Color32 = Color32::from_rgb(217, 206, 187);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(232, 222, 206);
pub const SELECTION: Color32 = Color32::from_gray(46);
pub const SUCCESS: Color32 = Color32::from_rgb(163, 201, 168);
pub const DANGER: Color32 = Color32::from_rgb(242, 139, 127);
pub const DARK: Color32 = Color32::from_gray(10);

pub const SELECTED_CARD: Color32 = SELECTION;

pub fn dialog_modal(id: egui::Id, area: egui::Area, opacity: f32) -> egui::Modal {
    egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::from_black_alpha((158.0 * opacity) as u8))
        .frame(
            egui::Frame::new()
                .fill(PANEL.gamma_multiply(opacity))
                .corner_radius(18)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 30],
                    blur: 80,
                    spread: 0,
                    color: Color32::from_black_alpha((140.0 * opacity) as u8),
                }),
        )
}

pub fn section() -> egui::Frame {
    egui::Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(12)
}

pub fn section_title(ui: &mut egui::Ui, icon: Icon, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), Sense::hover());
        glyph(ui.painter(), icon, rect.center(), 6.0, MUTED);
        ui.label(
            egui::RichText::new(label)
                .font(heading(13.0))
                .color(ACCENT),
        );
    });
    ui.add_space(9.0);
}

pub fn overlay_surface() -> Color32 {
    HOVER.gamma_multiply(0.84)
}

// CSS cubic-bezier, shared with the SFTP motion curves.
pub fn motion(t: f32, points: [f32; 4]) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let sample = |u: f32, a: f32, b: f32| {
        let inverse = 1.0 - u;
        3.0 * inverse * inverse * u * a + 3.0 * inverse * u * u * b + u * u * u
    };
    let [x1, y1, x2, y2] = points;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..14 {
        let mid = (low + high) * 0.5;
        if sample(mid, x1, x2) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    sample((low + high) * 0.5, y1, y2)
}

pub fn tab_easing(t: f32) -> f32 {
    motion(t, [0.22, 1.0, 0.36, 1.0])
}

pub fn ease_out(t: f32) -> f32 {
    motion(t, [0.0, 0.0, 0.58, 1.0])
}

pub fn terminal_mark(painter: &Painter, center: Pos2, height: f32) {
    let point = |x: f32, y: f32| center + egui::vec2(x - 48.5, y - 46.5) * (height / 51.0);
    for part in [
        [(20., 21.), (51., 46.), (34., 46.), (20., 35.)],
        [(20., 57.), (34., 46.), (51., 46.), (20., 71.)],
        [(46., 62.), (77., 62.), (77., 72.), (42., 72.)],
    ] {
        painter.add(egui::Shape::convex_polygon(
            part.into_iter().map(|(x, y)| point(x, y)).collect(),
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}

pub fn set_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Static Latin and Cyrillic instances of the same Onest font used in SFTP.
    for (weight, latin, cyrillic) in [
        (
            "400",
            include_bytes!("../fonts/Onest-Latin.ttf").as_slice(),
            include_bytes!("../fonts/Onest.ttf").as_slice(),
        ),
        (
            "600",
            include_bytes!("../fonts/Onest-Latin-Action.ttf").as_slice(),
            include_bytes!("../fonts/Onest-Action.ttf").as_slice(),
        ),
        (
            "650",
            include_bytes!("../fonts/Onest-Latin-Semibold.ttf").as_slice(),
            include_bytes!("../fonts/Onest-Semibold.ttf").as_slice(),
        ),
    ] {
        let latin_name = format!("Onest Latin {weight}");
        let cyrillic_name = format!("Onest Cyrillic {weight}");
        fonts.font_data.insert(
            latin_name.clone(),
            egui::FontData::from_static(latin).into(),
        );
        fonts.font_data.insert(
            cyrillic_name.clone(),
            egui::FontData::from_static(cyrillic).into(),
        );
        let family = if weight == "400" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(weight.into())
        };
        fonts
            .families
            .entry(family)
            .or_default()
            .splice(..0, [latin_name, cyrillic_name]);
    }
    fonts.font_data.insert(
        "Syne heading".into(),
        egui::FontData::from_static(include_bytes!("../fonts/Syne-Semibold.ttf")).into(),
    );
    fonts.families.insert(
        FontFamily::Name("SFTP heading".into()),
        vec!["Syne heading".into(), "Onest Cyrillic 650".into()],
    );
    fonts.font_data.insert(
        "Syne tab".into(),
        egui::FontData::from_static(include_bytes!("../fonts/Syne-Tab.ttf")).into(),
    );
    fonts.font_data.insert(
        "Onest tab".into(),
        egui::FontData::from_static(include_bytes!("../fonts/Onest-Tab.ttf")).into(),
    );
    fonts.families.insert(
        FontFamily::Name("Syne 500".into()),
        vec!["Syne tab".into(), "Onest tab".into()],
    );
    ctx.set_fonts(fonts);
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("SFTP heading".into()))
}

pub fn syne_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Syne 500".into()))
}

pub fn tab_action(ui: &mut Ui, label: &str, profile_menu: bool, expanded: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let ctx = ui.ctx();
    let hover =
        ease_out(ctx.animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.16));
    let press = ease_out(ctx.animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on() && response.hovered(),
        0.11,
    ));
    let open = if profile_menu {
        tab_easing(ctx.animate_bool_with_time(response.id.with("open"), expanded, 0.22))
    } else {
        0.0
    };
    let center = rect.center();
    let painter = ui.painter();
    if hover > 0.0 {
        painter.rect_filled(rect, 7.0, HOVER.gamma_multiply(hover));
    }
    let scale = 1.0 - 0.10 * press;
    let stroke = Stroke::new(1.5, if profile_menu { MUTED } else { ACCENT });
    if profile_menu {
        let rotation = egui::emath::Rot2::from_angle(std::f32::consts::PI * open);
        let at = |x, y| center + rotation * (egui::vec2(x, y) * scale);
        let tip = at(0.0, 2.0);

        painter.add(egui::Shape::line(
            vec![at(-4.0, -2.0), tip, at(4.0, -2.0)],
            stroke,
        ));
    } else {
        let radius = 5.0 * scale;
        for axis in [egui::vec2(radius, 0.0), egui::vec2(0.0, radius)] {
            painter.line_segment([center - axis, center + axis], stroke);
        }
    }
    if response.has_focus() && !response.hovered() {
        painter.hline(
            rect.center().x - 5.0..=rect.center().x + 5.0,
            rect.bottom() - 3.0,
            stroke,
        );
    }
    response.on_hover_text(label)
}

pub fn tab_close_glyph(painter: &Painter, center: Pos2, hover: f32, press: f32, tint: Color32) {
    let size = 3.6 * (1.0 + 0.2 * hover) * (1.0 - 0.25 * press);
    let rotation = egui::emath::Rot2::from_angle(12.0_f32.to_radians() * hover * (1.0 - press));
    let stroke = Stroke::new(1.0, tint.gamma_multiply(0.7 + 0.3 * hover));
    for y in [-size, size] {
        let offset = rotation * egui::vec2(size, y);
        painter.line_segment([center - offset, center + offset], stroke);
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Down,
    Up,
    Search,
    Close,
    Terminal,
    Keyboard,
    Settings,
    Monitor,
    Folder,
    Check,
}

pub fn glyph(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(size * (1.7 / 8.0), color);
    let at = |x, y| center + egui::vec2(x * size, y * size);
    let line = |x1, y1, x2, y2| {
        painter.line_segment([at(x1, y1), at(x2, y2)], stroke);
    };
    match icon {
        Icon::Down | Icon::Up => {
            let flip = if matches!(icon, Icon::Down) {
                1.0
            } else {
                -1.0
            };
            line(-0.7, -0.3 * flip, 0.0, 0.4 * flip);
            line(0.0, 0.4 * flip, 0.7, -0.3 * flip);
        }
        Icon::Search => {
            painter.circle_stroke(at(-0.125, -0.125), size, stroke);
            line(0.5825, 0.5825, 1.125, 1.125);
        }
        Icon::Close => {
            line(-0.75, -0.75, 0.75, 0.75);
            line(-0.75, 0.75, 0.75, -0.75);
        }
        Icon::Terminal => {
            line(-1.0, -0.875, -0.25, -0.125);
            line(-0.25, -0.125, -1.0, 0.625);
            line(0.0, 0.875, 1.0, 0.875);
        }
        Icon::Keyboard => {
            painter.rect_stroke(
                Rect::from_min_max(at(-1.25, -0.85), at(1.25, 0.85)),
                size * 0.25,
                stroke,
                egui::StrokeKind::Inside,
            );
            for x in [-0.65, 0.0, 0.65] {
                painter.circle_filled(at(x, -0.25), size * 0.11, color);
            }
            line(-0.55, 0.34, 0.55, 0.34);
        }
        Icon::Settings => {
            for (y, x) in [(-0.48, -0.48), (0.48, 0.48)] {
                line(-1.0, y, x - 0.28, y);
                line(x + 0.28, y, 1.0, y);
                painter.circle_stroke(at(x, y), size * 0.28, stroke);
            }
        }
        Icon::Monitor => {
            painter.rect_stroke(
                Rect::from_min_max(at(-1.25, -1.125), at(1.25, 0.625)),
                size * 0.25,
                stroke,
                egui::StrokeKind::Middle,
            );
            line(0.0, 0.625, 0.0, 1.125);
            line(-0.5, 1.125, 0.5, 1.125);
        }
        Icon::Folder => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    at(-1.125, -0.1),
                    at(-1.125, -0.7),
                    at(-0.375, -0.7),
                    at(-0.125, -0.45),
                    at(0.9, -0.45),
                    at(1.03, -0.25),
                    at(1.03, 0.0),
                ],
                color.gamma_multiply(0.64),
                Stroke::NONE,
            ));
            painter.rect_filled(
                Rect::from_min_max(at(-1.125, -0.29), at(1.125, 0.88)),
                size * 0.23,
                color,
            );
        }
        Icon::Check => {
            line(-0.8, 0.05, -0.25, 0.6);
            line(-0.25, 0.6, 0.85, -0.55);
        }
    }
}

pub fn icon_button(
    ui: &mut Ui,
    label: &str,
    icon: Icon,
    width: f32,
    selected: bool,
) -> egui::Response {
    sized_icon_button(ui, label, icon, Vec2::new(width, 32.0), selected)
}

pub fn sized_icon_button(
    ui: &mut Ui,
    label: &str,
    icon: Icon,
    size: Vec2,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.16);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 7.0, ACCENT);
    } else if hover > 0.0 {
        painter.rect_filled(rect, 7.0, HOVER.gamma_multiply(hover));
    }
    if response.has_focus() && !selected {
        painter.rect_stroke(
            rect.shrink(2.0),
            6.0,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let tint = if selected {
        DARK
    } else if ui.is_enabled() {
        MUTED
    } else {
        MUTED.gamma_multiply(0.42)
    };
    glyph(painter, icon, rect.center(), 5.4, tint);
    response.on_hover_text(label)
}

pub fn icon_tile(
    painter: &Painter,
    rect: Rect,
    icon: Icon,
    tint: Color32,
    fill: Color32,
    border: Color32,
) {
    painter.rect(
        rect,
        7.0,
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    glyph(painter, icon, rect.center(), rect.width() * 0.18, tint);
}

pub fn hover_progress(ui: &Ui, button: &egui::Response) -> f32 {
    ease_out(ui.ctx().animate_bool_with_time(
        button.id.with("hover"),
        button.hovered() || button.has_focus(),
        0.15,
    ))
}

pub fn dialog_button(ui: &mut Ui, label: &str, width: f32, primary: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.15);
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        response.is_pointer_button_down_on(),
        0.09,
    );
    let rect = rect.shrink(1.4 * press);
    let (fill, edge, tint) = if primary {
        let fill = ACCENT.lerp_to_gamma(ACCENT_HOVER, hover);
        (fill, fill, DARK)
    } else {
        (
            HOVER.gamma_multiply(hover),
            LINE.lerp_to_gamma(BORDER, hover),
            INK,
        )
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        7.0,
        fill,
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        syne_medium(12.0),
        tint,
    );
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(2.0),
            5.0,
            Stroke::new(1.0, tint),
            egui::StrokeKind::Inside,
        );
    }
    response
}

pub fn text(painter: &Painter, at: Pos2, value: &str, font: FontId, tint: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(value.into(), font, tint);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    let galley = painter.layout_job(job);
    let pos = Align2::LEFT_CENTER.anchor_size(at, galley.size()).min;
    painter.galley(pos, galley, tint);
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, LINE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_arrow_keeps_its_shape_during_rotation() {
        let ctx = egui::Context::default();
        let draw = |time, expanded| {
            let output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    tab_action(ui, "New terminal options", true, expanded);
                },
            );
            let [left, tip, right] = output
                .shapes
                .iter()
                .find_map(|clipped| {
                    let egui::Shape::Path(path) = &clipped.shape else {
                        return None;
                    };
                    path.points.as_slice().try_into().ok()
                })
                .expect("arrowhead path");
            output.drop_without_applying_deltas();
            (tip - left, right - tip)
        };
        let (down, _) = draw(1.0, false);
        draw(1.02, true);
        let (middle_left, middle_right) = draw(1.07, true);
        let (up, _) = draw(1.4, true);
        assert!(down.y > 0.0 && up.y < 0.0);
        assert!((middle_left - down).length() > 1.0 && (middle_left - up).length() > 1.0);
        assert!((middle_left.length() - down.length()).abs() < 0.01);
        assert!(middle_left.dot(middle_right).abs() < 0.01);
    }
}
