use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use serde_json::{json, Value};
use std::{fs, io, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShortcutAction {
    Settings,
    NewTab,
    NewTerminalOptions,
    CloseTab,
    NextTab,
    PreviousTab,
    Find,
    Copy,
    Paste,
    SelectAll,
    Interrupt,
}

impl ShortcutAction {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Copy | Self::Paste | Self::SelectAll | Self::Interrupt
        )
    }
}

pub struct Binding {
    pub action: ShortcutAction,
    pub label: &'static str,
    id: &'static str,
    pub default: KeyboardShortcut,
}

pub fn bindings() -> [Binding; 11] {
    use ShortcutAction::*;
    let primary = if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD
    } else {
        Modifiers::CTRL
    };
    let extended = if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD
    } else {
        Modifiers::CTRL | Modifiers::SHIFT
    };
    [
        (Settings, "settings", "Settings", primary, Key::Comma),
        (NewTab, "new_tab", "New tab", extended, Key::T),
        (
            NewTerminalOptions,
            "profiles",
            "Choose shell",
            extended,
            Key::N,
        ),
        (CloseTab, "close_tab", "Close tab", extended, Key::W),
        (NextTab, "next_tab", "Next tab", Modifiers::CTRL, Key::Tab),
        (
            PreviousTab,
            "previous_tab",
            "Previous tab",
            Modifiers::CTRL | Modifiers::SHIFT,
            Key::Tab,
        ),
        (Find, "find", "Find in terminal", primary, Key::F),
        (Copy, "copy", "Copy selection", extended, Key::C),
        (Paste, "paste", "Paste", extended, Key::V),
        (SelectAll, "select_all", "Select all", extended, Key::A),
        (
            Interrupt,
            "interrupt",
            "Interrupt command",
            Modifiers::CTRL,
            Key::C,
        ),
    ]
    .map(|(action, id, label, modifiers, key)| Binding {
        action,
        id,
        label,
        default: KeyboardShortcut::new(modifiers, key),
    })
}

#[derive(Clone)]
pub struct Preferences {
    pub open_tab_on_launch: bool,
    pub hosts: Vec<crate::ssh::Host>,
    pub default_shell: Option<String>,
    overrides: Vec<(ShortcutAction, KeyboardShortcut)>,
    path: Option<PathBuf>,
}

impl Preferences {
    pub fn load() -> Self {
        let path = dirs::config_local_dir()
            .map(|directory| directory.join("Versta Terminal").join("preferences.json"));
        Self::load_from(path)
    }

    pub(crate) fn load_from(path: Option<PathBuf>) -> Self {
        let data = path
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .unwrap_or_default();
        let mut prefs = Self {
            open_tab_on_launch: data["open_tab_on_launch"].as_bool().unwrap_or(true),
            hosts: serde_json::from_value(data["hosts"].clone()).unwrap_or_default(),
            default_shell: data["default_shell"].as_str().map(str::to_owned),
            overrides: Vec::new(),
            path,
        };
        for binding in bindings() {
            let saved = &data["shortcuts"][binding.id];
            if let Some(key) = saved["key"].as_str().and_then(Key::from_name) {
                let mut mods = Modifiers::NONE;
                for (field, flag) in [
                    ("ctrl", Modifiers::CTRL),
                    ("shift", Modifiers::SHIFT),
                    ("alt", Modifiers::ALT),
                    ("command", Modifiers::MAC_CMD),
                ] {
                    if saved[field].as_bool() == Some(true) {
                        mods |= flag;
                    }
                }
                prefs
                    .overrides
                    .push((binding.action, KeyboardShortcut::new(mods, key)));
            }
        }
        prefs
    }

    pub fn shortcut(&self, binding: &Binding) -> KeyboardShortcut {
        self.overrides
            .iter()
            .find(|(action, _)| *action == binding.action)
            .map_or(binding.default, |(_, shortcut)| *shortcut)
    }

    pub fn is_remapped(&self, action: ShortcutAction) -> bool {
        self.overrides.iter().any(|(entry, _)| *entry == action)
    }

