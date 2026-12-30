use crate::horizon::Horizon;
use crate::preferences::{
    bindings, event_key, matches as matches_shortcut, Preferences, ShortcutAction,
};
use crate::{
    appearance::*, backdrop::Backdrop, profiles, profiles::Profile, session, session::Session,
};
use eframe::egui::{
    self, Align, Align2, Color32, Frame, Id, Key, Layout, Margin, Modifiers, RichText, ScrollArea,
    Sense, Stroke, Ui,
};
use egui_xterm::{
    CopyBehavior, CursorShape, SearchQuery, SelectionKind, TerminalConfig, TerminalInput,
    TerminalRuntime,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

const SEARCH_BUTTON_SIZE: egui::Vec2 = egui::vec2(78.0, 30.0);
const TITLEBAR_HEIGHT: f32 = 53.0;

struct Tab {
    id: usize,
    profile: usize,
    remote: Option<Profile>,
    directory: PathBuf,
    inherit: bool,
    state: TabState,
    opened_at: f64,
    closing_since: Option<f64>,
}

impl Tab {
    fn location(&self, short: bool) -> std::borrow::Cow<'_, str> {
        if let Some(remote) = &self.remote {
            return std::borrow::Cow::Borrowed(&remote.description);
        }
        if short {
            self.directory
                .file_name()
                .unwrap_or(self.directory.as_os_str())
                .to_string_lossy()
        } else {
            self.directory.to_string_lossy()
        }
    }
}

enum TabState {
    Starting(Receiver<Result<Session, String>>),
    Running(Box<TerminalRuntime<Session>>),
    Failed(String),
}

struct Setup {
    profile: usize,
    directory: PathBuf,
    inherit: bool,
}

#[derive(Default)]
struct SearchPanel {
    query: String,
    tab: Option<usize>,
    focus: bool,
    opened_at: f64,
}

struct TabSlide {
    from: egui::Vec2,
    destination: egui::Vec2,
    started: f64,
}

impl TabSlide {
    fn position(&self, now: f64) -> egui::Vec2 {
        self.from
            + (self.destination - self.from) * tab_easing(((now - self.started) / 0.28) as f32)
    }
}

fn take_app_shortcuts(
    ctx: &egui::Context,
    preferences: &Preferences,
    settings_open: bool,
    terminal_active: bool,
    paste_requested: bool,
) -> Vec<ShortcutAction> {
    let bindings = bindings();
    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        let mods = input.modifiers;
        input.events.retain(|event| {
            if paste_requested && matches!(event, egui::Event::Paste(_)) {
                return true;
            }
            let Some((key, modifiers, repeat)) = event_key(event, mods) else {
                return true;
            };
            let binding = bindings
                .iter()
                .find(|binding| matches_shortcut(preferences.shortcut(binding), key, modifiers))
                .or_else(|| {
                    (!cfg!(target_os = "macos")
                        && !preferences.is_remapped(ShortcutAction::Find)
                        && key == Key::F
                        && modifiers.matches_exact(Modifiers::CTRL | Modifiers::SHIFT))
                    .then(|| {
                        bindings
                            .iter()
                            .find(|binding| binding.action == ShortcutAction::Find)
                    })
                    .flatten()
                });
            if let Some(binding) = binding {
                if settings_open && binding.action != ShortcutAction::Settings
                    || binding.action.is_terminal() && !terminal_active
                {
                    return true;
                }
                if binding.action == ShortcutAction::Paste && matches!(event, egui::Event::Paste(_))
                {
                    return true;
                }
                if !repeat {
                    actions.push(binding.action);
                }
                false
            } else {
                !terminal_active
                    || !bindings.iter().any(|binding| {
                        binding.action.is_terminal()
                            && preferences.is_remapped(binding.action)
                            && matches_shortcut(binding.default, key, modifiers)
                    })
            }
        });
    });
    actions
}

pub struct Desktop {
    intro_started: Option<std::time::Instant>,
    directory: PathBuf,
    launch_directory_requested: bool,
    helper: Option<PathBuf>,
    discovery: Option<Receiver<Vec<Profile>>>,
    profiles: Vec<Profile>,
    shell_picker_fonts_ready: bool,
    tabs: Vec<Tab>,
    active: usize,
    reveal_active_tab: bool,
    next_id: usize,
    setup: Option<Setup>,
    setup_closing: Option<SetupAction>,
    settings_open: bool,
    settings_closing: bool,
    ssh: crate::ssh::Manager,
    settings_page: crate::settings_ui::Page,
    settings_error: Option<String>,
    dialog_backdrop: Backdrop,
    recording: Option<crate::settings_ui::Recording>,
    paste_until: f64,
    preferences: Preferences,
    search: Option<SearchPanel>,
    focus_terminal: bool,
    tab_slide: Option<TabSlide>,
    pane_transition: Option<(usize, f64)>,
    horizon: Horizon,
}

impl Desktop {
    pub fn new(ctx: &egui::Context, gl: Option<&eframe::glow::Context>) -> Self {
        set_fonts(ctx);
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(INK);
        visuals.panel_fill = PANEL;
        visuals.extreme_bg_color = FIELD;
        visuals.selection.bg_fill = SELECTION;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        ctx.set_visuals(visuals);

        let launch_directory = std::env::args_os()
            .nth(1)
            .and_then(|path| PathBuf::from(path).canonicalize().ok())
            .filter(|path| path.is_dir());
        let launch_directory_requested = launch_directory.is_some();
        let directory = launch_directory
            .or_else(dirs::home_dir)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let helper_name = if cfg!(windows) {
            "versta.exe"
        } else {
            "versta"
        };
        let helper = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(PathBuf::from))
            .filter(|path| path.join(helper_name).is_file());

