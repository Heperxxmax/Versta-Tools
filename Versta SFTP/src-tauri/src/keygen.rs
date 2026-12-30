//! Creates an ed25519 key for a server and installs it there, like the Electron
//! build's "generate SSH key" action.

use crate::sftp;
use crate::store;
use crate::types::{AuthMethod, GeneratedSshKeyResult, HostConfig};
use rand::RngCore;
use russh::keys::ssh_key::private::{Ed25519Keypair, KeypairData};
use russh::keys::ssh_key::public::KeyData;
use russh::keys::ssh_key::{LineEnding, PrivateKey, PublicKey};

fn create_ed25519() -> Result<(String, String), String> {
    let mut seed = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut seed);
    let pair = Ed25519Keypair::from_seed(&seed);
    let public = PublicKey::new(KeyData::Ed25519(pair.public), "Versta");
    let private = PrivateKey::new(KeypairData::Ed25519(pair), "Versta generated key")
        .map_err(|e| e.to_string())?;
    let private_text = private
        .to_openssh(LineEnding::LF)
        .map_err(|e| e.to_string())?
        .to_string();
    let public_text = public.to_openssh().map_err(|e| e.to_string())?;
    Ok((private_text, public_text))
}

pub async fn generate(
    mut host: HostConfig,
    password: String,
) -> Result<GeneratedSshKeyResult, String> {
    if password.trim().is_empty() {
        return Err("Enter your SFTP password to check access to the server.".into());
    }
    host.auth_method = AuthMethod::Password;
    host.password = Some(password);
    let password_session = uuid::Uuid::new_v4().to_string();
    let key_session = uuid::Uuid::new_v4().to_string();
    let result = async {
        sftp::connect(&password_session, &host).await?;
        let (private_key, public_key) = create_ed25519()?;
        let dir = store::managed_key_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!(
            "{}-{}.key",
            store::safe_file_id(&host.id),
            uuid::Uuid::new_v4()
        ));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, private_key.as_bytes()))
            .map_err(|e| format!("Could not save the key: {e}"))?;
        let private_key_path = path.to_string_lossy().into_owned();

        // Managed SFTP accounts may not allow writing ~/.ssh/authorized_keys.
        let installed_on_server = sftp::install_authorized_key(&password_session, &public_key)
            .await
            .is_ok();
        let mut accepted_by_server = false;
        if installed_on_server {
            let mut key_host = host.clone();
            key_host.auth_method = AuthMethod::PrivateKey;
            key_host.password = None;
            key_host.passphrase = None;
            key_host.private_key_path = Some(private_key_path.clone());
            // The server may allow passwords only; the key is kept for later either way.
            accepted_by_server = sftp::connect(&key_session, &key_host).await.is_ok();
        }
        Ok(GeneratedSshKeyResult {
            private_key_path,
            public_key,
            installed_on_server,
            accepted_by_server,
        })
    }
    .await;
    sftp::disconnect(&key_session).await;
    sftp::disconnect(&password_session).await;
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn key_round_trips() {
        let (private, public) = super::create_ed25519().unwrap();
        assert!(private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(public.starts_with("ssh-ed25519 ") && public.ends_with(" Versta"));
        let parsed = russh::keys::decode_secret_key(&private, None).unwrap();
        assert_eq!(
            parsed.public_key().to_openssh().unwrap().split(' ').nth(1),
            public.split(' ').nth(1)
        );
    }
}
