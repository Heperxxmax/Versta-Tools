use crate::appearance::ease_out;
use eframe::egui::{self, vec2, Color32, CursorIcon, Sense, Shape, Stroke, Ui, ViewportCommand};

pub fn show(ui: &mut Ui) {
    let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
    let (group, response) = ui.allocate_exact_size(vec2(60., 32.), Sense::hover());
    let hovered = ui.rect_contains_pointer(group);
    let reveal = ease_out(ui.ctx().animate_bool_with_time(response.id, hovered, 0.13));
    let buttons = [
        (
            "Close",
            Color32::from_rgb(255, 95, 87),
            ViewportCommand::Close,
        ),
        (
            "Minimize",
            Color32::from_rgb(254, 188, 46),
            ViewportCommand::Minimized(true),
        ),
        (
            if maximized { "Restore" } else { "Maximize" },
            Color32::from_rgb(40, 200, 64),
            ViewportCommand::Maximized(!maximized),
        ),
    ];
    for (index, (label, color, command)) in buttons.into_iter().enumerate() {
        let center = group.left_center() + vec2(10. + 20. * index as f32, 0.);
        let rect = egui::Rect::from_center_size(center, vec2(20., 24.));
        let button = ui.interact(rect, response.id.with(index), Sense::click());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let press =
            ui.ctx()
                .animate_bool_with_time(button.id, button.is_pointer_button_down_on(), 0.09);
        let painter = ui.painter();
        painter.circle_filled(
            center,
            6. - press * 0.7,
            color.lerp_to_gamma(Color32::BLACK, press * 0.22),
        );
        let opacity = if button.has_focus() { 1. } else { reveal };
        let ink = Color32::from_black_alpha((opacity * 164.) as u8);
        let size = 2. + opacity - press * 0.3;
        match command {
            ViewportCommand::Close => {
                for sign in [-1., 1.] {
                    let delta = vec2(size, sign * size);
                    painter.line_segment([center - delta, center + delta], Stroke::new(1.4, ink));
                }
            }
            ViewportCommand::Minimized(_) => {
                painter.hline(
                    center.x - 4. ..=center.x + 4.,
                    center.y,
                    Stroke::new(1.6, ink),
                );
            }
            _ => {
                for sign in [-1., 1.] {
                    let corner = if maximized { 0.6 } else { size };
                    let length = if maximized { 3. } else { -4.5 };
                    let tip = center + vec2(corner, corner) * sign;
                    painter.add(Shape::convex_polygon(
                        vec![
                            tip,
                            tip + vec2(length * sign, 0.),
                            tip + vec2(0., length * sign),
                        ],
                        ink,
                        Stroke::NONE,
                    ));
                }
            }
        }
        if button.clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
    ui.add_space(10.);
}

pub fn resize(ctx: &egui::Context) {
    use egui::viewport::ResizeDirection::*;
    if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pos) = ctx.pointer_hover_pos() else {
        return;
    };
    let rect = ctx.viewport_rect();
    let left = pos.x - rect.left() < 5.;
    let right = rect.right() - pos.x < 5.;
    let top = pos.y - rect.top() < 5.;
    let bottom = rect.bottom() - pos.y < 5.;
    let (direction, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (NorthWest, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (West, CursorIcon::ResizeHorizontal),
        (_, true, ..) => (East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|input| input.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_buttons_send_window_commands() {
        let ctx = egui::Context::default();
        let draw = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                ui.horizontal(show);
            });
            output.textures_delta.clear();
            output
        };
        let initial = draw(vec![]);
        let centers: Vec<_> = initial
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Circle(circle) => Some(circle.center),
                _ => None,
            })
            .collect();
        assert_eq!(centers.len(), 3);
        for (index, pos) in centers.into_iter().enumerate() {
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let output = draw(vec![
                egui::Event::PointerMoved(pos),
                click(true),
                click(false),
            ]);
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(
                commands.iter().any(|cmd| matches!(
                    (index, cmd),
                    (0, ViewportCommand::Close)
                        | (1, ViewportCommand::Minimized(true))
                        | (2, ViewportCommand::Maximized(true))
                )),
                "button {index}: {commands:?}"
            );
        }
    }
}