        let (sender, discovery) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(profiles::available(&profiles::variables(false)));
            repaint.request_repaint();
        });

        Self {
            intro_started: Some(std::time::Instant::now()),
            directory,
            launch_directory_requested,
            helper,
            discovery: Some(discovery),
            profiles: Vec::new(),
            shell_picker_fonts_ready: false,
            tabs: Vec::new(),
            active: 0,
            reveal_active_tab: false,
            next_id: 0,
            setup: None,
            setup_closing: None,
            settings_open: false,
            settings_closing: false,
            ssh: Default::default(),
            settings_page: crate::settings_ui::Page::General,
            settings_error: None,
            dialog_backdrop: gl.map_or_else(Backdrop::default, Backdrop::new),
            recording: None,
            paste_until: 0.0,
            preferences: Preferences::load(),
            search: None,
            focus_terminal: false,
            tab_slide: None,
            pane_transition: None,
            horizon: Horizon::new(ctx),
        }
    }

    fn open(&mut self, setup: Setup, ctx: &egui::Context) {
        let Some(profile) = self.profiles.get(setup.profile).cloned() else {
            return;
        };
        self.launch_tab(setup, profile, false, ctx);
    }

    fn launch_tab(&mut self, setup: Setup, profile: Profile, ssh: bool, ctx: &egui::Context) {
        let remote = ssh.then(|| profile.clone());
        let directory = setup.directory.clone();
        let helper = if ssh { None } else { self.helper.clone() };
        let repaint = ctx.clone();
        let (sender, result) = mpsc::channel();
        std::thread::spawn(move || {
            let session =
                session::launch(profile, directory, helper, setup.inherit, repaint.clone());
            let _ = sender.send(session);
            repaint.request_repaint();
        });
        self.tabs.push(Tab {
            id: self.next_id,
            profile: setup.profile,
            remote,
            directory: setup.directory,
            inherit: setup.inherit,
            state: TabState::Starting(result),
            opened_at: ctx.input(|input| input.time),
            closing_since: None,
        });
        self.next_id += 1;
        self.active = self.tabs.len() - 1;
        self.reveal_active_tab = true;
        self.pane_transition = None;
        self.focus_terminal = true;
    }

    fn default_profile(&self) -> usize {
        self.preferences
            .default_shell
            .as_ref()
            .and_then(|id| self.profiles.iter().position(|profile| &profile.id == id))
            .unwrap_or(0)
    }

    fn open_default(&mut self, ctx: &egui::Context) {
        let setup = Setup {
            profile: self.default_profile(),
            ..self.current_setup()
        };
        self.open(setup, ctx);
    }

    fn terminal_shortcut(&mut self, action: ShortcutAction, ctx: &egui::Context) {
        let Some(TabState::Running(terminal)) =
            self.tabs.get_mut(self.active).map(|tab| &mut tab.state)
        else {
            return;
        };
        match action {
            ShortcutAction::Copy => {
                if let Some(text) = terminal.terminal().selection_text() {
                    ctx.copy_text(text);
                }
            }
            ShortcutAction::Paste => {
                self.paste_until = ctx.input(|input| input.time) + 0.5;
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            ShortcutAction::SelectAll => {
                let screen = terminal.terminal_mut();
                let old_offset = screen.display_offset();
                let (cols, rows) = screen.size();
                screen.scroll_display(screen.scrollback_len() as i32);
                screen.selection_start(0, 0, SelectionKind::Stream);
                screen.scroll_to_bottom();
                screen.selection_update(usize::from(rows - 1), usize::from(cols - 1));
                screen.selection_finish();
                screen.scroll_display(old_offset as i32);
            }
            ShortcutAction::Interrupt => {
                terminal.terminal_mut().selection_clear();
                let _ = terminal.input_mut().write_bytes(b"\x03");
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn current_setup(&self) -> Setup {
        self.tabs.get(self.active).map_or_else(
            || Setup {
                profile: self.default_profile(),
                directory: self.directory.clone(),
                inherit: false,
            },
            |tab| Setup {
                profile: tab.profile,
                directory: tab.directory.clone(),
                inherit: tab.inherit,
            },
        )
    }

    fn close(&mut self, index: usize) {
        self.tabs.remove(index);
        if index < self.active || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus_terminal = true;
    }

    fn begin_close(&mut self, index: usize, ctx: &egui::Context) {
        self.tabs[index]
            .closing_since
            .get_or_insert_with(|| ctx.input(|input| input.time));
        ctx.request_repaint();
    }

    fn open_setup(&mut self, ctx: &egui::Context) {
        self.setup = Some(self.current_setup());
        self.setup_closing = None;
        ctx.request_repaint();
    }

    fn select_tab(&mut self, index: usize, ctx: &egui::Context) {
        if index != self.active {
            let ready = matches!(self.tabs[index].state, TabState::Running(_))
                && matches!(self.tabs[self.active].state, TabState::Running(_));
            self.pane_transition =
                ready.then(|| (self.tabs[self.active].id, ctx.input(|input| input.time)));
            self.active = index;
            self.reveal_active_tab = true;
        }
        self.restore_input_focus();
    }

    fn restore_input_focus(&mut self) {
        self.focus_terminal = self.search.is_none();
        if let Some(search) = &mut self.search {
            search.focus = true;
        }
    }

    fn cycle_tab(&mut self, backwards: bool, ctx: &egui::Context) {
        let count = self.tabs.len();
        let mut indices = (1..count)
            .map(|offset| (self.active + if backwards { count - offset } else { offset }) % count);
        if let Some(index) = indices.find(|&index| self.tabs[index].closing_since.is_none()) {
            self.select_tab(index, ctx);
        }
    }

    fn open_search(&mut self, ctx: &egui::Context) {
        if matches!(
            self.tabs.get(self.active).map(|tab| &tab.state),
            Some(TabState::Running(_))
        ) {
            self.search
                .get_or_insert_with(|| SearchPanel {
                    opened_at: ctx.input(|input| input.time),
                    ..SearchPanel::default()
                })
                .focus = true;
        }
    }

    fn settings_button(&mut self, ui: &mut Ui) {
        let (tile, settings) = ui.allocate_exact_size(egui::Vec2::splat(30.0), Sense::click());
        settings.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Settings"));
        let hover = ui
            .ctx()
            .animate_bool_with_time(settings.id, settings.hovered(), 0.15);
        let painter = ui.painter();
        painter.rect_filled(tile, 7.0, HOVER.gamma_multiply(hover));
        if settings.has_focus() {
            painter.rect_stroke(
                tile,
                7.0,
                Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        glyph(
            painter,
            Icon::Settings,
            tile.center(),
            8.0,
            MUTED.lerp_to_gamma(ACCENT, hover),
        );
        if settings.on_hover_text("Settings").clicked() {
            self.settings_open = true;
            self.settings_closing = false;
        }
    }

    fn search_button(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let label = bindings()
            .iter()
            .find(|binding| binding.action == ShortcutAction::Find)
            .map(|binding| {
                format!(
                    "Find in terminal ({})",
                    ui.ctx()
                        .format_shortcut(&self.preferences.shortcut(binding))
                )
            })
            .unwrap_or_else(|| "Find in terminal".to_owned());
        let enabled = !self.settings_open
            && self.setup.is_none()
            && matches!(
                self.tabs.get(self.active).map(|tab| &tab.state),
                Some(TabState::Running(_))
            );
        ui.add_enabled_ui(enabled, |ui| {
            let (rect, button) = ui.allocate_exact_size(size, Sense::click());
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
            let active = self.search.is_some() || button.has_focus();
            let tint = if active { ACCENT } else { MUTED };
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                9.0,
                FIELD.lerp_to_gamma(HOVER, hover_progress(ui, &button)),
            );
            painter.rect_stroke(
                rect,
                9.0,
                Stroke::new(1.0, if active { ACCENT } else { LINE }),
                egui::StrokeKind::Inside,
            );
            text(
                painter,
                rect.left_center() + egui::vec2(12., 0.),
                "Find",
                syne_medium(13.),
                tint,
                38.,
            );
            glyph(
                painter,
                Icon::Search,
                rect.right_center() - egui::vec2(16., 0.),
                5.4,
                tint,
            );
            let button = button.on_hover_text(label);
            if button.clicked() {
                self.open_search(ui.ctx());
            }
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        let bounds = ui.max_rect();
        let landscape = egui::Rect::from_min_size(
            egui::pos2(bounds.right() - 751.0, bounds.top() - 10.0),
            egui::vec2(768.0, 54.0),
        );
        self.horizon.paint(ui, landscape);
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            #[cfg(target_os = "macos")]
            ui.add_space(66.0);
            #[cfg(windows)]
            crate::window_controls::show(ui);
            let (brand, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width() - 34.0, 32.0),
                Sense::click_and_drag(),
            );
            terminal_mark(
                ui.painter(),
                brand.left_center() + egui::vec2(9., 0.),
                16.,
            );
            text(
                ui.painter(),
                brand.left_center() + egui::vec2(26., 0.),
                "Versta Terminal",
                heading(16.0),
                INK,
                brand.width() - 26.,
            );
            if response.double_clicked() {
                let maximized = ui.input(|input| input.viewport().maximized.unwrap_or(false));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            } else if response.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            self.settings_button(ui);
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let tab_height = 38.0;
        let title_font = syne_medium(13.0);
        let folder_font = egui::FontId::proportional(12.0);
        let mut next = None;
        let mut close = None;
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), tab_height),
            Layout::left_to_right(Align::Center),
            |ui| {
            let tabs_width = (ui.available_width() - 162.0 - SEARCH_BUTTON_SIZE.x).max(0.0);
            if self.tabs.is_empty() {
                self.tab_slide = None;
            } else {
                ScrollArea::horizontal().max_width(tabs_width).max_height(tab_height)
                    .auto_shrink([true, true]).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = tab_height;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let painter = ui.painter().clone();
                        let track_origin = ui.cursor().left();
                        let collapsing = self.tabs.iter().any(|tab| tab.closing_since.is_some());
                        let now = ui.input(|input| input.time);
                        let metrics: Vec<_> = self.tabs.iter().map(|tab| {
                            let profile = tab.remote.as_ref().unwrap_or_else(||&self.profiles[tab.profile]);
                            let label_width = ui.painter().layout_no_wrap(profile.label.clone(), title_font.clone(), INK).size().x;
                            let path_width = ui.painter().layout_no_wrap(tab.location(true).into_owned(), folder_font.clone(), INK).size().x;
                            let width = (70.0 + label_width.max(path_width + 9.0).ceil()).clamp(140.0, 260.0);
                            let opacity = tab.closing_since.map_or(1.0, |start| {
                                1.0 - tab_easing(((now - start) / 0.18) as f32)
                            });
                            let scale = if self.tabs.len() == 1 { 1.0 } else { opacity };
                            (width, opacity, width * scale, 5.0 * scale)
                        }).collect();
                        let (_, marker_opacity, target_width, _) = metrics[self.active];
                        let target_x = metrics[..self.active].iter().map(|&(_, _, width, gap)| width + gap).sum();
                        let destination = egui::vec2(target_x, target_width);
                        let slide = self.tab_slide.get_or_insert(TabSlide { from: destination, destination, started: now });
                        let mut position = slide.position(now);
                        if collapsing {
                            *slide = TabSlide { from: destination, destination, started: now };
                            position = destination;
                        } else if slide.destination != destination {
                            *slide = TabSlide { from: position, destination, started: now };
                        }
                        if position != destination { ui.ctx().request_repaint(); }
                        let marker = egui::Rect::from_min_size(
                            egui::pos2(track_origin + position.x, ui.cursor().top()), egui::vec2(position.y, tab_height));
                        painter.rect_filled(marker, 11.0, ACCENT.gamma_multiply(marker_opacity));

                        for (index, (tab, &(width, opacity, occupied, gap))) in self.tabs.iter().zip(&metrics).enumerate() {
                            let profile = tab.remote.as_ref().unwrap_or_else(||&self.profiles[tab.profile]);
                            let active = index == self.active;
                            let directory = tab.location(false);
                            let folder = tab.location(true);
                            let (slot, _) = ui.allocate_exact_size(egui::vec2(occupied + gap, tab_height), Sense::hover());
                            if occupied <= 0.0 {
                                continue;
                            }
                            let top_left = slot.min;
                            let visible = egui::Rect::from_min_size(top_left, egui::vec2(occupied, tab_height));
                            let rect = egui::Rect::from_min_size(top_left, egui::vec2(width, tab_height));
                            if active && self.reveal_active_tab {
                                ui.scroll_to_rect(visible, None);
                                self.reveal_active_tab = false;
                            }
                            let close_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 15.0, rect.center().y), egui::Vec2::splat(24.0));
                            let select_rect = egui::Rect::from_min_max(rect.min, egui::pos2(close_rect.left(), rect.bottom()));
                            let select = ui.interact(select_rect, ui.make_persistent_id((tab.id, "select")), Sense::click());
                            let close_button = ui.interact(close_rect, ui.make_persistent_id((tab.id, "close")), Sense::click());
                            select.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, &profile.label));
                            close_button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close {}", profile.label)));

                            let tile = egui::Rect::from_center_size(rect.left_center() + egui::vec2(20.0, 0.0), egui::Vec2::splat(24.0));
                            let origin = rect.left_center() + egui::vec2(39.0, 0.0);
                            let ready = matches!(&tab.state, TabState::Running(terminal) if terminal.input().exit_code().is_none());
                            let path_start = if ready { 9.0 } else { 0.0 };
                            let tab_hover = ease_out(ui.ctx().animate_bool_with_time(select.id, select.hovered(), 0.15));
                            let close_hover = ease_out(ui.ctx().animate_bool_with_time(close_button.id, close_button.hovered(), 0.16));
                            let close_press = ease_out(ui.ctx().animate_bool_with_time(close_button.id.with("press"), close_button.is_pointer_button_down_on(), 0.09));
                            let reveal = ease_out(((now - tab.opened_at) / 0.14) as f32);
                            if reveal < 1.0 {
                                ui.ctx().request_repaint();
                            }
                            // Paint contrasting content against the indicator's current position,
                            // using non-overlapping clips so the glyphs keep a single baseline.
                            let left = marker.left().clamp(visible.left(), visible.right());
                            let right = marker.right().clamp(visible.left(), visible.right());
                            let contrast = marker_opacity >= 0.5;
                            for (start, end, lit) in [
                                (visible.left(), left, false),
                                (left, right, contrast),
                                (right, visible.right(), false),
                            ] {
                                if end <= start { continue; }
                                let clip = egui::Rect::from_min_max(egui::pos2(start, visible.top()), egui::pos2(end, visible.bottom()));
                                let mut face = painter.with_clip_rect(clip);
                                face.set_opacity(opacity * reveal);
                                let tint = if lit { DARK } else { INK };
                                if tab_hover > 0.0 {
                                    let strength = if lit { 0.45 } else { 0.14 };
                                    face.rect_filled(rect, 11.0, INK.gamma_multiply(strength * tab_hover));
                                }
                                if select.has_focus() {
                                    face.rect_stroke(select_rect.shrink(2.0), 5.0, Stroke::new(1.0, tint), egui::StrokeKind::Inside);
                                }
                                let (tile_fill, tile_edge) = if lit { (Color32::from_black_alpha(20), Color32::from_black_alpha(46)) } else { (PANEL, LINE) };
                                icon_tile(&face, tile, if tab.remote.is_some(){Icon::Monitor}else{Icon::Terminal}, tint, tile_fill, tile_edge);
                                text(&face, origin - egui::vec2(0.0, 7.0), &profile.label, title_font.clone(), tint, width - 68.0);
                                if ready {
                                    face.circle_filled(origin + egui::vec2(2.0, 8.0), 2.5, if lit { DARK.lerp_to_gamma(SUCCESS, 0.45) } else { SUCCESS });
                                }
                                let location_tint = if lit { Color32::from_gray(72) } else { MUTED };
                                text(&face, origin + egui::vec2(path_start, 8.0), &folder, folder_font.clone(), location_tint, width - 68.0 - path_start);
                                if close_button.has_focus() {
                                    face.rect_stroke(close_rect, 5.0, Stroke::new(1.0, tint), egui::StrokeKind::Inside);
                                }
                                tab_close_glyph(&face, close_rect.center(), close_hover, close_press, tint);
                            }
                            if tab.closing_since.is_none() {
                                if select.clicked() { next = Some(index); }
                                if close_button.clicked() || select.middle_clicked() { close = Some(index); }
                            }
                            select.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(directory.as_ref());
                            close_button.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Close tab");
                        }
                    });
                });
            }
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_enabled_ui(!self.profiles.is_empty(), |ui| {
                if tab_action(ui, "New tab", false, false).clicked() {
                    self.open_default(ui.ctx());
                }
                let picker_open = self.setup.is_some() && self.setup_closing.is_none();
                if tab_action(ui, "New terminal options", true, picker_open).clicked() {
                    self.open_setup(ui.ctx());
                }
            });
            let row_center = ui.max_rect().top() + tab_height * 0.5;
            let center = egui::pos2(
                ui.max_rect().right() - SEARCH_BUTTON_SIZE.x * 0.5,
                row_center,
            );
            let search = egui::Rect::from_center_size(center, SEARCH_BUTTON_SIZE);
            let ssh=egui::Rect::from_center_size(search.center()-egui::vec2(84.,0.),search.size());
            let button=ui.interact(ssh,ui.make_persistent_id("ssh-hosts"),Sense::click());
            button.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,"SSH hosts"));
            let hover=hover_progress(ui,&button);
            let tint=MUTED.lerp_to_gamma(INK,hover);
            ui.painter().rect(ssh,9.,FIELD.lerp_to_gamma(HOVER,hover),Stroke::new(1.,LINE.lerp_to_gamma(MUTED,hover)),egui::StrokeKind::Inside);
            glyph(ui.painter(),Icon::Monitor,ssh.left_center()+egui::vec2(18.,0.),6.,tint);
            text(ui.painter(),ssh.left_center()+egui::vec2(34.,0.),"SSH",syne_medium(13.),tint,42.);
            if button.on_hover_text("SSH hosts").clicked(){
                self.ssh.open=true;
                self.ssh.closing=false;
                ui.ctx().request_repaint();
            }
            let mut search_ui = ui.new_child(egui::UiBuilder::new().max_rect(search));
            self.search_button(&mut search_ui, SEARCH_BUTTON_SIZE);
        });
        if let Some(index) = next {
            self.select_tab(index, ui.ctx());
        }
        if let Some(index) = close {
            self.begin_close(index, ui.ctx());
        }
    }

    fn top_panels(&mut self, ui: &mut Ui, chrome: Frame) {
        egui::Panel::top("titlebar")
            .exact_size(TITLEBAR_HEIGHT)
            .frame(chrome.inner_margin(Margin::symmetric(17, 10)))
            .show(ui, |ui| self.header(ui));
        egui::Panel::top("tabs")
            .exact_size(64.0)
            .frame(chrome.inner_margin(Margin::symmetric(17, 13)))
            .show(ui, |ui| self.tabs(ui));
    }

    fn status(&self, ui: &mut Ui) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::hover());
        let painter = ui.painter();
        let directory = self
            .tabs
            .get(self.active)
            .map_or_else(|| "Local".into(), |tab| tab.location(false));
        glyph(
            painter,
            if self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.remote.is_some())
            {
                Icon::Monitor
            } else {
                Icon::Folder
            },
            rect.left_center() + egui::vec2(6.0, 0.0),
            5.8,
            MUTED,
        );
        text(
            painter,
            rect.left_center() + egui::vec2(21.0, 0.0),
            &directory,
            egui::FontId::proportional(13.0),
            MUTED,
            rect.width() - 175.0,
        );
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let (status, ready) = match &tab.state {
            TabState::Starting(_) => ("Starting…".into(), false),
            TabState::Failed(_) => ("Failed".into(), false),
            TabState::Running(terminal) => terminal.input().exit_code().map_or_else(
                || ("Running".into(), true),
                |code| (format!("Exited with code {code}"), false),
            ),
        };
        let color = if ready { SUCCESS } else { MUTED };
        let galley = painter.layout_no_wrap(status, egui::FontId::proportional(12.0), color);
        let pos = Align2::RIGHT_CENTER
            .anchor_size(rect.right_center() - egui::vec2(9., 0.), galley.size())
            .min;
        let dot = egui::pos2(pos.x - 11.0, rect.center().y);
        let badge = egui::Rect::from_min_max(egui::pos2(dot.x - 10., rect.top()), rect.max);
        painter.rect_filled(badge, 10., color.gamma_multiply(0.10));
        if ready {
            painter.circle_filled(dot, 3.0, SUCCESS);
        } else {
            painter.circle_stroke(dot, 2.7, Stroke::new(1.0, MUTED));
        }
        painter.galley(pos, galley, color);
    }

    fn workspace(&mut self, ui: &mut Ui) {
        if self.tabs.is_empty() {
            self.empty_workspace(ui);
            return;
        }

        let rect = ui.available_rect_before_wrap();
        let now = ui.input(|input| input.time);
        let transition = self.pane_transition.and_then(|(previous, started)| {
            ((now - started) < 0.26 && self.tabs.iter().any(|tab| tab.id == previous)).then(|| {
                (
                    previous,
                    motion(((now - started) / 0.26) as f32, [0.42, 0.0, 0.58, 1.0]),
                )
            })
        });
        if transition.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.pane_transition = None;
        }
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let TabState::Running(terminal) = &mut tab.state else {
                continue;
            };
            if index != self.active {
                terminal.terminal_mut().clear_search();
                ui.ctx().animate_bool_with_time(
                    ui.scope_id().with(("terminal-visible", tab.id)),
                    false,
                    0.0,
                );
                let builder = egui::UiBuilder::new().id_salt(tab.id).max_rect(rect);
                if let Some((_, progress)) = transition.filter(|(previous, _)| *previous == tab.id)
                {
                    let mut background = ui.new_child(builder);
                    background.disable();
                    background.set_opacity(1.0 - progress);
                    show_terminal(&mut background, terminal);
                } else {
                    let mut background = ui.new_child(builder.invisible());
                    terminal.show(&mut background);
                }
            }
        }

        let tab = &mut self.tabs[self.active];
        match &mut tab.state {
            TabState::Starting(_) => {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
            }
            TabState::Failed(error) => {
                ui.label("Could not start shell");
                ui.label(RichText::new(error.as_str()).color(MUTED));
                if tab.remote.is_some() {
                    if ui.button("SSH hosts").clicked() {
                        self.ssh.open = true;
                    }
                } else if ui.button("Change profile or folder").clicked() {
                    self.open_setup(ui.ctx());
                }
            }
            TabState::Running(terminal) => {
                let mut surface =
                    ui.new_child(egui::UiBuilder::new().id_salt(tab.id).max_rect(rect));
                let fade = ui.ctx().animate_bool_with_time(
                    ui.scope_id().with(("terminal-visible", tab.id)),
                    true,
                    0.26,
                );
                surface.set_opacity(
                    transition
                        .map_or_else(|| 0.35 + 0.65 * ease_out(fade), |(_, progress)| progress),
                );
                if self.ssh.open || self.settings_open || self.setup.is_some() {
                    surface.disable();
                }
                if !self.ssh.open
                    && !self.settings_open
                    && self.setup.is_none()
                    && self.search.is_none()
                {
                    let screen = terminal.terminal_mut();
                    if screen.selection().is_some()
                        && (surface
                            .input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
                            || surface.input(|input| {
                                input.events.iter().any(|event| {
                                    matches!(event, egui::Event::Text(_) | egui::Event::Paste(_))
                                })
                            }))
                    {
                        screen.selection_clear();
                    }
                }
                let response = show_terminal(&mut surface, terminal);
                if !self.ssh.open
                    && !self.settings_open
                    && self.setup.is_none()
                    && self
                        .search
                        .as_mut()
                        .is_some_and(|search| show_search(ui.ctx(), rect, tab.id, terminal, search))
                {
                    terminal.terminal_mut().clear_search();
                    self.search = None;
                    self.focus_terminal = true;
                }
                if !self.ssh.open
                    && !self.settings_open
                    && self.setup.is_none()
                    && self.search.is_none()
                    && self.focus_terminal
                {
                    response.request_focus();
                    self.focus_terminal = false;
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    fn empty_workspace(&mut self, ui: &mut Ui) {
        let width = ui.available_width().min(238.0);
        let left = (ui.available_width() - width) * 0.5;
        ui.add_space(((ui.available_height() - 108.0) * 0.5).max(0.0));
        ui.horizontal(|ui| {
            ui.add_space(left);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 124.0),
                Layout::top_down(Align::Min),
                |ui| {
                    let ready = !self.profiles.is_empty();
                    let title = if self.discovery.is_some() {
                        "Finding installed shells…"
                    } else if ready {
                        "Open a terminal"
                    } else {
                        "No supported shell found"
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (tile, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(40.0), Sense::hover());
                        icon_tile(
                            ui.painter(),
                            tile,
                            Icon::Terminal,
                            ACCENT,
                            PANEL.gamma_multiply(0.65),
                            BORDER,
                        );
                        ui.label(RichText::new(title).font(syne_medium(20.0)));
                    });
                    if ready {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if dialog_button(ui, "New tab", 96.0, true).clicked() {
                                self.open_default(ui.ctx());
                            }
                            if dialog_button(ui, "Choose shell", 113.0, false).clicked() {
                                self.open_setup(ui.ctx());
                            }
                        });
                    }
                },
            );
        });
    }
}

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|input| input.time);
        for index in (0..self.tabs.len()).rev() {
            if let Some(start) = self.tabs[index].closing_since {
                if now - start >= 0.18 {
                    self.close(index);
                } else {
                    ctx.request_repaint();
                }
            }
        }
        if let Some(discovery) = &self.discovery {
            match discovery.try_recv() {
                Ok(profiles) => {
                    self.discovery = None;
                    self.profiles = profiles;
                    if (self.preferences.open_tab_on_launch || self.launch_directory_requested)
                        && !self.profiles.is_empty()
                    {
                        self.open_default(ctx);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.discovery = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        for tab in &mut self.tabs {
            if let TabState::Starting(receiver) = &tab.state {
                let state = match receiver.try_recv() {
                    Ok(Ok(session)) => TabState::Running(Box::new(terminal(session))),
                    Ok(Err(error)) => TabState::Failed(error),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        TabState::Failed("Shell launcher stopped.".into())
                    }
                    Err(mpsc::TryRecvError::Empty) => continue,
                };
                tab.state = state;
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, native: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.shell_picker_fonts_ready && !self.profiles.is_empty() {
            // Prime the glyph cache when the shells are discovered so the
            // first appearance of the picker doesn't pay for text rasterization.
            let painter = ui.painter();
            for profile in &self.profiles {
                let _ = painter.layout_job(shell_preview(profile, f32::INFINITY));
                let _ = painter.layout_no_wrap(profile.label.clone(), syne_medium(13.0), INK);
                let _ = painter.layout_no_wrap(
                    profile.description.clone(),
                    egui::FontId::proportional(12.0),
                    MUTED,
                );
            }
            let _ = painter.layout_no_wrap(
                self.directory.to_string_lossy().into_owned(),
                egui::FontId::monospace(12.0),
                MUTED,
            );
            self.shell_picker_fonts_ready = true;
        }
        if let Some(recording) = &mut self.recording {
            if recording.capture(&ctx, &mut self.preferences) {
                self.recording = None;
            }
        } else if self.setup.is_none() && !self.ssh.open {
            let terminal_active = !self.settings_open && self.search.is_none();
            let paste_requested = ctx.input(|input| input.time < self.paste_until);
            for action in take_app_shortcuts(
                &ctx,
                &self.preferences,
                self.settings_open,
                terminal_active,
                paste_requested,
            ) {
                match action {
                    ShortcutAction::Settings => {
                        self.settings_closing = self.settings_open && !self.settings_closing;
                        self.settings_open = true;
                        break;
                    }
                    ShortcutAction::NewTab => self.open_default(&ctx),
                    ShortcutAction::NewTerminalOptions if !self.profiles.is_empty() => {
                        self.open_setup(&ctx)
                    }
                    ShortcutAction::CloseTab if !self.tabs.is_empty() => {
                        self.begin_close(self.active, &ctx)
                    }
                    ShortcutAction::NextTab => self.cycle_tab(false, &ctx),
                    ShortcutAction::PreviousTab => self.cycle_tab(true, &ctx),
                    ShortcutAction::Find => self.open_search(&ctx),
                    action if action.is_terminal() => self.terminal_shortcut(action, &ctx),
                    _ => {}
                }
            }
        }

        self.horizon.update(&ctx);
        let chrome = Frame::new()
            .fill(ELEVATED.gamma_multiply(0.94))
            .inner_margin(Margin::symmetric(17, 5));
        native.set_traffic_lights_position(&ctx, egui::Rangef::new(0.0, TITLEBAR_HEIGHT), 17.0);
        self.top_panels(ui, chrome);
        egui::Panel::bottom("status")
            .exact_size(32.0)
            .frame(chrome)
            .show(ui, |ui| self.status(ui));
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_black_alpha(212))
                    .inner_margin(Margin {
                        left: 8,
                        top: 6,
                        right: 0,
                        bottom: 0,
                    }),
            )
            .show(ui, |ui| self.workspace(ui));

        let setup_opacity = ease_out(ctx.animate_bool_with_time(
            Id::unique("new-terminal-appearance"),
            self.setup.is_some() && self.setup_closing.is_none(),
            0.2,
        ));
        if setup_opacity == 0.0 {
            if let Some(action) = self.setup_closing.take() {
                let setup = self.setup.take();
                if let (SetupAction::Open, Some(setup)) = (action, setup) {
                    self.open(setup, &ctx);
                }
                self.focus_terminal = true;
            }
        }
        if let Some(setup) = &mut self.setup {
            let action = show_setup(
                &ctx,
                native,
                &self.profiles,
                setup,
                setup_opacity,
                8.0 * (1.0 - setup_opacity),
                self.setup_closing.is_some(),
            );
            if self.setup_closing.is_none() && !matches!(action, SetupAction::None) {
                self.setup_closing = Some(action);
                ctx.request_repaint();
            }
        }
        let was_open = self.ssh.open;
        if let Some(profile) = self.ssh.show(&ctx, &mut self.preferences) {
            self.search = None;
            let setup = Setup {
                profile: self.default_profile(),
                directory: self.directory.clone(),
                inherit: true,
            };
            self.launch_tab(setup, profile, true, &ctx);
        }
        if was_open && !self.ssh.open {
            self.restore_input_focus();
        }
        let settings_progress = ease_out(ctx.animate_bool_with_time(
            Id::unique("settings-appearance"),
            self.settings_open && !self.settings_closing,
            0.24,
        ));
        if self.settings_closing && settings_progress == 0.0 {
            self.settings_open = false;
            self.settings_closing = false;
            self.restore_input_focus();
            ctx.request_repaint();
        }
        if self.settings_open
            && crate::settings_ui::show(
                &ctx,
                settings_progress,
                &self.profiles,
                &mut self.preferences,
                &mut self.settings_page,
                &mut self.settings_error,
                &mut self.recording,
                self.settings_closing,
            )
        {
            self.settings_closing = true;
            ctx.request_repaint();
        }
        if let Some(recording) = &self.recording {
            recording.show(&ctx, &self.dialog_backdrop);
        }
        #[cfg(windows)]
        crate::window_controls::resize(&ctx);
        if let Some(start) = self.intro_started {
            let t = start.elapsed().as_secs_f32();
            if t >= 0.8 || ctx.input(|i| i.pointer.any_pressed() || !i.keys_down.is_empty()) {
                self.intro_started = None;
            } else {
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground, Id::unique("startup-prompt"),
                ));
                let screen = ctx.viewport_rect();
                let fade = 1.0 - ease_out((t - 0.42) / 0.38);
                painter.rect_filled(screen, 0., ELEVATED.gamma_multiply(fade));
                let center = screen.center();
                let title = painter.layout_no_wrap("Versta Terminal".into(), heading(26.), INK);
                let origin = center - title.size() * 0.5;
                let reveal = ease_out(t / 0.38);
                let edge = origin.x + title.size().x * reveal;
                let clip = egui::Rect::from_min_max(screen.min, egui::pos2(edge, screen.max.y));
                let mut lettering = painter.with_clip_rect(clip);
                lettering.set_opacity(fade);
                lettering.galley(origin, title, INK);
                painter.vline(edge + 4., center.y - 12. ..=center.y + 12.,
                    Stroke::new(2., ACCENT.gamma_multiply(fade)));
                ctx.request_repaint();
            }
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.dialog_backdrop.destroy(gl);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

fn show_terminal<I: TerminalInput>(
    ui: &mut Ui,
    terminal: &mut TerminalRuntime<I>,
) -> egui::Response {
    let layer = ui.layer_id();
    let start = ui
        .ctx()
        .graphics_mut(|layers| layers.entry(layer).next_idx());
    let response = terminal.show(ui).response;
    let screen = terminal.terminal_mut();
    if screen.selection().is_some()
        && !ui.input(|input| input.pointer.primary_down())
        && !screen.has_non_empty_selection()
    {
        screen.selection_clear();
        ui.ctx().request_repaint();
    }

    // The widget emits a full-size background quad before individual ANSI cell backgrounds.
    // Leave the native window's tint visible through that quad, without fading text or ANSI colors.
    let tolerance = 1.0 / ui.ctx().pixels_per_point();
    let [red, green, blue] = terminal.config().theme.scheme.background;
    let default_background = Color32::from_rgb(red, green, blue).gamma_multiply(ui.opacity());
    let enabled = ui.is_enabled();
    ui.ctx().graphics_mut(|layers| {
        let list = layers.entry(layer);
        for index in start.0..list.next_idx().0 {
            let mut found = false;
            list.mutate_shape(egui::layers::ShapeIdx(index), |clipped| {
                if let egui::Shape::Mesh(mesh) = &mut clipped.shape {
                    if let Some(quad) = mesh.vertices.get(..4) {
                        if mesh.indices.starts_with(&[0, 1, 2, 2, 1, 3])
                            && (!enabled || quad[0].color == default_background)
                            && quad.iter().all(|vertex| {
                                vertex.color == quad[0].color && vertex.uv == egui::epaint::WHITE_UV
                            })
                            && quad[0].pos.distance(response.rect.min) <= tolerance
                            && quad[3].pos.distance(response.rect.max) <= tolerance
                        {
                            let mesh = std::sync::Arc::make_mut(mesh);
                            mesh.indices.drain(..6);
                            found = true;
                        }
                    }
                }
            });
            if found {
                break;
            }
        }
    });
    response
}

fn terminal(session: Session) -> TerminalRuntime<Session> {
    let mut config = TerminalConfig {
        scrollback_limit: 6000,
        cursor_shape: CursorShape::Bar,
        copy_behavior: if cfg!(target_os = "macos") {
            CopyBehavior::CopyIfSelectionElseSendEtx
        } else {
            CopyBehavior::AlwaysSendEtx
        },
        osc52_write_enabled: false,
        idle_poll_interval_ms: 0,
        ..TerminalConfig::default()
    };
    let palette = &mut config.theme.scheme;
    palette.background = [0; 3];
    palette.foreground = [247; 3];
    palette.cursor = [ACCENT.r(), ACCENT.g(), ACCENT.b()];
    palette.selection_bg = [SELECTION.r(); 3];
    palette.ansi[..9].copy_from_slice(&[
        [39; 3],
        [227, 138, 128],
        [165, 190, 140],
        [219, 195, 142],
        [147, 170, 221],
        [205, 163, 210],
        [144, 200, 192],
        [233; 3],
        [133; 3],
    ]);
    TerminalRuntime::with_config(session, config)
}

fn show_search<I: TerminalInput>(
    ctx: &egui::Context,
    workspace: egui::Rect,
    tab: usize,
    terminal: &mut TerminalRuntime<I>,
    search: &mut SearchPanel,
) -> bool {
    let width = workspace.width().min(412.0);
    let screen = terminal.terminal_mut();
    let mut dirty = search.tab != Some(tab);
    search.tab = Some(tab);
    let total = screen.search_matches().len();
    let mut close = false;
    let mut step = 0;
    let progress = ease_out(((ctx.input(|input| input.time) - search.opened_at) / 0.16) as f32);
    if progress < 1.0 {
        ctx.request_repaint();
    }
    let overlay = egui::Area::new(Id::unique("terminal-search"))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(egui::pos2(
            workspace.right() - width,
            workspace.top() - 4.0 * (1.0 - progress),
        ))
        .show(ctx, |ui| {
            ui.set_opacity(progress);
            Frame::new()
                .fill(overlay_surface())
                .corner_radius(12)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    let content_width = width - 18.0;
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let input_id = Id::unique("terminal-search-input");
                            let (icon, _) =
                                ui.allocate_exact_size(egui::vec2(16.0, 32.0), Sense::hover());
                            glyph(ui.painter(), Icon::Search, icon.center(), 5.2, MUTED);
                            let count = if search.query.is_empty() {
                                String::new()
                            } else if total == 0 {
                                "No matches".into()
                            } else {
                                format!(
                                    "{} / {}",
                                    screen
                                        .active_search_match_index()
                                        .map_or(0, |index| index + 1),
                                    total
                                )
                            };
                            let count = (!count.is_empty()).then(|| {
                                ui.painter().layout_no_wrap(
                                    count,
                                    egui::FontId::proportional(12.0),
                                    MUTED,
                                )
                            });
                            let count_width =
                                count.as_ref().map_or(0.0, |galley| galley.size().x + 4.0);
                            // Reserve the fixed icon, divider, buttons and gaps before sizing the input.
                            let field_width = (content_width - 121.0 - count_width).max(56.0);
                            let field = egui::TextEdit::singleline(&mut search.query)
                                .id(input_id)
                                .font(egui::FontId::proportional(13.0))
                                .frame(Frame::NONE)
                                .margin(Margin::ZERO)
                                .align(Align2::LEFT_CENTER)
                                .return_key(None)
                                .hint_text("Find in terminal")
                                .desired_width(field_width)
                                .min_size(egui::vec2(field_width, 32.0));
                            let response = ui.add(field);
                            if search.focus {
                                response.request_focus();
                                search.focus = false;
                            }
                            if response.has_focus()
                                && ctx.input(|input| input.key_pressed(Key::Enter))
                            {
                                step = if ctx.input(|input| input.modifiers.shift) {
                                    -1
                                } else {
                                    1
                                };
                                response.request_focus();
                            }
                            dirty |= response.changed();
                            if let Some(count) = count {
                                let (bounds, _) =
                                    ui.allocate_exact_size(count.size(), Sense::hover());
                                ui.painter().galley(bounds.min, count, MUTED);
                            }
                            ui.add_enabled_ui(total > 0, |ui| {
                                if icon_button(ui, "Previous match", Icon::Up, 28.0, false)
                                    .clicked()
                                {
                                    step = -1;
                                }
                                if icon_button(ui, "Next match", Icon::Down, 28.0, false).clicked()
                                {
                                    step = 1;
                                }
                            });
                            let (divider, _) =
                                ui.allocate_exact_size(egui::vec2(1.0, 16.0), Sense::hover());
                            ui.painter().vline(
                                divider.center().x,
                                divider.y_range(),
                                Stroke::new(1.0, LINE),
                            );
                            close |=
                                icon_button(ui, "Close search", Icon::Close, 28.0, false).clicked();
                        },
                    );
                });
        });
    if dirty {
        if search.query.is_empty() {
            screen.clear_search();
        } else {
            let _ = screen.search(&SearchQuery::literal(&search.query).with_case_sensitive(false));
        }
        ctx.request_repaint();
    }
    if step != 0 {
        if step < 0 {
            screen.prev_search_match();
        } else {
            screen.next_search_match();
        }
        ctx.request_repaint();
    }
    close
        || ctx.input(|input| {
            input.key_pressed(Key::Escape)
                || (input.pointer.primary_clicked()
                    && input.pointer.interact_pos().is_some_and(|pos| {
                        workspace.contains(pos) && !overlay.response.rect.contains(pos)
                    }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use std::time::{Duration, Instant};

    #[cfg(windows)]
    #[test]
    fn tab_shortcuts_distinguish_shift_and_preserve_shell_interrupt() {
        let ctx = egui::Context::default();
        let key = |key, modifiers, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let input = egui::RawInput {
            events: vec![
                key(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT, true),
                key(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT, false),
                key(Key::Tab, Modifiers::CTRL, true),
                key(Key::Comma, Modifiers::CTRL, true),
                key(Key::F, Modifiers::CTRL, true),
                key(Key::F, Modifiers::CTRL, false),
                key(Key::F, Modifiers::CTRL | Modifiers::SHIFT, true),
                key(Key::C, Modifiers::CTRL, true),
            ],
            ..Default::default()
        };
        ctx.run_ui(input, |_| {
            assert!(matches!(
                take_app_shortcuts(&ctx, &Preferences::load_from(None), false, false, false)
                    .as_slice(),
                [
                    ShortcutAction::PreviousTab,
                    ShortcutAction::NextTab,
                    ShortcutAction::Settings,
                    ShortcutAction::Find,
                    ShortcutAction::Find
                ]
            ));
            assert!(ctx.input(|input| input.key_pressed(Key::C)));
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn setup_shell_names_fit_in_their_cards() {
        let ctx = egui::Context::default();
        set_fonts(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(620.0, 395.0),
            )),
            ..Default::default()
        };
        let shells = [
            ("powershell", "Windows PowerShell"),
            ("cmd", "Command Prompt"),
        ];
        let output = ctx.run_ui(input, |ui| {
            ui.horizontal(|ui| {
                for (id, label) in shells {
                    shell_card(
                        ui,
                        &Profile {
                            id: id.into(),
                            label: label.into(),
                            description: String::new(),
                            executable: PathBuf::new(),
                            args: Vec::new(),
                            guest: false,
                        },
                        256.0,
                        id == "powershell",
                    );
                }
            });
        });
        for (_, name) in shells {
            let title = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(title) if title.galley.text() == name => Some(title),
                    _ => None,
                })
                .expect("shell name");
            assert!(!title.galley.elided);
        }
        output.drop_without_applying_deltas();
    }

    #[test]
    fn search_text_divider_and_buttons_share_a_centerline() {
        let ctx = egui::Context::default();
        set_fonts(&ctx);
        let buffer = egui_xterm::RingBufferInput::from_bytes(b"match match");
        let mut terminal = TerminalRuntime::with_config(buffer, TerminalConfig::default());
        let mut search = SearchPanel::default();
        for (frame, query) in ["", "", "match", "match"].into_iter().enumerate() {
            search.query = query.into();
            let input = egui::RawInput {
                time: Some(1.0 + frame as f64 * 0.1),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 395.0),
                )),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                show_terminal(ui, &mut terminal);
                let workspace =
                    egui::Rect::from_min_max(egui::pos2(17.0, 127.0), egui::pos2(623.0, 365.0));
                show_search(&ctx, workspace, 0, &mut terminal, &mut search);
            });
            if frame % 2 == 1 {
                let mut label = None;
                let mut divider = None;
                let mut close = None;
                for clipped in &output.shapes {
                    match &clipped.shape {
                        egui::Shape::Text(shape)
                            if shape.galley.text()
                                == if query.is_empty() {
                                    "Find in terminal"
                                } else {
                                    query
                                } =>
                        {
                            label = Some(shape.pos.y + shape.galley.size().y / 2.0);
                        }
                        egui::Shape::LineSegment { points, .. }
                            if points[0].x > 500.0 && points[1].y - points[0].y == 16.0 =>
                        {
                            divider = Some((points[0].y + points[1].y) / 2.0);
                        }
                        egui::Shape::LineSegment { points, .. }
                            if points[0].x > 590.0 && (points[1].y - points[0].y).abs() > 7.0 =>
                        {
                            close = Some((points[0].y + points[1].y) / 2.0);
                        }
                        _ => {}
                    }
                }
                let center = divider.expect("search divider");
                assert!((label.expect("search text") - center).abs() <= 1.0);
                assert!((close.expect("search close button") - center).abs() <= 1.0);
            }
            output.drop_without_applying_deltas();
        }
    }

    #[test]
    fn tab_indicator_moves_and_closing_tab_collapses_without_height_change() {
        let ctx = egui::Context::default();
        let mut desktop = Desktop::new(&ctx, None);
        desktop.discovery = None;
        desktop.profiles = vec![Profile {
            id: "test".into(),
            label: "Windows PowerShell".into(),
            description: String::new(),
            executable: PathBuf::new(),
            args: Vec::new(),
            guest: false,
        }];
        desktop.tabs = (0..2)
            .map(|id| Tab {
                remote: None,
                id,
                profile: 0,
                directory: PathBuf::from("C:/"),
                inherit: false,
                state: TabState::Starting(mpsc::channel().1),
                opened_at: 0.0,
                closing_since: None,
            })
            .collect();
        let draw = |desktop: &mut Desktop, time, events| {
            let input = egui::RawInput {
                time: Some(time),
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 395.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                desktop.top_panels(ui, Frame::new().inner_margin(Margin::symmetric(17, 5)));
            });
            output.textures_delta.clear();
            let marker = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape)
                        if shape.rect.height() == 38.0
                            && shape.fill.r() > 0
                            && shape.fill
                                == ACCENT.gamma_multiply(f32::from(shape.fill.a()) / 255.0) =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                });
            let marker = marker.expect("active tab marker");
            #[cfg(target_os = "macos")]
            let title = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(title) if title.galley.text() == "Versta Terminal" => {
                        Some(title.visual_bounding_rect())
                    }
                    _ => None,
                })
                .expect("window title");
            #[cfg(target_os = "macos")]
            assert!(title.bottom() < marker.top());
            assert!((marker.top() - 66.0).abs() <= 1.0);
            let row_center = marker.center().y;
            let search_center = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Circle(circle) if (circle.radius - 5.4).abs() < 0.01 => {
                        Some(circle.center + egui::Vec2::splat(5.4 * 0.125))
                    }
                    _ => None,
                })
                .expect("search glyph");
            let plus_center = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::LineSegment { points, .. }
                        if (points[1].x - points[0].x - 10.0).abs() < 0.02
                            && points[1].y == points[0].y =>
                    {
                        Some(points[0].y)
                    }
                    _ => None,
                })
                .expect("new tab glyph");
            assert!(
                search_center.x > 850.0 && (search_center.y - row_center).abs() <= 1.0,
                "search center {search_center:?}, tab row y={row_center}"
            );
            assert!((plus_center - row_center).abs() <= 1.0);
            if time <= 1.32 {
                let mut last_right = f32::NEG_INFINITY;
                let mut label_baseline = None;
                for clipped in &output.shapes {
                    if let egui::Shape::Text(label) = &clipped.shape {
                        if matches!(label.galley.text(), "Windows PowerShell" | "C:/") {
                            let ink = label.visual_bounding_rect();
                            assert!(ink.top() >= marker.top() && ink.bottom() <= marker.bottom());
                        }
                        if label.galley.text() != "Windows PowerShell" {
                            continue;
                        }
                        assert!(!label.galley.elided, "the default shell name must fit");
                        let left = label.pos.x.max(clipped.clip_rect.left());
                        let right =
                            (label.pos.x + label.galley.size().x).min(clipped.clip_rect.right());
                        if left >= right {
                            continue;
                        }
                        assert!(left >= last_right, "text must not draw twice at the same x");
                        assert_eq!(label.pos.y, *label_baseline.get_or_insert(label.pos.y));
                        last_right = right;
                        let background_is_light =
                            marker.contains(egui::pos2((left + right) * 0.5, marker.center().y));
                        assert_eq!(
                            label.fallback_color,
                            if background_is_light { DARK } else { INK }
                        );
                    }
                }
                assert!(label_baseline.is_some());
            }
            let hovered = output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape) => shape.fill == INK.gamma_multiply(0.14),
                _ => false,
            });
            let close_turned = output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, .. } => {
                    let middle = points[0].lerp(points[1], 0.5);
                    let delta = points[1] - points[0];
                    (middle.x - (marker.right() - 15.0)).abs() < 1.0
                        && (middle.y - row_center).abs() < 1.0
                        && (delta.x.abs() - delta.y.abs()).abs() > 0.5
                }
                _ => false,
            });
            output.drop_without_applying_deltas();
            (marker, hovered, close_turned)
        };
        let (first, _, _) = draw(&mut desktop, 1.0, vec![]);
        desktop.active = 1;
        draw(&mut desktop, 1.02, vec![]);
        let (sliding, _, _) = draw(&mut desktop, 1.13, vec![]);
        let (second, _, _) = draw(&mut desktop, 1.32, vec![]);
        assert!(first.left() < sliding.left() && sliding.left() < second.left());
        assert_eq!(first.top(), second.top());
        draw(
            &mut desktop,
            1.34,
            vec![egui::Event::PointerMoved(first.center())],
        );
        assert!(draw(&mut desktop, 1.54, vec![]).1);
        let close = second.right_center() - egui::vec2(15.0, 0.0);
        draw(&mut desktop, 1.55, vec![egui::Event::PointerMoved(close)]);
        let (_, tab_hovered, close_turned) = draw(&mut desktop, 1.75, vec![]);
        assert!(
            !tab_hovered && close_turned,
            "tab hover={tab_hovered}, close rotated={close_turned}"
        );
        desktop.tabs[0].closing_since = Some(1.76);
        let (collapsing, _, _) = draw(&mut desktop, 1.82, vec![]);
        assert!(first.left() < collapsing.left() && collapsing.left() < second.left());
        assert_eq!(second.top(), collapsing.top());
    }

    #[test]
    fn terminal_drops_blank_selection_without_losing_selected_text() {
        let ctx = egui::Context::default();
        let buffer = egui_xterm::RingBufferInput::from_bytes(b"prompt> ");
        let mut terminal = TerminalRuntime::with_config(buffer, TerminalConfig::default());
        let draw = |terminal: &mut TerminalRuntime<_>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 395.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                show_terminal(ui, terminal);
            })
            .drop_without_applying_deltas();
        };
        draw(&mut terminal);
        for (start, end, expected) in [(9, 9, None), (0, 5, Some("prompt"))] {
            let screen = terminal.terminal_mut();
            screen.selection_start(0, start, SelectionKind::Stream);
            screen.selection_update(0, end);
            screen.selection_finish();
            draw(&mut terminal);
            assert_eq!(terminal.terminal().selection_text().as_deref(), expected);
            assert_eq!(
                terminal.terminal().selection().is_some(),
                expected.is_some()
            );
        }
    }

    #[test]
    fn terminal_leaves_the_window_tint_visible_and_keeps_ansi_backgrounds() {
        let ctx = egui::Context::default();
        let config = TerminalConfig::default();
        let [red, green, blue] = config.theme.scheme.ansi[1];
        let red_cell = Color32::from_rgb(red, green, blue);
        let buffer = egui_xterm::RingBufferInput::from_bytes(b"\x1b[41mX\x1b[0m");
        let mut terminal = TerminalRuntime::with_config(buffer, config);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, 395.0),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            show_terminal(ui, &mut terminal);
        });
        let ansi_mesh = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh)
                    if mesh.vertices.iter().any(|vertex| vertex.color == red_cell) =>
                {
                    Some(mesh)
                }
                _ => None,
            })
            .expect("the ANSI background was painted");
        assert!(
            ansi_mesh.indices.iter().all(|index| *index >= 4),
            "the base background quad must not paint"
        );
        assert!(
            !ansi_mesh.indices.is_empty(),
            "the ANSI background quad must still paint"
        );
        output.drop_without_applying_deltas();
    }

    #[cfg(windows)]
    #[test]
    fn native_terminal_displays_output_from_powershell() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let profile = Profile {
            id: "powershell".into(),
            label: "Windows PowerShell".into(),
            description: String::new(),
            executable: system.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            args: ["-NoLogo", "-NoProfile"]
                .into_iter()
                .map(Into::into)
                .collect(),
            guest: false,
        };
        let ctx = egui::Context::default();
        let session =
            session::launch(profile, std::env::temp_dir(), None, true, ctx.clone()).unwrap();
        let mut terminal = terminal(session);
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut sent_command = false;
        while Instant::now() < deadline {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 480.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                terminal.show(ui);
            })
            .drop_without_applying_deltas();
            let text = terminal.terminal().full_text();
            if text.contains("VERSTA-NATIVE") {
                return;
            }
            if !sent_command && text.contains("PS ") && text.contains('>') {
                terminal
                    .input_mut()
                    .write_bytes(b"Write-Output ('VERSTA-' + 'NATIVE')\r")
                    .unwrap();
                sent_command = true;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!(
            "PowerShell output did not arrive in the native widget: {}",
            terminal.terminal().full_text()
        );
    }
}

