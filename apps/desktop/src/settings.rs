//! Connection settings. The server address lives in a JSON file in the user's config directory.
//! The access token lives in the operating system's credential store (Windows Credential
//! Manager), never in the file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const SERVICE: &str = "poe-agent";
const TOKEN_USER: &str = "server-token";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Base address of the patch-notes server, without a trailing slash.
    #[serde(default)]
    pub server_url: Option<String>,
    /// The user has been through onboarding, so it isn't shown again.
    #[serde(default)]
    pub onboarded: bool,
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        config_dir().map(|dir| dir.join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or("This system has no config directory")?;
        self.save_to(&path)
    }

    /// Reads the file; a missing or unreadable file gives the defaults.
    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                tracing::warn!(%error, ?path, "settings file is not valid; using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {dir:?}: {e}"))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("Couldn't write {path:?}: {e}"))
    }
}

/// The app's folder in the user's config directory.
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("poe-agent"))
}

/// The file the user's characters are saved in.
pub fn characters_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("characters.json"))
}

fn token_entry() -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(SERVICE, TOKEN_USER)
}

/// The saved token, if there is one.
pub fn load_token() -> Option<String> {
    match token_entry().and_then(|entry| entry.get_password()) {
        Ok(token) if !token.trim().is_empty() => Some(token),
        Ok(_) | Err(keyring::Error::NoEntry) => None,
        Err(error) => {
            tracing::warn!(%error, "reading the saved token failed");
            None
        }
    }
}

pub fn save_token(token: &str) -> Result<(), String> {
    token_entry()
        .and_then(|entry| entry.set_password(token))
        .map_err(|e| format!("Couldn't save the token to the system credential store: {e}"))
}

pub fn clear_token() {
    match token_entry().and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(error) => tracing::warn!(%error, "deleting the saved token failed"),
    }
}

/// Turns what the user typed into a base address: adds `https://` when no scheme is given,
/// and drops a trailing slash.
pub fn normalize_url(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter the server address".into());
    }
    let with_scheme = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = reqwest::Url::parse(&with_scheme)
        .map_err(|_| format!("\"{input}\" isn't a valid address"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("The address must start with http:// or https://".into());
    }
    if url.host_str().is_none() {
        return Err(format!("\"{input}\" has no host name"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("The address shouldn't have a query or fragment".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_addresses() {
        let ok = |s: &str| normalize_url(s).unwrap();
        assert_eq!(
            ok("https://host.ts.net/poe-agent/"),
            "https://host.ts.net/poe-agent"
        );
        assert_eq!(
            ok("  host.ts.net/poe-agent "),
            "https://host.ts.net/poe-agent"
        );
        assert_eq!(ok("http://localhost:8080"), "http://localhost:8080");
    }

    #[test]
    fn rejects_bad_addresses() {
        assert!(normalize_url("   ").is_err());
        assert!(normalize_url("ftp://host").is_err());
        assert!(normalize_url("https://host/?token=x").is_err());
        assert!(normalize_url("http://").is_err());
    }

    #[test]
    fn settings_round_trip_and_tolerate_damage() {
        let dir = std::env::temp_dir().join(format!("poe-agent-settings-{}", std::process::id()));
        let path = dir.join("nested").join("settings.json");
        assert_eq!(Settings::load_from(&path), Settings::default());

        let settings = Settings {
            server_url: Some("https://host/poe-agent".into()),
            onboarded: true,
        };
        settings.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path), settings);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("token"));

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&path), Settings::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
