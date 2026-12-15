//! Server configuration, read from the environment.

use std::net::SocketAddr;

/// The shortest API token accepted, so a placeholder like `changeme` can't ship.
pub const MIN_TOKEN_LEN: usize = 32;

const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8080";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("API_TOKEN must be at least {MIN_TOKEN_LEN} characters")]
    TokenTooShort,
    #[error("BIND_ADDR {0:?} is not a socket address")]
    BadBindAddr(String),
}

pub struct Config {
    pub database_url: String,
    pub api_token: String,
    pub bind_addr: SocketAddr,
}

impl std::fmt::Debug for Config {
    // Keep the token and the database password out of logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .finish_non_exhaustive()
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url = lookup("DATABASE_URL")
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::Missing("DATABASE_URL"))?;
        let api_token = lookup("API_TOKEN")
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::Missing("API_TOKEN"))?;
        if api_token.len() < MIN_TOKEN_LEN {
            return Err(ConfigError::TokenTooShort);
        }
        let bind = lookup("BIND_ADDR").unwrap_or_else(|| DEFAULT_BIND_ADDR.to_owned());
        let bind_addr = bind.parse().map_err(|_| ConfigError::BadBindAddr(bind))?;
        Ok(Self {
            database_url,
            api_token,
            bind_addr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn reads_required_values_and_defaults_the_bind_address() {
        let config = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("API_TOKEN", TOKEN),
        ]))
        .unwrap();
        assert_eq!(config.bind_addr.to_string(), DEFAULT_BIND_ADDR);
        assert_eq!(config.api_token, TOKEN);
    }

    #[test]
    fn rejects_a_missing_or_short_token() {
        let missing = Config::from_lookup(lookup(&[("DATABASE_URL", "postgres://x")]));
        assert!(matches!(missing, Err(ConfigError::Missing("API_TOKEN"))));
        let short = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("API_TOKEN", "changeme"),
        ]));
        assert!(matches!(short, Err(ConfigError::TokenTooShort)));
    }

    #[test]
    fn debug_output_hides_secrets() {
        let config = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://u:pw@h/db"),
            ("API_TOKEN", TOKEN),
        ]))
        .unwrap();
        let debug = format!("{config:?}");
        assert!(!debug.contains(TOKEN) && !debug.contains("pw"));
    }
}
