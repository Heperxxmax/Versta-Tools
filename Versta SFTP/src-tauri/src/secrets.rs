//! Encrypts saved passwords and passphrases the same way the Electron build did.
//!
//! Electron's `safeStorage` on Windows uses Chromium's scheme: a random AES-256
//! key, protected with DPAPI, lives in `Local State` under `os_crypt.encrypted_key`,
//! and every value is `v10 || nonce(12) || AES-256-GCM(ciphertext || tag)`.
//! Keeping that exact format means existing profiles open without asking for
//! passwords again, and a value written here still opens in an older build.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngCore;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Prefix the Electron store put in front of every encrypted value.
pub const ENC_PREFIX: &str = "enc:v1:";
const CHROMIUM_PREFIX: &[u8] = b"v10";
#[cfg(windows)]
const DPAPI_PREFIX: &[u8] = b"DPAPI";

static MASTER_KEY: OnceLock<Result<[u8; 32], String>> = OnceLock::new();
static LOCAL_STATE: OnceLock<PathBuf> = OnceLock::new();

pub const UNAVAILABLE: &str = "Encryption is not available on this system, so the password cannot be saved safely. Use key authentication or an SSH agent.";
pub const UNREADABLE: &str = "Could not decrypt the saved data. Enter the password again.";

/// Must be called once at start-up, before anything is encrypted.
pub fn init(profile_dir: &Path) {
    let _ = LOCAL_STATE.set(profile_dir.join("Local State"));
}

fn master_key() -> Result<[u8; 32], String> {
    MASTER_KEY
        .get_or_init(|| {
            let path = LOCAL_STATE.get().ok_or_else(|| UNAVAILABLE.to_string())?;
            load_or_create_key(path)
        })
        .clone()
}

#[cfg(windows)]
fn load_or_create_key(path: &Path) -> Result<[u8; 32], String> {
    let mut state: serde_json::Value = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| UNAVAILABLE.to_string())?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return Err(UNAVAILABLE.into()),
    };
    if let Some(encoded) = state
        .pointer("/os_crypt/encrypted_key")
        .and_then(|v| v.as_str())
    {
        let wrapped = B64.decode(encoded).map_err(|_| UNAVAILABLE.to_string())?;
        let blob = wrapped
            .strip_prefix(DPAPI_PREFIX)
            .ok_or_else(|| UNAVAILABLE.to_string())?;
        let key = dpapi::unprotect(blob)?;
        return key.try_into().map_err(|_| UNAVAILABLE.to_string());
    }

    // A fresh profile: create the key the way Chromium would.
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    let mut wrapped = DPAPI_PREFIX.to_vec();
    wrapped.extend(dpapi::protect(&key)?);
    if !state.is_object() {
        state = serde_json::json!({});
    }
    let root = state.as_object_mut().expect("object");
    let os_crypt = root
        .entry("os_crypt")
        .or_insert_with(|| serde_json::json!({}));
    if !os_crypt.is_object() {
        *os_crypt = serde_json::json!({});
    }
    os_crypt
        .as_object_mut()
        .expect("object")
        .insert("encrypted_key".into(), B64.encode(wrapped).into());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| UNAVAILABLE.to_string())?;
    }
    crate::store::write_atomic(path, serde_json::to_string(&state).unwrap().as_bytes())
        .map_err(|_| UNAVAILABLE.to_string())?;
    Ok(key)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn load_or_create_key(_path: &Path) -> Result<[u8; 32], String> {
    Err(UNAVAILABLE.into())
}

/// Keep the profile's encryption key in the macOS Keychain. The profile path
/// identifies the entry, so test profiles and the normal profile never share
/// a key. Unlike Windows, no wrapped key needs to be written to Local State.
#[cfg(target_os = "macos")]
fn load_or_create_key(path: &Path) -> Result<[u8; 32], String> {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use security_framework_sys::base::errSecItemNotFound;

    const SERVICE: &str = "com.example.sftpclient.master-key";
    let account = path.to_string_lossy();
    match get_generic_password(SERVICE, &account) {
        Ok(bytes) => bytes.try_into().map_err(|_| UNAVAILABLE.to_string()),
        Err(error) if error.code() == errSecItemNotFound => {
            let mut key = [0u8; 32];
            rand::thread_rng().fill_bytes(&mut key);
            set_generic_password(SERVICE, &account, &key)
                .map_err(|_| UNAVAILABLE.to_string())?;
            Ok(key)
        }
        Err(_) => Err(UNAVAILABLE.into()),
    }
}