#[derive(Clone, Copy)]
enum SetupAction {
    None,
    Open,
    Close,
}

fn show_setup(
    ctx: &egui::Context,
    native: &eframe::Frame,
    profiles: &[Profile],
    setup: &mut Setup,
    opacity: f32,
    offset: f32,
    closing: bool,
) -> SetupAction {
    let width = (ctx.content_rect().width() - 28.0).clamp(268.0, 568.0);
    let id = Id::unique("new-terminal");
    let area = egui::Modal::default_area(id)
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, offset));
    let response = dialog_modal(id, area, opacity)
        .show(ctx, |ui| {
            if closing {
                ui.disable();
            }
            ui.set_opacity(opacity);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut action = SetupAction::None;
            Frame::new()
                .inner_margin(Margin::symmetric(24, 19))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("New terminal").font(heading(22.0)).color(INK));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, "Close dialog", Icon::Close, 32.0, false).clicked() {
                                action = SetupAction::Close;
                            }
                        });
                    });
                });
            separator(ui);
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 150.0).max(100.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin {
                            left: 24,
                            right: 24,
                            top: 16,
                            bottom: 18,
                        })
                        .show(ui, |ui| {
                            section_title(ui, Icon::Terminal, "Shell");
                            let card_width = (ui.available_width() - 10.0) / 2.0;
                            for (row, pair) in profiles.chunks(2).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    for (column, profile) in pair.iter().enumerate() {
                                        let index = row * 2 + column;
                                        if shell_card(
                                            ui,
                                            profile,
                                            card_width,
                                            setup.profile == index,
                                        ) {
                                            setup.profile = index;
                                        }
                                    }
                                });
                                ui.add_space(8.0);
                            }
                            ui.add_space(8.0);
                            section()
                                .inner_margin(Margin::symmetric(13, 5))
                                .show(ui, |ui| {
                                    starting_directory(ui, native, &mut setup.directory);
                                    if cfg!(windows) {
                                        separator(ui);
                                        setting_toggle(
                                            ui,
                                            "Inherit environment",
                                            "Use PATH and variables from the parent process.",
                                            &mut setup.inherit,
                                        );
                                    }
                                });
                        });
                });
            separator(ui);
            Frame::new()
                .inner_margin(Margin::symmetric(24, 11))
                .show(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let open = ui.add_enabled_ui(!profiles.is_empty(), |ui| {
                            dialog_button(ui, "Open terminal", 116.0, true)
                        });
                        if open.inner.clicked() {
                            action = SetupAction::Open;
                        }
                        if dialog_button(ui, "Cancel", 68.0, false).clicked() {
                            action = SetupAction::Close;
                        }
                    });
                });
            action
        });
    if response.should_close() {
        SetupAction::Close
    } else {
        response.inner
    }
}

