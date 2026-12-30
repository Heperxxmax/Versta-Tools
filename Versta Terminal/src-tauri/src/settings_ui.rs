use crate::{
    appearance::*,
    backdrop::Backdrop,
    preferences::{bindings, event_key, Preferences, ShortcutAction},
    profiles::Profile,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Id, Key, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, StrokeKind,
};

const WINDOW: Color32 = PANEL;
const BAND: Color32 = ELEVATED;
const EDGE: Color32 = LINE;
const WIDTH: f32 = 704.0;
const HEIGHT: f32 = 390.0;
const HEADER_HEIGHT: f32 = 70.0;
const FOOTER_HEIGHT: f32 = 40.0;
const SCREEN_MARGIN: f32 = 28.0;

pub struct Recording {
    action: ShortcutAction,
    label: &'static str,
    started: f64,
    error: Option<String>,
}

impl Recording {
    fn start(ctx: &egui::Context, action: ShortcutAction, label: &'static str) -> Self {
        ctx.request_repaint();
        Self {
            action,
            label,
            started: ctx.input(|input| input.time),
            error: None,
        }
    }

    pub fn capture(&mut self, ctx: &egui::Context, preferences: &mut Preferences) -> bool {
        let pressed = ctx.input_mut(|input| {
            let mut pressed = None;
            let mods = input.modifiers;
            input.events.retain(|event| {
                if let Some((key, modifiers, false)) = event_key(event, mods) {
                    pressed.get_or_insert((key, modifiers));
                }
                !matches!(
                    event,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Paste(_)
                )
            });
            pressed
        });
        let Some((key, mods)) = pressed else {
            return false;
        };
        if key == Key::Escape {
            return true;
        }
        match preferences.remap(self.action, egui::KeyboardShortcut::new(mods, key)) {
            Ok(()) => true,
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    pub fn show(&self, ctx: &egui::Context, backdrop: &Backdrop) {
        let elapsed = ctx.input(|input| input.time) - self.started;
        let progress = ease_out((elapsed / 0.18) as f32);
        if progress < 1.0 {
            ctx.request_repaint();
        }
        let area = egui::Modal::default_area(Id::unique("shortcut-recording")).anchor(
            Align2::CENTER_CENTER,
            egui::vec2(0.0, 7.0 * (1.0 - progress)),
        );
        backdrop
            .modal(ctx, area, progress)
            .frame(
                Frame::new()
                    .fill(WINDOW.gamma_multiply(progress))
                    .corner_radius(18)
                    .stroke(Stroke::new(1.0, BORDER.gamma_multiply(progress)))
                    .inner_margin(Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(300.0);
                ui.set_opacity(progress);
                let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(35.0), Sense::hover());
                icon_tile(ui.painter(), tile, Icon::Keyboard, ACCENT, BAND, BORDER);
                ui.add_space(8.0);
                ui.label(RichText::new("Record shortcut").font(heading(23.0)));
                ui.label(RichText::new(self.label).size(13.0).color(MUTED));
                ui.add_space(12.0);
                section().inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.label(
                        RichText::new("Press the new key combination")
                            .monospace()
                            .size(12.0),
                    );
                });
                ui.add_space(6.0);
                if let Some(message) = &self.error {
                    ui.label(RichText::new(message).color(DANGER));
                }
                ui.label(RichText::new("Esc to cancel").size(12.0).color(MUTED));
            });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Shortcuts,
}

