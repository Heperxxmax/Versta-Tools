use crate::{appearance::*, preferences::Preferences, profiles::Profile};
use eframe::egui::{
    self, Align2, Frame, Id, Margin, RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::path::PathBuf;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Debug)]
pub struct Host {
    name: String,
    address: String,
    user: String,
    port: String,
    key: String,
}

impl Host {
    fn title(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }
    fn endpoint(&self) -> String {
        let mut value = if self.user.is_empty() {
            String::new()
        } else {
            format!("{}@", self.user)
        };
        if self.address.contains(':') {
            value.push_str(&format!("[{}]", self.address))
        } else {
            value.push_str(&self.address)
        }
        if !self.port.is_empty() {
            value.push_str(&format!(":{}", self.port))
        }
        value
    }
    fn checked(&self) -> Result<Self, String> {
        let mut h = self.clone();
        for field in [
            &mut h.name,
            &mut h.address,
            &mut h.user,
            &mut h.port,
            &mut h.key,
        ] {
            *field = field.trim().to_owned();
            if field.chars().any(char::is_control) {
                return Err("Remove control characters.".into());
            }
        }
        if h.address.is_empty()
            || h.address.starts_with('-')
            || !h
                .address
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-:".contains(&c))
            || (h.address.contains(':') && h.address.parse::<std::net::Ipv6Addr>().is_err())
        {
            return Err("Enter a hostname, IP address or SSH alias.".into());
        }
        if h.user.starts_with('-')
            || !h
                .user
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err("Check the username.".into());
        }
        if !h.port.is_empty() && !matches!(h.port.parse::<u16>(), Ok(1..)) {
            return Err("Port must be between 1 and 65535.".into());
        }
        Ok(h)
    }
    fn key_path(&self) -> PathBuf {
        if let (Some(rest), Some(home)) = (self.key.strip_prefix("~/"), dirs::home_dir()) {
            home.join(rest)
        } else {
            PathBuf::from(&self.key)
        }
    }
    fn profile(&self) -> Result<Profile, String> {
        let host = self.checked()?;
        #[cfg(windows)]
        let executable =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("System32/OpenSSH/ssh.exe");
        #[cfg(not(windows))]
        let executable = PathBuf::from("/usr/bin/ssh");
        if !executable.is_file() {
            return Err("Install the system OpenSSH client first.".into());
        }
        let mut args = Vec::new();
        if !host.user.is_empty() {
            args.extend(["-l".into(), host.user.clone().into()]);
        }
        if !host.port.is_empty() {
            args.extend(["-p".into(), host.port.clone().into()]);
        }
        if !host.key.is_empty() {
            let key = host.key_path();
            if !key.is_absolute() || !key.is_file() {
                return Err("Select an existing private key file.".into());
            }
            args.extend(["-i".into(), key.into_os_string()]);
        }
        args.push(host.address.clone().into());
        Ok(Profile {
            id: "ssh".into(),
            label: host.title().into(),
            description: host.endpoint(),
            executable,
            args,
            guest: false,
        })
    }
}

#[derive(Default)]
pub struct Manager {
    pub open: bool,
    pub closing: bool,
    selected: Option<usize>,
    draft: Host,
    query: String,
    confirm: bool,
    error: Option<String>,
    changed_at: f64,
}

fn entry(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let frame = Frame::new()
        .fill(FIELD)
        .corner_radius(10)
        .stroke(Stroke::new(1., LINE))
        .inner_margin(Margin::symmetric(10, 6));
    let out = frame.show(ui, |ui| {
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .frame(Frame::NONE)
                .font(egui::FontId::proportional(14.))
                .desired_width(width - 22.)
                .min_size(egui::vec2(width - 22., 20.)),
        )
    });
    let focus =
        ui.ctx()
            .animate_bool_with_time(out.inner.id.with("focus"), out.inner.has_focus(), 0.15);
    ui.painter().rect_stroke(
        out.response.rect,
        10.,
        Stroke::new(1., LINE.lerp_to_gamma(ACCENT, focus)),
        StrokeKind::Inside,
    );
    out.inner
}

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str, width: f32) {
    let label = ui.label(RichText::new(label).font(syne_medium(13.)).color(INK));
    ui.add_space(5.);
    entry(ui, value, hint, width).labelled_by(label.id);
    ui.add_space(10.);
}