fn shell_preview(profile: &Profile, width: f32) -> egui::text::LayoutJob {
    let (prompt, command) = match profile.id.as_str() {
        "pwsh" | "powershell" => ("PS C:\\Users\\me>", "Get-Location"),
        "cmd" => ("C:\\Users\\me>", "dir"),
        "zsh" => ("me ~ %", "ls"),
        "fish" => ("me@host ~>", "ls"),
        id if id.starts_with("wsl:") => ("me@linux:~$", "ls"),
        _ => ("me@host:~$", "ls"),
    };
    let prompt_font = egui::FontId::monospace(11.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        prompt,
        0.0,
        egui::TextFormat {
            font_id: prompt_font.clone(),
            color: MUTED,
            ..Default::default()
        },
    );
    job.append(
        &format!(" {command}"),
        0.0,
        egui::TextFormat {
            font_id: prompt_font,
            color: ACCENT,
            ..Default::default()
        },
    );
    job.wrap.max_width = width;
    job.wrap.max_rows = 2;
    job
}

fn shell_card(ui: &mut Ui, profile: &Profile, width: f32, selected: bool) -> bool {
    let (card, response) = ui.allocate_exact_size(egui::vec2(width, 96.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, &profile.label)
    });
    let choice = ui.ctx().animate_bool_with_time(response.id, selected, 0.18);
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.18);
    let fill = FIELD
        .lerp_to_gamma(HOVER, hover)
        .lerp_to_gamma(SELECTED_CARD, choice);
    let edge = if response.has_focus() {
        ACCENT
    } else {
        LINE.lerp_to_gamma(ACCENT, choice)
    };
    let painter = ui.painter();
    painter.rect(card, 14., fill, Stroke::new(1., edge), egui::StrokeKind::Inside);
    let preview = egui::Rect::from_min_size(
        card.min + egui::vec2(6.0, 6.0),
        egui::vec2(card.width() - 12.0, 42.0),
    );
    painter.rect_filled(preview, 9.0, ELEVATED);
    let galley = painter.layout_job(shell_preview(profile, preview.width() - 17.0));
    let cursor = egui::pos2(
        preview.left() + 8.0 + galley.size().x + 4.0,
        preview.center().y,
    );
    painter.galley(
        Align2::LEFT_CENTER
            .anchor_size(preview.left_center() + egui::vec2(8.0, 0.0), galley.size())
            .min,
        galley,
        ACCENT,
    );
    if cursor.x + 2.0 < preview.right() - 4.0 {
        painter.rect_filled(
            egui::Rect::from_center_size(cursor, egui::vec2(5.0, 10.0)),
            0.0,
            Color32::from_gray(119),
        );
    }
    text(
        painter,
        card.min + egui::vec2(14.0, 64.0),
        &profile.label,
        syne_medium(13.0),
        INK,
        width - 52.0,
    );
    text(
        painter,
        card.min + egui::vec2(14.0, 81.0),
        &profile.description,
        egui::FontId::proportional(12.0),
        MUTED,
        width - 52.0,
    );
    let radio = card.right_bottom() - egui::vec2(23., 24.);
    painter.circle_stroke(radio, 8., Stroke::new(1.4, BORDER));
    painter.circle_filled(radio, 9. * choice, ACCENT.gamma_multiply(choice));
    glyph(painter, Icon::Check, radio, 5. * choice, DARK.gamma_multiply(choice));
    response.clicked()
}