pub fn show(
    ctx: &egui::Context,
    opacity: f32,
    profiles: &[Profile],
    preferences: &mut Preferences,
    page: &mut Page,
    error: &mut Option<String>,
    recording: &mut Option<Recording>,
    closing: bool,
) -> bool {
    let id = Id::unique("versta-settings");
    let area = egui::Modal::default_area(id)
        .anchor(
            Align2::CENTER_CENTER,
            egui::vec2(0.0, 10.0 * (1.0 - opacity)),
        )
        .fade_in(false);
    let viewport = ctx.content_rect();
    let width = (viewport.width() - SCREEN_MARGIN).min(WIDTH);
    let padding = if viewport.width() <= 420.0 { 14 } else { 24 };
    let height = (viewport.height() - SCREEN_MARGIN).min(HEIGHT);
    let scroll_height = (height - HEADER_HEIGHT - FOOTER_HEIGHT).max(80.0);
    let response = dialog_modal(id, area, opacity)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            if closing || recording.is_some() {
                ui.disable();
            }
            ui.set_opacity(opacity);

            let (header, _) =
                ui.allocate_exact_size(egui::vec2(width, HEADER_HEIGHT), Sense::hover());
            let left = header.left_center() + egui::vec2(f32::from(padding), 0.);
            text(ui.painter(), left, "Settings", heading(22.), INK, 126.);
            let switch = egui::Rect::from_center_size(header.center(), egui::vec2(260., 38.));
            ui.painter().rect_filled(switch, 12., FIELD);
            let position = tab_easing(ui.ctx().animate_bool_with_time(
                id.with("page"),
                *page == Page::Shortcuts,
                0.22,
            ));
            let marker = egui::Rect::from_min_size(
                switch.min + egui::vec2(4. + 127. * position, 4.),
                egui::vec2(125., 30.),
            );
            ui.painter().rect_filled(marker, 9., Color32::from_gray(49));
            for (index, (target, label, icon)) in [
                (Page::General, "General", Icon::Settings),
                (Page::Shortcuts, "Shortcuts", Icon::Keyboard),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = egui::Rect::from_min_size(
                    switch.min + egui::vec2(4. + 127. * index as f32, 4.),
                    egui::vec2(125., 30.),
                );
                let tab = ui.interact(rect, ui.make_persistent_id(label), Sense::click());
                if tab.clicked() {
                    *page = target;
                }
                let selected = *page == target;
                tab.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, ui.is_enabled(), selected, label)
                });
                let hover = hover_progress(ui, &tab);
                ui.painter()
                    .rect_filled(rect, 9., INK.gamma_multiply(0.06 * hover));
                if tab.has_focus() && !tab.hovered() {
                    ui.painter()
                        .rect_stroke(rect, 9., Stroke::new(1., ACCENT), StrokeKind::Inside);
                }
                let tint = if selected { INK } else { MUTED };
                glyph(
                    ui.painter(),
                    icon,
                    rect.left_center() + egui::vec2(20., 0.),
                    6.5,
                    if selected { ACCENT } else { MUTED },
                );
                text(
                    ui.painter(),
                    rect.left_center() + egui::vec2(36., 0.),
                    label,
                    syne_medium(13.),
                    tint,
                    86.,
                );
                tab.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            let close_rect = egui::Rect::from_center_size(
                header.right_center() - egui::vec2(34., 0.),
                egui::Vec2::splat(32.),
            );
            let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(close_rect));
            let close = sized_icon_button(
                &mut controls,
                "Close settings",
                Icon::Close,
                close_rect.size(),
                false,
            )
            .clicked();
            ui.painter()
                .hline(header.x_range(), header.bottom(), Stroke::new(1., LINE));
            ScrollArea::vertical()
                .max_height(scroll_height)
                .min_scrolled_height(scroll_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(padding, 13))
                        .show(ui, |ui| {
                            if let Some(message) = error.as_ref() {
                                ui.label(RichText::new(message).color(DANGER));
                                ui.add_space(8.);
                            }
                            let transition = if *page == Page::Shortcuts {
                                position
                            } else {
                                1. - position
                            };
                            ui.set_opacity(ui.opacity() * (0.6 + 0.4 * transition));
                            match page {
                                Page::General => {
                                    show_startup(ui, preferences, error);
                                    ui.add_space(16.);
                                    show_shell(ui, profiles, preferences, error);
                                }
                                Page::Shortcuts => show_shortcuts(ui, preferences, recording),
                            }
                        });
                });
            let (footer, _) =
                ui.allocate_exact_size(egui::vec2(width, FOOTER_HEIGHT), Sense::hover());
            let hint = if *page == Page::General {
                "Changes are saved automatically"
            } else {
                "Click a shortcut to change it"
            };
            text(
                ui.painter(),
                footer.left_center() + egui::vec2(f32::from(padding), -2.),
                hint,
                FontId::proportional(12.),
                MUTED,
                width - 80.,
            );
            close
        });
    !closing && recording.is_none() && (response.inner || response.should_close())
}

fn show_startup(ui: &mut egui::Ui, preferences: &mut Preferences, error: &mut Option<String>) {
    section_title(ui, Icon::Monitor, "Startup");
    let current = preferences.open_tab_on_launch;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let width = (ui.available_width() - 10.0) / 2.0;
        for (open_tab, label) in [(true, "Open a tab"), (false, "Start empty")] {
            if startup_card(ui, width, open_tab, open_tab == current, label) && open_tab != current
            {
                *error = preferences
                    .update(|prefs| prefs.open_tab_on_launch = open_tab)
                    .err()
                    .map(|error| error.to_string());
            }
        }
    });
}

