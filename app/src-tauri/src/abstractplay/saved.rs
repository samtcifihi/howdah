//! Only a name is needed to draw the login form. Opening a keychain may
//! prompt or block, so do it only on an explicit action, off the UI thread.

use crate::dto::ApiError;
use crate::gameroom::SavedLogin;
use howdah_abstractplay::Site;
use keyring::{Entry, Error};
use std::path::PathBuf;

#[derive(Clone)]
pub(super) struct Saved {
    file: Option<PathBuf>,
    site: Site,
}

const SERVICE: &str = "io.github.janzert.howdah.abstractplay";

fn unavailable() -> ApiError {
    ApiError::state(
        "Cannot access the system credential store. Unlock it, or log in without remembering a new login.",
    )
}

impl Saved {
    pub(super) fn new(file: Option<PathBuf>, site: Site) -> Self {
        Self { file, site }
    }

    pub(super) fn info(&self) -> (Option<String>, bool) {
        let value = self
            .file
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let Some(v) = value else { return (None, false) };
        (v["username"].as_str().map(String::from), v.get("password").is_some())
    }

    fn entry(&self) -> Result<Entry, ApiError> {
        if self.file.is_none() {
            return Err(ApiError::state("Remembering an Abstract Play login requires the desktop app."));
        }
        Entry::new(SERVICE, self.site.record_site()).map_err(|_| unavailable())
    }

    pub(super) fn load(&self, username: &str) -> Result<String, ApiError> {
        let (name, legacy) = self.info();
        if name.as_deref() != Some(username) || username.is_empty() {
            return Err(ApiError::illegal("Enter a username and password."));
        }
        if legacy {
            return SavedLogin::new(self.file.clone())
                .load()
                .filter(|(user, _)| user == username)
                .map(|(_, token)| token)
                .ok_or_else(unavailable);
        }
        read(&self.entry()?, username)
    }

    pub(super) fn save(&self, username: &str, token: &str) -> Result<(), ApiError> {
        let entry = self.entry()?;
        let path = self.file.as_ref().ok_or_else(unavailable)?;
        // Binary secrets avoid the Windows UTF-16 password size penalty.
        let secret = serde_json::to_vec(&(username, token)).map_err(|_| unavailable())?;
        entry.set_secret(&secret).map_err(|_| unavailable())?;
        let marker = serde_json::json!({"username":username,"storage":"keyring"});
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut options = std::fs::OpenOptions::new();
            options.create(true).truncate(true).write(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            use std::io::Write;
            options.open(path)?.write_all(marker.to_string().as_bytes())
        };
        if write().is_err() {
            let _ = entry.delete_credential();
            return Err(ApiError::state("Could not save the login name."));
        }
        Ok(())
    }

    pub(super) fn forget(&self) -> Result<(), ApiError> {
        let Some(path) = &self.file else { return Ok(()) };
        match path.try_exists() {
            Ok(false) => return Ok(()),
            Err(_) => return Err(ApiError::state("Cannot check for a saved login.")),
            Ok(true) => {}
        }
        if !self.info().1 {
            match self.entry()?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => {}
                Err(_) => return Err(unavailable()),
            }
        }
        std::fs::remove_file(path).map_err(|_| ApiError::state("Could not remove the saved login file."))
    }
}

fn read(entry: &Entry, username: &str) -> Result<String, ApiError> {
    let bytes = entry.get_secret().map_err(|_| unavailable())?;
    let (user, token): (String, String) = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    if username != user || token.is_empty() {
        return Err(ApiError::state("Saved login does not match. Enter your password again."));
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_must_match_the_secret_and_errors_hide_it() {
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        entry.set_secret(br#"["Ada","test-secret"]"#).unwrap();
        assert_eq!(read(&entry, "Ada").unwrap(), "test-secret");
        assert!(!read(&entry, "Eve").unwrap_err().message.contains("test-secret"));
        entry.delete_credential().unwrap();
        assert!(read(&entry, "Ada").is_err());
        assert_ne!(Site::Dev.record_site(), Site::Production.record_site());
    }

    #[test]
    fn legacy_login_can_be_removed_without_network_or_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let file = Some(dir.path().join("login.json"));
        SavedLogin::new(file.clone()).save("Ada", "old").unwrap();
        let saved = Saved::new(file, Site::Production);
        assert_eq!(saved.info(), (Some("Ada".into()), true));
        assert_eq!(saved.load("Ada").unwrap(), "old");
        assert!(saved.load("Eve").is_err());
        saved.forget().unwrap();
        assert_eq!(saved.info(), (None, false));
        assert!(Saved::new(None, Site::Dev).save("Ada", "new").is_err());
    }
}
