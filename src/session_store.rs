//! Windows user-bound DPAPI storage for one validated Mattermost session.
//! Passwords and one-time MFA codes are never written to disk.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

const ENTROPY: &[u8] = b"mattermost-lite-native-session-v1";
const MAX_FILE_BYTES: usize = 12 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub server: String,
    pub token: String,
}

fn check(session: &Session) -> Result<()> {
    if session.server.len() > 1024 ||
        !(session.server.starts_with("https://")
          || session.server.starts_with("http://localhost:")
          || session.server.starts_with("http://127.0.0.1:")) {
        bail!("Invalid saved server");
    }
    if session.token.is_empty() || session.token.len() > 4096 {
        bail!("Invalid saved token");
    }
    Ok(())
}

#[cfg(windows)]
fn path() -> Result<std::path::PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .context("Local Windows profile directory is unavailable")?;
    Ok(std::path::PathBuf::from(local)
        .join("MattermostLite").join("session.dat"))
}

#[cfg(windows)]
pub fn load() -> Result<Option<Session>> {
    use windows_dpapi::{decrypt_data, Scope};
    let data = match std::fs::read(path()?) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if data.is_empty() || data.len() > MAX_FILE_BYTES { bail!("Invalid session file size"); }
    let plaintext = decrypt_data(&data, Scope::User, Some(ENTROPY))
        .context("Unable to decrypt session in the current Windows account")?;
    let session: Session = serde_json::from_slice(&plaintext)?;
    check(&session)?;
    Ok(Some(session))
}

#[cfg(windows)]
pub fn save(server: &str, token: &str) -> Result<()> {
    use windows_dpapi::{encrypt_data, Scope};
    let session = Session { server: server.to_owned(), token: token.to_owned() };
    check(&session)?;
    let encrypted = encrypt_data(&serde_json::to_vec(&session)?,
        Scope::User, Some(ENTROPY))?;
    if encrypted.len() > MAX_FILE_BYTES { bail!("Session too large"); }
    let target = path()?;
    let dir = target.parent().context("Invalid session path")?;
    std::fs::create_dir_all(dir)?;
    let temporary = target.with_extension("tmp");
    std::fs::write(&temporary, encrypted)?;
    std::fs::rename(temporary, target)?;
    Ok(())
}

#[cfg(windows)]
pub fn clear() -> Result<()> {
    match std::fs::remove_file(path()?) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

#[cfg(not(windows))]
pub fn load() -> Result<Option<Session>> { Ok(None) }
#[cfg(not(windows))]
pub fn save(_: &str, _: &str) -> Result<()> { Ok(()) }
#[cfg(not(windows))]
pub fn clear() -> Result<()> { Ok(()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_validation_rejects_invalid_hosts_and_tokens() {
        assert!(check(&Session {
            server: "https://chat.example.com".into(), token: "opaque".into()
        }).is_ok());
        assert!(check(&Session {
            server: "file:///private".into(), token: "opaque".into()
        }).is_err());
        assert!(check(&Session {
            server: "https://chat.example.com".into(), token: String::new()
        }).is_err());
    }
}