impl Manager {
    fn select(&mut self, ctx: &egui::Context, index: Option<usize>, prefs: &Preferences) {
        self.selected = index;
        self.draft = index.map(|i| prefs.hosts[i].clone()).unwrap_or_default();
        self.confirm = false;
        self.error = None;
        self.changed_at = ctx.input(|i| i.time);
    }

    fn save(&mut self, prefs: &mut Preferences) -> Result<(), String> {
        let host = self.draft.checked()?;
        let i = self.selected.unwrap_or(prefs.hosts.len());
        prefs
            .update(|p| {
                if i == p.hosts.len() {
                    p.hosts.push(host.clone())
                } else {
                    p.hosts[i] = host.clone()
                }
            })
            .map_err(|e| e.to_string())?;
        self.selected = Some(i);
        self.draft = host;
        self.query.clear();
        Ok(())
    }

    fn sidebar(&mut self, ui: &mut Ui, prefs: &Preferences, width: f32, height: f32) {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Hosts").font(heading(21.)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dialog_button(ui, "+ New", 68., false)
                    .on_hover_text("New host")
                    .clicked()
                {
                    self.select(ui.ctx(), None, prefs);
                }
            });
        });
        ui.add_space(16.);
        if prefs.hosts.is_empty() {
            ui.add_space(((height - 156.) * 0.45).max(0.));
            ui.vertical_centered(|ui| {
                let (tile, _) = ui.allocate_exact_size(egui::Vec2::splat(52.), Sense::hover());
                icon_tile(
                    ui.painter(),
                    tile,
                    Icon::Monitor,
                    ACCENT,
                    PANEL,
                    LINE,
                );
                ui.add_space(14.);
                ui.label(
                    RichText::new("No saved hosts")
                        .font(heading(15.))
                        .color(INK),
                );
                ui.add_space(6.);
                ui.label(
                    RichText::new("Save a host for quick access.")
                        .size(12.)
                        .color(MUTED),
                );
            });
            return;
        }
        entry(ui, &mut self.query, "Search hosts", width);
        ui.add_space(12.);
        let query = self.query.to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(height - 94.)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut found = false;
                for (i, h) in prefs.hosts.iter().enumerate() {
                    if !format!("{} {}", h.title(), h.endpoint())
                        .to_lowercase()
                        .contains(&query)
                    {
                        continue;
                    }
                    found = true;
                    let (r, b) = ui
                        .allocate_exact_size(egui::vec2(ui.available_width(), 58.), Sense::click());
                    let selected = self.selected == Some(i);
                    b.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, selected, h.title())
                    });
                    let fade = ui.ctx().animate_bool_with_time(
                        ui.make_persistent_id(("host", i)),
                        selected || b.hovered() || b.has_focus(),
                        0.16,
                    );
                    let p = ui.painter();
                    p.rect_filled(r, 12., SELECTED_CARD.gamma_multiply(fade));
                    let c = r.left_center() + egui::vec2(25., 0.);
                    p.circle_filled(c, 16., if selected { ACCENT } else { BORDER });
                    p.text(
                        c,
                        Align2::CENTER_CENTER,
                        h.title().chars().next().unwrap_or('?').to_ascii_uppercase(),
                        heading(15.),
                        if selected { DARK } else { INK },
                    );
                    text(
                        p,
                        c + egui::vec2(25., -9.),
                        h.title(),
                        syne_medium(14.),
                        INK,
                        r.width() - 60.,
                    );
                    text(
                        p,
                        c + egui::vec2(25., 10.),
                        &h.endpoint(),
                        egui::FontId::proportional(12.),
                        MUTED,
                        r.width() - 60.,
                    );
                    if b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.select(ui.ctx(), Some(i), prefs);
                    }
                    ui.add_space(4.);
                }
                if !found {
                    ui.add_space(24.);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No matching hosts").size(13.).color(MUTED));
                    });
                }
            });
    }

    fn fields(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        section_title(ui, Icon::Monitor, "Connection");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            for (label, value, hint, w) in [
                (
                    "Address",
                    &mut self.draft.address,
                    "Hostname or IP",
                    width - 96.,
                ),
                ("Port", &mut self.draft.port, "22", 84.),
            ] {
                ui.allocate_ui_with_layout(
                    egui::vec2(w, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(w);
                        field(ui, label, value, hint, w);
                    },
                );
            }
        });
        field(ui, "Label", &mut self.draft.name, "Optional name", width);
        ui.add_space(5.);
        separator(ui);
        ui.add_space(14.);
        section_title(ui, Icon::Terminal, "Authentication");
        field(
            ui,
            "Username",
            &mut self.draft.user,
            "Use SSH default",
            width,
        );
        let key_label = ui.label(
            RichText::new("Private key")
                .font(syne_medium(13.))
                .color(INK),
        );
        ui.add_space(5.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            entry(
                ui,
                &mut self.draft.key,
                "Use SSH agent or defaults",
                width - 92.,
            )
            .labelled_by(key_label.id);
            if dialog_button(ui, "Browse", 84., false).clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.draft.key = path.to_string_lossy().into_owned();
                }
            }
        });
        ui.add_space(8.);
        ui.label(
            RichText::new("OpenSSH will prompt for a password if needed.")
                .size(12.)
                .color(MUTED),
        );
        ui.add_space(8.);
    }

    fn editor(&mut self, ui: &mut Ui, prefs: &mut Preferences, width: f32) -> Option<Profile> {
        ui.set_width(width);
        let t = ease_out(((ui.input(|i| i.time) - self.changed_at) / 0.18) as f32);
        if t < 1. {
            ui.ctx().request_repaint();
            ui.set_opacity(ui.opacity() * (0.6 + 0.4 * t));
        }
        let title = if self.selected.is_some() {
            "Edit host"
        } else {
            "New host"
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(heading(21.)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if sized_icon_button(ui, "Close SSH", Icon::Close, egui::Vec2::splat(32.), false)
                    .clicked()
                {
                    self.closing = true;
                }
            });
        });
        ui.add_space(14.);
        separator(ui);
        ui.add_space(14.);
        let error_height = if self.error.is_some() { 40. } else { 0. };
        let height = (ui.available_height() - 60. - error_height).max(90.);
        egui::ScrollArea::vertical()
            .id_salt("connection-fields")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| self.fields(ui));
        if let Some(error) = &self.error {
            let (row, response) =
                ui.allocate_exact_size(egui::vec2(width, error_height), Sense::hover());
            text(
                ui.painter(),
                row.left_center(),
                error,
                egui::FontId::proportional(12.),
                DANGER,
                width,
            );
            response.on_hover_text(error);
        }
        ui.add_space(12.);
        separator(ui);
        ui.add_space(14.);
        let mut launch = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            if self.confirm {
                if dialog_button(ui, "Cancel", 82., false).clicked() {
                    self.confirm = false;
                }
                if dialog_button(ui, "Delete host", 110., true).clicked() {
                    if let Some(i) = self.selected {
                        match prefs.update(|p| {
                            p.hosts.remove(i);
                        }) {
                            Ok(()) => self.select(ui.ctx(), None, prefs),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                }
            } else {
                if self.selected.is_some() && dialog_button(ui, "Delete", 64., false).clicked() {
                    self.confirm = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if dialog_button(ui, "Connect", 96., true).clicked() {
                        match self.draft.profile() {
                            Ok(p) => {
                                launch = Some(p);
                                self.closing = true;
                                self.error = None;
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                    if dialog_button(ui, "Save", 70., false).clicked() {
                        self.error = self.save(prefs).err();
                    }
                });
            }
        });
        launch
    }

    pub fn show(&mut self, ctx: &egui::Context, prefs: &mut Preferences) -> Option<Profile> {
        let id = Id::unique("ssh-manager");
        let progress =
            ease_out(ctx.animate_bool_with_time(id.with("open"), self.open && !self.closing, 0.2));
        if !self.open {
            return None;
        }
        if self.closing && progress <= 0. {
            self.open = false;
            self.closing = false;
            self.confirm = false;
            ctx.request_repaint();
            return None;
        }
        let size = (ctx.content_rect().size() - egui::Vec2::splat(28.)).min(egui::vec2(784., 538.));
        let area = egui::Modal::default_area(id)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0., 14. * (1. - progress)))
            .fade_in(false);
        let out = dialog_modal(id, area, progress).show(ctx, |ui| {
            ui.set_opacity(progress);
            if self.closing {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 0.;
            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
            let split = r.left() + (size.x * 0.34).max(210.);
            let (left, right) = (
                egui::Rect::from_min_max(r.min, egui::pos2(split, r.bottom())),
                egui::Rect::from_min_max(egui::pos2(split, r.top()), r.max),
            );
            ui.painter().rect_filled(
                left,
                egui::CornerRadius {
                    nw: 18,
                    sw: 18,
                    ne: 0,
                    se: 0,
                },
                ELEVATED,
            );
            ui.painter()
                .vline(split, r.y_range(), Stroke::new(1., LINE));
            let mut side = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("hosts")
                    .max_rect(left.shrink2(egui::vec2(16., 20.))),
            );
            self.sidebar(&mut side, prefs, left.width() - 32., left.height() - 40.);
            let mut form = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("editor")
                    .max_rect(right.shrink2(egui::vec2(22., 20.))),
            );
            self.editor(&mut form, prefs, right.width() - 44.)
        });
        if out.should_close() {
            self.closing = true;
        }
        out.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_actions_fit_below_scrollable_fields() {
        for size in [egui::vec2(620., 395.), egui::vec2(1120., 720.)] {
            let ctx = egui::Context::default();
            set_fonts(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut prefs = Preferences::load_from(None);
            let mut manager = Manager {
                open: true,
                ..Default::default()
            };
            for frame in 0..4 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(frame as f64),
                        ..Default::default()
                    },
                    |_| {
                        manager.show(&ctx, &mut prefs);
                    },
                );
                output.textures_delta.clear();
                if frame < 3 {
                    continue;
                }
                let bounds = |label: &str| {
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                let rect = t.visual_bounding_rect();
                                assert!(
                                    screen.contains_rect(rect) && s.clip_rect.contains_rect(rect),
                                    "{label} {rect:?} {:?}",
                                    s.clip_rect
                                );
                                Some(rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label}"))
                };
                assert!(bounds("Save").right() < bounds("Connect").left());
                assert!(bounds("Address").right() < bounds("Port").left());
                if size.y > 600. {
                    assert!(bounds("Browse").bottom() < bounds("Save").top());
                    bounds("OpenSSH will prompt for a password if needed.");
                }
            }
        }
    }

    #[test]
    fn host_validation_and_endpoint() {
        let mut host = Host {
            user: "alice".into(),
            port: "2222".into(),
            ..Default::default()
        };
        for address in ["", "-x", "host alias", "ssh://host", "a@b", "bad\nname"] {
            host.address = address.into();
            assert!(host.checked().is_err());
        }
        host.address = "2001:db8::1".into();
        assert_eq!(
            host.checked().unwrap().endpoint(),
            "alice@[2001:db8::1]:2222"
        );
        for port in ["0", "65536", "22x"] {
            host.port = port.into();
            assert!(host.checked().is_err());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn openssh_receives_individual_arguments() {
        let host = Host {
            address: "demo.example.org".into(),
            user: "alex".into(),
            port: "2200".into(),
            ..Default::default()
        };
        let profile = host.profile().unwrap();
        assert_eq!(
            profile.args,
            ["-l", "alex", "-p", "2200", "demo.example.org"]
        );
    }

    #[test]
    fn saved_hosts_can_be_edited_and_reloaded() {
        let dir = std::env::temp_dir().join(format!("versta-host-test-{}", std::process::id()));
        let path = dir.join("preferences.json");
        let mut prefs = Preferences::load_from(Some(path.clone()));
        let mut editor = Manager::default();
        editor.draft.address = "demo.example.org".into();
        editor.save(&mut prefs).unwrap();
        editor.draft.name = "Development".into();
        editor.save(&mut prefs).unwrap();
        let reloaded = Preferences::load_from(Some(path.clone()));
        assert_eq!(reloaded.hosts, vec![editor.draft]);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