    pub fn remap(
        &mut self,
        action: ShortcutAction,
        shortcut: KeyboardShortcut,
    ) -> Result<(), String> {
        let is_function = matches!(
            shortcut.logical_key,
            Key::F1
                | Key::F2
                | Key::F3
                | Key::F4
                | Key::F5
                | Key::F6
                | Key::F7
                | Key::F8
                | Key::F9
                | Key::F10
                | Key::F11
                | Key::F12
        );
        if !(shortcut.modifiers.ctrl
            || shortcut.modifiers.alt
            || shortcut.modifiers.mac_cmd
            || is_function)
        {
            return Err("Use Ctrl, Alt, Command, or a function key.".into());
        }
        if shortcut.modifiers.alt && matches!(shortcut.logical_key, Key::F4 | Key::Tab) {
            return Err("This shortcut is reserved by the system.".into());
        }
        for binding in bindings() {
            if binding.action != action
                && matches(
                    self.shortcut(&binding),
                    shortcut.logical_key,
                    shortcut.modifiers,
                )
            {
                return Err(format!("Already assigned to {}.", binding.label));
            }
        }
        self.update(|prefs| {
            prefs.overrides.retain(|(entry, _)| *entry != action);
            prefs.overrides.push((action, shortcut));
        })
        .map_err(|error| error.to_string())
    }

    pub fn update(&mut self, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let mut updated = self.clone();
        change(&mut updated);
        let path = updated
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("Settings folder is unavailable."))?;
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let shortcuts: serde_json::Map<String, Value> = bindings().into_iter().filter(|binding| updated.is_remapped(binding.action)).map(|binding| {
            let shortcut = updated.shortcut(&binding);
            let mods = shortcut.modifiers;
            (binding.id.into(), json!({"key": shortcut.logical_key.name(), "ctrl": mods.ctrl, "alt": mods.alt, "shift": mods.shift, "command": mods.mac_cmd}))
        }).collect();
        let data = json!({"hosts": updated.hosts, "open_tab_on_launch": updated.open_tab_on_launch, "default_shell": updated.default_shell, "shortcuts": shortcuts});
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        if let Err(error) =
            fs::write(&temp, data.to_string()).and_then(|()| fs::rename(&temp, path))
        {
            let _ = fs::remove_file(temp);
            return Err(error);
        }
        *self = updated;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shell_and_rebound_shortcut_survive_reload() {
        let folder =
            std::env::temp_dir().join(format!("versta-settings-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("preferences.json");
        let mut prefs = Preferences::load_from(Some(path.clone()));
        prefs
            .update(|prefs| prefs.default_shell = Some("cmd".into()))
            .unwrap();
        let assigned = KeyboardShortcut::new(Modifiers::CTRL | Modifiers::ALT, Key::P);
        prefs.remap(ShortcutAction::Find, assigned).unwrap();
        assert!(prefs.remap(ShortcutAction::NewTab, assigned).is_err());
        let reloaded = Preferences::load_from(Some(path.clone()));
        assert_eq!(reloaded.default_shell.as_deref(), Some("cmd"));
        let find = bindings()
            .into_iter()
            .find(|binding| binding.action == ShortcutAction::Find)
            .unwrap();
        assert_eq!(reloaded.shortcut(&find), assigned);
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}

pub fn matches(shortcut: KeyboardShortcut, key: Key, mods: Modifiers) -> bool {
    shortcut.logical_key == key && mods.matches_exact(shortcut.modifiers)
}

pub fn event_key(event: &egui::Event, mods: Modifiers) -> Option<(Key, Modifiers, bool)> {
    match event {
        egui::Event::Key {
            key,
            modifiers,
            pressed: true,
            repeat,
            ..
        } => Some((*key, *modifiers, *repeat)),
        egui::Event::Copy if mods.command => Some((Key::C, mods, false)),
        egui::Event::Cut if mods.command => Some((Key::X, mods, false)),
        egui::Event::Paste(_) if mods.command => Some((Key::V, mods, false)),
        _ => None,
    }
}
