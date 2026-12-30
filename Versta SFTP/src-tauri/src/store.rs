//! Local profile store. It keeps the Electron profile path and file format so
//! existing servers, settings and credentials are available after an upgrade.

use crate::secrets;
use crate::types::{default_settings, now_ms, AuthMethod, HostConfig};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

struct Store {
    file: PathBuf,
    profile: PathBuf,
    data: Map<String, Value>,
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();

/// The profile folder the Electron build used; kept so existing data stays put.
pub fn profile_dir() -> PathBuf {
    if let Some(custom) = std::env::var_os("VERSTA_USER_DATA_DIR") {
        return std::path::absolute(PathBuf::from(custom)).unwrap_or_default();
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("sftp-client")
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    result
        .and_then(|_| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

pub fn init(profile: PathBuf) -> Result<(), String> {
    let store = Store::open(profile)?;
    STORE
        .set(Mutex::new(store))
        .map_err(|_| "The profile is already open.".to_string())
}

fn lock() -> MutexGuard<'static, Store> {
    STORE
        .get()
        .expect("store::init runs before anything else")
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Store {
    fn open(profile: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&profile)
            .map_err(|e| format!("Could not open the profile folder: {e}"))?;
        let file = profile.join("config.json");
        let data = match std::fs::read_to_string(&file) {
            Ok(text) => match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
                Ok(Value::Object(map)) => map,
                _ => {
                    let backup = profile.join(format!("config.damaged-{}.json", now_ms()));
                    std::fs::rename(&file, backup)
                        .map_err(|e| format!("Could not back up the damaged profile: {e}"))?;
                    Map::new()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(err) => return Err(format!("Could not read the profile: {err}")),
        };
        let mut store = Self {
            file,
            profile,
            data,
        };
        let mut local = store.data.clone();
        for key in [
            "authToken",
            "authUser",
            "authExpiresAt",
            "accountSkipped",
            "accountKey",
            "vaultOwner",
            "vaultVersion",
            "syncStamps",
            "syncDeleted",
        ] {
            local.remove(key);
        }
        for (key, default) in [
            ("hosts", json!([])),
            ("groups", json!([])),
            ("settings", Value::Object(default_settings())),
            ("knownHosts", json!({})),
        ] {
            local.entry(key).or_insert(default);
        }
        if local.get("folderSizeDefaultMigrated") != Some(&Value::Bool(true)) {
            // Older profiles computed folder sizes during every directory listing.
            if let Some(settings) = local.get_mut("settings").and_then(Value::as_object_mut) {
                settings.insert("computeFolderSizes".into(), Value::Bool(false));
            }
            local.insert("folderSizeDefaultMigrated".into(), Value::Bool(true));
        }
        store.commit(local)?;
        Ok(store)
    }

    fn commit(&mut self, data: Map<String, Value>) -> Result<(), String> {
        if data != self.data {
            let text = serde_json::to_string_pretty(&data).expect("profile JSON");
            write_atomic(&self.file, text.as_bytes())
                .map_err(|err| format!("Could not save the local profile: {err}"))?;
            self.data = data;
        }
        Ok(())
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.data.get(key)
    }

    fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        let mut data = self.data.clone();
        data.insert(key.into(), value);
        self.commit(data)
    }

    fn map(&self, key: &str) -> Map<String, Value> {
        self.get(key)
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default()
    }

    fn hosts(&self) -> Vec<HostConfig> {
        self.get("hosts")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|h| serde_json::from_value(h.clone()).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn set_hosts(&mut self, hosts: &[HostConfig]) -> Result<(), String> {
        self.set("hosts", json!(hosts))
    }

    fn groups(&self) -> Vec<Value> {
        self.get("groups")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
    }

    fn settings(&self) -> Map<String, Value> {
        let mut merged = default_settings();
        merged.extend(self.map("settings"));
        merged
    }

    fn key_dir(&self) -> PathBuf {
        self.profile.join("ssh-keys")
    }
}

pub fn managed_key_dir() -> PathBuf {
    lock().key_dir()
}

// --- Hosts ---

fn redact(mut host: HostConfig) -> HostConfig {
    host.has_password = Some(host.password.is_some());
    host.has_passphrase = Some(host.passphrase.is_some());
    host.password = None;
    host.passphrase = None;
    host
}

pub fn get_hosts() -> Vec<HostConfig> {
    lock().hosts().into_iter().map(redact).collect()
}

pub fn get_host_with_secrets(id: &str) -> Result<Option<HostConfig>, String> {
    let Some(mut host) = lock().hosts().into_iter().find(|h| h.id == id) else {
        return Ok(None);
    };
    if let Some(value) = host.password.take() {
        host.password = Some(secrets::decrypt(&value)?);
    }
    if let Some(value) = host.passphrase.take() {
        host.passphrase = Some(secrets::decrypt(&value)?);
    }
    Ok(Some(host))
}

/// The interface never holds stored secrets: a blank field keeps the saved one
/// for the same sign-in method and drops it after switching methods.
pub fn save_host(host: HostConfig) -> Result<HostConfig, String> {
    save_host_with_settings(&mut lock(), host, None)
}

pub fn save_setup_host(
    host: HostConfig,
    preferences: Map<String, Value>,
) -> Result<HostConfig, String> {
    let host = save_host_with_settings(&mut lock(), host, Some(setup_settings(preferences)))?;
    clear_setup_reset();
    Ok(host)
}

pub fn finish_setup_without_server(preferences: Map<String, Value>) -> Result<(), String> {
    set_settings(setup_settings(preferences))?;
    clear_setup_reset();
    Ok(())
}

fn setup_settings(preferences: Map<String, Value>) -> Map<String, Value> {
    let mut patch = Map::new();
    for key in ["showHidden", "computeFolderSizes", "confirmDelete"] {
        if let Some(value) = preferences.get(key).and_then(Value::as_bool) {
            patch.insert(key.into(), Value::Bool(value));
        }
    }
    patch.insert("setupCompleted".into(), Value::Bool(true));
    patch
}

fn clear_setup_reset() {
    if let Err(error) = std::fs::remove_file(setup_reset_marker()) {
        if error.kind() != std::io::ErrorKind::NotFound {
            log::warn!("Could not clear the setup reset marker: {error}");
        }
    }
}

pub fn setup_reset_marker() -> PathBuf {
    profile_dir().join("setup-reset")
}

fn save_host_with_settings(
    store: &mut Store,
    mut host: HostConfig,
    settings_patch: Option<Map<String, Value>>,
) -> Result<HostConfig, String> {
    let mut hosts = store.hosts();
    let existing = hosts.iter().find(|h| h.id == host.id).cloned();
    if settings_patch.is_none() && existing.is_none() {
        let address = normalized_host_address(&host.address);
        if hosts.iter().any(|saved| {
            saved.port_or_default() == host.port_or_default()
                && saved.username.trim() == host.username.trim()
                && normalized_host_address(&saved.address) == address
        }) {
            return Err("This server is already in Saved connections.".into());
        }
    }
    let same_method = existing
        .as_ref()
        .is_some_and(|e| e.auth_method == host.auth_method);
    host.password = match host.password.filter(|p| !p.is_empty()) {
        Some(p) => Some(secrets::encrypt(&p)?),
        None if same_method && host.auth_method == AuthMethod::Password => {
            existing.as_ref().and_then(|e| e.password.clone())
        }
        None => None,
    };
    host.passphrase = match host.passphrase.filter(|p| !p.is_empty()) {
        Some(p) => Some(secrets::encrypt(&p)?),
        None if same_method && host.auth_method == AuthMethod::PrivateKey => {
            existing.as_ref().and_then(|e| e.passphrase.clone())
        }
        None => None,
    };
    host.has_password = None;
    host.has_passphrase = None;
    match hosts.iter_mut().find(|h| h.id == host.id) {
        Some(slot) => {
            host.group_id = host.group_id.or_else(|| slot.group_id.clone());
            host.last_connected_at = slot.last_connected_at;
            let mut extra = slot.extra.clone();
            extra.extend(host.extra);
            host.extra = extra;
            *slot = host.clone();
        }
        None => hosts.push(host.clone()),
    }
    if let Some(patch) = settings_patch {
        let mut settings = store.map("settings");
        settings.extend(patch);
        let mut data = store.data.clone();
        data.insert("hosts".into(), json!(hosts));
        data.insert("settings".into(), Value::Object(settings));
        store.commit(data)?;
    } else {
        store.set_hosts(&hosts)?;
    }
    Ok(redact(host))
}

fn normalized_host_address(address: &str) -> String {
    let address = address.trim();
    let unbracketed = address
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(address);
    match unbracketed.parse::<std::net::IpAddr>() {
        Ok(ip) => ip.to_string(),
        Err(_) => address.trim_end_matches('.').to_ascii_lowercase(),
    }
}

pub fn delete_host(id: &str) -> Result<(), String> {
    let mut store = lock();
    let mut hosts = store.hosts();
    let Some(index) = hosts.iter().position(|host| host.id == id) else {
        return Ok(());
    };
    let endpoint = hosts.remove(index).endpoint();
    let mut data = store.data.clone();
    data.insert("hosts".into(), json!(hosts));
    // Removing the last connection to an endpoint also clears its pinned key.
    if !hosts.iter().any(|host| host.endpoint() == endpoint) {
        let mut known = store.map("knownHosts");
        known.remove(&endpoint);
        data.insert("knownHosts".into(), Value::Object(known));
    }
    store.commit(data)
}

pub fn touch_host_connected(id: &str) -> Result<(), String> {
    let mut store = lock();
    let mut hosts = store.hosts();
    if let Some(host) = hosts.iter_mut().find(|h| h.id == id) {
        host.last_connected_at = Some(now_ms());
        return store.set_hosts(&hosts);
    }
    Ok(())
}

// --- Known host keys ---

/// Trust the first key only after the pin is saved, under the same lock as the check.
pub fn verify_host_key(endpoint: &str, hash: &str) -> Result<bool, String> {
    let mut store = lock();
    let mut known = store.map("knownHosts");
    if let Some(pinned) = known.get(endpoint).and_then(Value::as_str) {
        return Ok(pinned == hash);
    }
    known.insert(endpoint.into(), json!(hash));
    store.set("knownHosts", Value::Object(known))?;
    Ok(true)
}

// --- Groups ---

pub fn get_groups() -> Vec<Value> {
    lock().groups()
}

pub fn save_group(group: Value) -> Result<(), String> {
    let id = group
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("The group has no id.")?
        .to_string();
    let mut store = lock();
    let mut groups = store.groups();
    match groups
        .iter_mut()
        .find(|g| g.get("id").and_then(|v| v.as_str()) == Some(&id))
    {
        Some(slot) => *slot = group,
        None => groups.push(group),
    }
    store.set("groups", Value::Array(groups))
}

pub fn delete_group(id: &str) -> Result<(), String> {
    let mut store = lock();
    let mut groups = store.groups();
    groups.retain(|group| group.get("id").and_then(Value::as_str) != Some(id));
    let mut hosts = store.hosts();
    for host in &mut hosts {
        if host.group_id.as_ref().and_then(Value::as_str) == Some(id) {
            host.group_id = Some(Value::Null);
        }
    }
    let mut data = store.data.clone();
    data.insert("groups".into(), Value::Array(groups));
    data.insert("hosts".into(), json!(hosts));
    store.commit(data)
}

// --- Settings ---

pub fn get_settings() -> Map<String, Value> {
    lock().settings()
}

pub fn set_settings(patch: Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut store = lock();
    let stored = store.map("settings");
    let mut next = stored.clone();
    next.extend(patch);
    if next != stored {
        store.set("settings", Value::Object(next))?;
    }
    Ok(store.settings())
}

pub fn safe_file_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if cleaned.is_empty() {
        "server".into()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_legacy_profile_and_removes_only_cloud_metadata() {
        let profile = std::env::temp_dir().join(format!("versta-local-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&profile).unwrap();
        let file = profile.join("config.json");
        let legacy = json!({
            "hosts": [{
                "id": "server",
                "address": "example.test",
                "authMethod": "password",
                "password": "enc:v1:existing-secret",
                "groupId": "group",
                "lastConnectedAt": 100
            }],
            "groups": [{"id": "group", "name": "Work"}],
            "knownHosts": {"example.test:22": "fingerprint"},
            "settings": {"themeId": "light", "computeFolderSizes": true},
            "folderSizeDefaultMigrated": true,
            "other": {"olderBuildSetting": true},
            "authToken": "token",
            "authUser": {"id": "old-account"},
            "authExpiresAt": 1,
            "accountSkipped": false,
            "accountKey": "key",
            "vaultOwner": {"id": "old-account"},
            "vaultVersion": 3,
            "syncStamps": {"host:server": 1},
            "syncDeleted": {}
        });
        std::fs::write(&file, legacy.to_string()).unwrap();

        let store = Store::open(profile.clone()).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for key in ["hosts", "groups", "knownHosts", "settings", "other"] {
            assert_eq!(saved[key], legacy[key], "{key}");
        }
        assert_eq!(saved.as_object().unwrap().len(), 6);
        assert_eq!(store.hosts().len(), 1);
        assert!(store.settings()["computeFolderSizes"].as_bool().unwrap());
        assert_eq!(Store::open(profile.clone()).unwrap().data, store.data);

        std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn adding_an_existing_connection_leaves_the_store_unchanged() {
        let profile = std::env::temp_dir().join(format!("versta-local-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open(profile.clone()).unwrap();
        let host: HostConfig = serde_json::from_value(json!({
            "id": "original", "label": "Original", "address": "Example.test.",
            "username": "demo", "authMethod": "agent"
        }))
        .unwrap();
        save_host_with_settings(&mut store, host.clone(), None).unwrap();
        let before = store.data.clone();
        let mut draft = host.clone();
        draft.id = "new".into();
        draft.label = "Different label".into();
        draft.address = "example.TEST".into();
        draft.port = 22;
        assert_eq!(
            save_host_with_settings(&mut store, draft.clone(), None).unwrap_err(),
            "This server is already in Saved connections."
        );
        assert_eq!(store.data, before);
        assert_eq!(Store::open(profile.clone()).unwrap().data, before);

        draft.id = host.id;
        assert_eq!(
            save_host_with_settings(&mut store, draft.clone(), None)
                .unwrap()
                .label,
            "Different label"
        );
        draft.id = "other-account".into();
        draft.username = "other".into();
        save_host_with_settings(&mut store, draft, None).unwrap();
        assert_eq!(store.hosts().len(), 2);
        assert_eq!(
            normalized_host_address("[2001:0db8::1]"),
            normalized_host_address("2001:db8:0:0:0:0:0:1")
        );

        std::fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn failed_write_does_not_change_loaded_settings() {
        let profile = std::env::temp_dir().join(format!("versta-local-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open(profile.clone()).unwrap();
        let original = store.data.clone();
        store.file = profile.join("missing").join("config.json");
        assert!(store.set("settings", json!({"themeId": "light"})).is_err());
        assert_eq!(store.data, original);
        std::fs::remove_dir_all(profile).unwrap();
    }
}