fn show_shell(
    ui: &mut egui::Ui,
    profiles: &[Profile],
    preferences: &mut Preferences,
    error: &mut Option<String>,
) {
    section().show(ui, |ui| {
        Frame::new()
            .inner_margin(Margin::symmetric(13, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(38.), Sense::hover());
                    ui.painter().rect_filled(tile, 10., HOVER);
                    glyph(ui.painter(), Icon::Terminal, tile.center(), 8., ACCENT);
                    ui.label(RichText::new("Default shell").font(syne_medium(14.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        shell_picker(ui, profiles, preferences, error);
                    });
                });
            });
    });
}

fn startup_card(
    ui: &mut egui::Ui,
    width: f32,
    open_tab: bool,
    selected: bool,
    label: &str,
) -> bool {
    let (card, response) = ui.allocate_exact_size(egui::vec2(width, 116.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, label)
    });
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.15);
    let painter = ui.painter();
    let choice = ui
        .ctx()
        .animate_bool_with_time(response.id.with("choice"), selected, 0.2);
    let fill = FIELD
        .lerp_to_gamma(HOVER, hover)
        .lerp_to_gamma(SELECTED_CARD, choice);
    painter.rect_filled(card, 14., fill);
    let edge = if response.has_focus() {
        INK
    } else if selected {
        ACCENT
    } else {
        LINE
    };
    painter.rect_stroke(card, 14., Stroke::new(1., edge), StrokeKind::Inside);
    let origin = card.min + egui::vec2(16., 15.);
    let tile = egui::Rect::from_min_size(origin, egui::vec2(38., 30.));
    let accent = if selected { ACCENT } else { MUTED };
    painter.rect_filled(tile, 7., if selected { ACCENT } else { HOVER });
    let mark = if selected { DARK } else { MUTED };
    if open_tab {
        glyph(painter, Icon::Terminal, tile.center(), 8., mark);
    } else {
        let c = tile.center();
        painter.hline(c.x - 5.0..=c.x + 5.0, c.y, Stroke::new(1.5, mark));
        painter.vline(c.x, c.y - 5.0..=c.y + 5.0, Stroke::new(1.5, mark));
    }
    let radio = card.right_top() + egui::vec2(-24., 25.);
    if selected {
        painter.circle_filled(radio, 9., accent);
        glyph(painter, Icon::Check, radio, 5., DARK);
    } else {
        painter.circle_stroke(radio, 8., Stroke::new(1.4, BORDER));
    }
    text(
        painter,
        origin + egui::vec2(0., 52.),
        label,
        heading(16.),
        INK,
        width - 32.,
    );
    let hint = if open_tab {
        "Launch the default shell on startup."
    } else {
        "Choose a shell when you’re ready."
    };
    text(
        painter,
        origin + egui::vec2(0., 76.),
        hint,
        FontId::proportional(13.),
        MUTED,
        width - 32.,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn show_shortcuts(ui: &mut egui::Ui, preferences: &Preferences, recording: &mut Option<Recording>) {
    let list = bindings();
    let gap = 18.;
    let width = (ui.available_width() - gap) * 0.5;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (title, icon, items) in [
            ("Tabs & windows", Icon::Monitor, &list[..6]),
            ("Terminal", Icon::Terminal, &list[6..]),
        ] {
            ui.allocate_ui_with_layout(egui::vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                section_title(ui, icon, title);
                for (i, binding) in items.iter().enumerate() {
                    if i > 0 {
                        separator(ui);
                    }
                    let (rect, button) =
                        ui.allocate_exact_size(egui::vec2(width, 35.), Sense::click());
                    let shortcut = ui.ctx().format_shortcut(&preferences.shortcut(binding));
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            ui.is_enabled(),
                            format!("{}: {}", binding.label, shortcut),
                        )
                    });
                    let font = FontId::proportional(12.);
                    let painter = ui.painter();
                    let galley = painter.layout_no_wrap(shortcut.clone(), font.clone(), INK);
                    let w = (galley.size().x + 18.).clamp(46., width * 0.52);
                    let key = egui::Rect::from_center_size(
                        rect.right_center() - egui::vec2(w * 0.5, 0.),
                        egui::vec2(w, 24.),
                    );
                    let highlight = hover_progress(ui, &button);
                    let lit = highlight > 0.4;
                    painter.rect_filled(key, 6., HOVER.lerp_to_gamma(ACCENT, highlight));
                    text(
                        painter,
                        rect.left_center(),
                        binding.label,
                        FontId::proportional(13.),
                        if lit { ACCENT } else { INK },
                        width - w - 6.,
                    );
                    if galley.size().x <= w - 8. {
                        painter.text(
                            key.center(),
                            Align2::CENTER_CENTER,
                            &shortcut,
                            font,
                            if lit { DARK } else { INK },
                        );
                    } else {
                        text(
                            painter,
                            key.left_center() + egui::vec2(4., 0.),
                            &shortcut,
                            font,
                            if lit { DARK } else { INK },
                            w - 8.,
                        );
                    }
                    if button
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{} · {}", binding.label, shortcut))
                        .clicked()
                    {
                        *recording =
                            Some(Recording::start(ui.ctx(), binding.action, binding.label));
                    }
                }
            });
        }
    });
}