fn starting_directory(ui: &mut Ui, native: &eframe::Frame, directory: &mut PathBuf) {
    let (row, choose) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), Sense::click());
    let path = directory.to_string_lossy();
    choose.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Choose starting directory: {path}"),
        )
    });
    let hover = ui
        .ctx()
        .animate_bool_with_time(choose.id, choose.hovered(), 0.16);
    let painter = ui.painter();
    let tile = egui::Rect::from_center_size(
        row.left_center() + egui::vec2(16.0, 0.0),
        egui::Vec2::splat(30.0),
    );
    painter.rect(
        tile,
        7.0,
        HOVER,
        Stroke::new(1.0, LINE),
        egui::StrokeKind::Inside,
    );
    glyph(painter, Icon::Folder, tile.center(), 6.2, ACCENT);
    let origin = row.left_center() + egui::vec2(43.0, 0.0);
    text(
        painter,
        origin - egui::vec2(0.0, 8.0),
        "Working directory",
        syne_medium(13.0),
        INK,
        row.width() - 150.0,
    );
    text(
        painter,
        origin + egui::vec2(0.0, 8.0),
        &path,
        egui::FontId::monospace(12.0),
        MUTED,
        row.width() - 150.0,
    );
    let action = egui::Rect::from_center_size(
        row.right_center() - egui::vec2(46.0, 0.0),
        egui::vec2(90.0, 30.0),
    );
    painter.rect(
        action,
        7.0,
        PANEL.lerp_to_gamma(HOVER, hover),
        Stroke::new(1.0, if choose.has_focus() { ACCENT } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    painter.text(
        action.center(),
        Align2::CENTER_CENTER,
        "Browse…",
        syne_medium(12.0),
        MUTED.lerp_to_gamma(INK, hover),
    );
    if choose.on_hover_text(path.as_ref()).clicked() {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose starting folder")
            .set_directory(&*directory)
            .set_parent(native)
            .pick_folder()
        {
            *directory = folder;
        }
    }
}

fn setting_toggle(ui: &mut Ui, title: &str, description: &str, value: &mut bool) -> bool {
    let (row, toggle) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), Sense::click());
    toggle.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *value, title));
    if toggle.clicked() {
        *value = !*value;
    }
    let enabled = ui.ctx().animate_bool_with_time(toggle.id, *value, 0.15);
    let painter = ui.painter();
    let tile = egui::Rect::from_center_size(
        row.left_center() + egui::vec2(16.0, 0.0),
        egui::Vec2::splat(30.0),
    );
    icon_tile(painter, tile, Icon::Settings, ACCENT, HOVER, LINE);
    let origin = row.left_center() + egui::vec2(43.0, 0.0);
    text(
        painter,
        origin - egui::vec2(0.0, 8.0),
        title,
        syne_medium(13.0),
        INK,
        row.width() - 100.0,
    );
    text(
        painter,
        origin + egui::vec2(0.0, 8.0),
        description,
        egui::FontId::proportional(12.0),
        MUTED,
        row.width() - 100.0,
    );
    let pill = egui::Rect::from_center_size(
        row.right_center() - egui::vec2(20.0, 0.0),
        egui::vec2(34.0, 19.0),
    );
    painter.rect(
        pill,
        10.0,
        BORDER.lerp_to_gamma(ACCENT, enabled),
        Stroke::new(
            1.0,
            if toggle.hovered() || toggle.has_focus() {
                MUTED
            } else {
                BORDER
            }
            .lerp_to_gamma(ACCENT, enabled),
        ),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(
        pill.left_center() + egui::vec2(9.5 + 15.0 * enabled, 0.0),
        6.5,
        INK.lerp_to_gamma(DARK, enabled),
    );
    if toggle.has_focus() {
        painter.rect_stroke(
            pill.expand(3.0),
            12.0,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    toggle.clicked()
}