pub fn encrypt(value: &str) -> Result<String, String> {
    let key = master_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| UNAVAILABLE.to_string())?;
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let sealed = cipher
        .encrypt(Nonce::from_slice(&nonce), value.as_bytes())
        .map_err(|_| UNAVAILABLE.to_string())?;
    let mut out = CHROMIUM_PREFIX.to_vec();
    out.extend_from_slice(&nonce);
    out.extend(sealed);
    Ok(format!("{ENC_PREFIX}{}", B64.encode(out)))
}

pub fn decrypt(value: &str) -> Result<String, String> {
    // Untagged values were written by an older build; they are the same blob.
    let encoded = value.strip_prefix(ENC_PREFIX).unwrap_or(value);
    let raw = B64.decode(encoded).map_err(|_| UNREADABLE.to_string())?;
    let plain = if let Some(rest) = raw.strip_prefix(CHROMIUM_PREFIX) {
        if rest.len() < 12 + 16 {
            return Err(UNREADABLE.into());
        }
        let key = master_key().map_err(|_| UNREADABLE.to_string())?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| UNREADABLE.to_string())?;
        cipher
            .decrypt(Nonce::from_slice(&rest[..12]), &rest[12..])
            .map_err(|_| UNREADABLE.to_string())?
    } else {
        // Chromium before v80 protected each value with DPAPI directly.
        dpapi::unprotect(&raw).map_err(|_| UNREADABLE.to_string())?
    };
    String::from_utf8(plain).map_err(|_| UNREADABLE.to_string())
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn windows_profile_key_can_be_reopened() {
        let profile = std::env::temp_dir().join(format!("versta-dpapi-test-{}", uuid::Uuid::new_v4()));
        let local_state = profile.join("Local State");
        let result = super::load_or_create_key(&local_state).and_then(|created| {
            super::load_or_create_key(&local_state).map(|reopened| created == reopened)
        });
        if profile.exists() {
            std::fs::remove_dir_all(&profile).unwrap();
        }
        assert!(result.unwrap(), "the reopened key must match the one saved");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires an unlocked macOS Keychain"]
    fn macos_keychain_roundtrip() {
        use security_framework::passwords::delete_generic_password;

        let account = std::env::temp_dir()
            .join(format!("versta-keychain-test-{}", uuid::Uuid::new_v4()))
            .join("Local State");
        let first = super::load_or_create_key(&account).unwrap();
        let second = super::load_or_create_key(&account).unwrap();
        assert_eq!(first, second);
        delete_generic_password("com.example.sftpclient.master-key", &account.to_string_lossy())
            .unwrap();
    }

    /// Opens values an Electron build saved in a copy of a real profile.
    /// Run with VERSTA_TEST_PROFILE set; prints counts only, never values.
    #[test]
    #[ignore]
    fn opens_electron_profile() {
        let dir = std::path::PathBuf::from(std::env::var("VERSTA_TEST_PROFILE").unwrap());
        super::init(&dir);
        let config: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap())
                .unwrap();
        let mut values: Vec<&str> = Vec::new();
        for host in config["hosts"].as_array().unwrap() {
            for field in ["password", "passphrase"] {
                if let Some(v) = host[field].as_str() {
                    values.push(v);
                }
            }
        }
        let opened = values.iter().filter(|v| super::decrypt(v).is_ok()).count();
        println!("opened {opened} of {} saved secrets", values.len());
        assert_eq!(opened, values.len());
        let round = super::encrypt("check").unwrap();
        assert_eq!(super::decrypt(&round).unwrap(), "check");
    }
}

#[cfg(windows)]
mod dpapi {
    use super::UNAVAILABLE;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn run(input: &[u8], protect: bool) -> Result<Vec<u8>, String> {
        let data_in = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut data_out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: the input blob points at a live slice for the duration of the call,
        // and the output buffer is allocated by Windows and released with LocalFree.
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &data_in,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut data_out,
                )
            } else {
                CryptUnprotectData(
                    &data_in,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut data_out,
                )
            }
        };
        if ok == 0 || data_out.pbData.is_null() {
            return Err(UNAVAILABLE.into());
        }
        // SAFETY: Windows returned `cbData` valid bytes at `pbData`.
        let bytes = unsafe {
            std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize).to_vec()
        };
        unsafe { LocalFree(data_out.pbData as _) };
        Ok(bytes)
    }

    pub fn protect(input: &[u8]) -> Result<Vec<u8>, String> {
        run(input, true)
    }

    pub fn unprotect(input: &[u8]) -> Result<Vec<u8>, String> {
        run(input, false)
    }
}

#[cfg(not(windows))]
mod dpapi {
    use super::UNAVAILABLE;

    pub fn unprotect(_input: &[u8]) -> Result<Vec<u8>, String> {
        Err(UNAVAILABLE.into())
    }
}