fn secondary_button(ui: &egui::Ui, response: &egui::Response, expanded: bool) -> Color32 {
    let hover = ease_out(ui.ctx().animate_bool_with_time(
        response.id,
        response.hovered() || expanded,
        0.15,
    ));
    ui.painter().rect(
        response.rect,
        7.0,
        HOVER.gamma_multiply(hover),
        Stroke::new(1.0, if response.has_focus() { ACCENT } else { EDGE }),
        StrokeKind::Inside,
    );
    MUTED.lerp_to_gamma(INK, hover)
}

fn shell_picker(
    ui: &mut egui::Ui,
    profiles: &[Profile],
    preferences: &mut Preferences,
    error: &mut Option<String>,
) {
    let choices = std::iter::once((None, "Automatic")).chain(
        profiles
            .iter()
            .map(|profile| (Some(profile.id.as_str()), profile.label.as_str())),
    );
    let selected = preferences.default_shell.as_deref();
    let label = choices
        .clone()
        .find(|(id, _)| *id == selected)
        .map_or("Automatic", |(_, label)| label);
    let width = ui.available_width().min(176.0);
    let (rect, trigger) = ui.allocate_exact_size(egui::vec2(width, 31.0), Sense::click());
    trigger.widget_info(|| {
        let mut info =
            egui::WidgetInfo::labeled(egui::Role::ComboBox, ui.is_enabled(), "Default shell");
        info.current_text_value = Some(label.into());
        info
    });
    let popup = egui::Popup::menu(&trigger).gap(5.0).width(width).frame(
        Frame::new()
            .fill(BAND)
            .stroke(Stroke::new(1.0, EDGE))
            .corner_radius(10)
            .inner_margin(Margin::same(5)),
    );
    if !ui.is_enabled() && popup.is_open() {
        egui::Popup::close_id(ui.ctx(), popup.get_id());
    }
    let open = popup.is_open();
    let tint = secondary_button(ui, &trigger, open);
    let painter = ui.painter();
    text(
        painter,
        rect.left_center() + egui::vec2(11.0, 0.0),
        label,
        syne_medium(11.0),
        tint,
        rect.width() - 34.0,
    );
    glyph(
        painter,
        if open { Icon::Up } else { Icon::Down },
        rect.right_center() - egui::vec2(10.0, 0.0),
        5.3,
        tint,
    );
    let pick = popup.show(|ui| {
        ScrollArea::vertical()
            .max_height(240.0)
            .show(ui, |ui| {
                let mut pick = None;
                for (id, label) in choices {
                    let selected = id == selected;
                    let (row, option) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 31.0),
                        egui::Sense::click(),
                    );
                    option.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label)
                    });
                    let hover = ui.ctx().animate_bool_with_time(
                        option.id,
                        option.hovered() || option.has_focus(),
                        0.12,
                    );
                    let painter = ui.painter();
                    if selected || hover > 0.0 {
                        painter.rect_filled(
                            row,
                            6.0,
                            HOVER.gamma_multiply(if selected { 1.0 } else { hover }),
                        );
                    }
                    text(
                        painter,
                        row.left_center() + egui::vec2(9.0, 0.0),
                        label,
                        FontId::proportional(13.0),
                        if selected { INK } else { MUTED },
                        row.width() - 35.0,
                    );
                    if selected {
                        glyph(
                            painter,
                            Icon::Check,
                            row.right_center() - egui::vec2(12.0, 0.0),
                            5.0,
                            ACCENT,
                        );
                    }
                    if option
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        pick = Some(id.map(str::to_owned));
                    }
                }
                pick
            })
            .inner
    });
    if let Some(selected) = pick.and_then(|popup| popup.inner) {
        *error = preferences
            .update(|prefs| prefs.default_shell = selected)
            .err()
            .map(|error| error.to_string());
    }
    trigger.on_hover_cursor(egui::CursorIcon::PointingHand);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing settings label: {label}"))
    }

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn settings_sections_fit_and_shortcuts_remain_editable() {
        for size in [
            egui::vec2(620.0, 395.0),
            egui::vec2(660.0, 395.0),
            egui::vec2(872.0, 790.0),
            egui::vec2(1220.0, 1024.0),
        ] {
            let ctx = egui::Context::default();
            set_fonts(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let folder = std::env::temp_dir().join(format!(
                "versta-settings-ui-test-{}-{}",
                std::process::id(),
                size.x
            ));
            let path = folder.join("preferences.json");
            let mut preferences = Preferences::load_from(Some(path.clone()));
            let mut page = Page::General;
            let mut recording = None;
            let mut error = None;
            let mut render = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |_| {
                        assert!(!show(
                            &ctx,
                            1.0,
                            &[],
                            &mut preferences,
                            &mut page,
                            &mut error,
                            &mut recording,
                            false
                        ));
                    },
                )
            };
            let dialog = |output: &egui::FullOutput| {
                output
                    .shapes
                    .iter()
                    .flat_map(|clipped| match &clipped.shape {
                        egui::Shape::Vec(shapes) => shapes.as_slice(),
                        shape => std::slice::from_ref(shape),
                    })
                    .filter_map(|shape| match shape {
                        egui::Shape::Rect(shape)
                            if shape.fill == WINDOW && shape.rect.width() > 350.0 =>
                        {
                            Some(shape)
                        }
                        _ => None,
                    })
                    .max_by(|a, b| a.rect.width().total_cmp(&b.rect.width()))
                    .cloned()
                    .expect("settings dialog frame")
            };

            render(vec![]).drop_without_applying_deltas();
            let settings = render(vec![]);
            let surface = dialog(&settings);
            assert!(surface.stroke.is_empty());
            let frame = surface.rect;
            assert!(screen.contains_rect(frame), "{frame:?} exceeds {screen:?}");
            let expected_width = (size.x - SCREEN_MARGIN).min(WIDTH);
            assert!((frame.width() - expected_width).abs() <= 1.0, "{frame:?}");
            let expected_height = (size.y - SCREEN_MARGIN).min(HEIGHT);
            assert!((frame.height() - expected_height).abs() <= 1.0, "{frame:?}");
            assert!(frame.center().distance(screen.center()) <= 1.0, "{frame:?}");
            assert!(!settings.shapes.iter().any(|clipped| matches!(
                &clipped.shape,
                egui::Shape::Rect(shape)
                    if shape.fill == BAND && shape.rect.width() >= frame.width() - 1.0
            )));
            label_center(&settings, "Startup");
            label_center(&settings, "Open a tab");
            label_center(&settings, "Changes are saved automatically");
            label_center(&settings, "Default shell");
            let empty_card = label_center(&settings, "Start empty");
            let shortcuts = label_center(&settings, "Shortcuts");
            settings.drop_without_applying_deltas();
            render(click(empty_card)).drop_without_applying_deltas();
            render(click(shortcuts)).drop_without_applying_deltas();
            let settings = render(vec![]);
            for binding in bindings() {
                assert!(frame.contains(label_center(&settings, binding.label)));
            }
            let binding = &bindings()[0];
            let keycap = label_center(&settings, &ctx.format_shortcut(&binding.default));
            settings.drop_without_applying_deltas();
            render(click(keycap)).drop_without_applying_deltas();
            assert!(!preferences.open_tab_on_launch);
            assert!(!Preferences::load_from(Some(path.clone())).open_tab_on_launch);
            assert!(
                recording.is_some_and(|recording| recording.action == ShortcutAction::Settings),
                "The shortcut at {keycap:?} must be clickable in the {size:?} viewport"
            );
            std::fs::remove_file(path).unwrap();
            std::fs::remove_dir(folder).unwrap();
        }
    }
}
