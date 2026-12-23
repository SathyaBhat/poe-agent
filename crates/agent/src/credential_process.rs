//! A `credential_process` provider that runs the command without a console window.
//!
//! aws-config runs a profile's `credential_process` through `cmd.exe /C` without
//! `CREATE_NO_WINDOW`. From a GUI app (the release desktop build uses the `windows` subsystem),
//! Windows then opens a console window for it the first time a model call needs credentials.
//! This provider runs the same command line the same way, but hidden.

use std::time::SystemTime;

use aws_credential_types::Credentials;
use aws_credential_types::provider::error::CredentialsError;
use aws_credential_types::provider::{self, ProvideCredentials, future};
use aws_runtime::env_config::file::EnvConfigFiles;
use aws_types::os_shim_internal::{Env, Fs};
use serde::Deserialize;

/// `CREATE_NO_WINDOW` from the Win32 process creation flags.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug)]
pub struct HiddenCredentialProcess {
    command: String,
}

impl HiddenCredentialProcess {
    /// The provider for `profile`'s `credential_process`, or `None` if the profile has none (or
    /// the AWS config can't be read), in which case the SDK's own profile provider applies.
    /// Reads the same files as the SDK, so `AWS_CONFIG_FILE` is honoured.
    pub async fn for_profile(profile: &str) -> Option<Self> {
        let profiles =
            aws_config::profile::load(&Fs::real(), &Env::real(), &EnvConfigFiles::default(), None)
                .await
                .inspect_err(|error| tracing::debug!(%error, "reading the AWS profile files"))
                .ok()?;
        let command = profiles
            .get_profile(profile)?
            .get("credential_process")?
            .trim();
        (!command.is_empty()).then(|| Self {
            command: command.to_owned(),
        })
    }

    async fn credentials(&self) -> provider::Result {
        use std::os::windows::process::CommandExt;

        // As aws-config does: the whole command line, quoted once more, as cmd.exe expects.
        let mut command = std::process::Command::new("cmd.exe");
        command
            .arg("/C")
            .raw_arg(format!("\"{}\"", self.command))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null());
        let output = tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|e| {
                CredentialsError::provider_error(format!(
                    "running the credential process failed: {e}"
                ))
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CredentialsError::provider_error(format!(
                "the credential process exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }
        parse(&output.stdout).map_err(CredentialsError::provider_error)
    }
}

impl ProvideCredentials for HiddenCredentialProcess {
    fn provide_credentials<'a>(&'a self) -> future::ProvideCredentials<'a>
    where
        Self: 'a,
    {
        future::ProvideCredentials::new(self.credentials())
    }
}

/// The credential process output format (version 1).
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProcessOutput {
    version: i64,
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
    expiration: Option<String>,
}

fn parse(stdout: &[u8]) -> Result<Credentials, String> {
    let output: ProcessOutput = serde_json::from_slice(stdout)
        .map_err(|e| format!("the credential process output isn't valid: {e}"))?;
    if output.version != 1 {
        return Err(format!(
            "the credential process output has version {}, expected 1",
            output.version
        ));
    }
    let expiry = output
        .expiration
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map(SystemTime::from)
                .map_err(|e| format!("the credential expiration {value:?} isn't RFC 3339: {e}"))
        })
        .transpose()?;
    Ok(Credentials::new(
        output.access_key_id,
        output.secret_access_key,
        output.session_token,
        expiry,
        "CredentialProcess",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_signing_helper_output() {
        let credentials = parse(
            br#"{"Version":1,"AccessKeyId":"AKID","SecretAccessKey":"SECRET",
                "SessionToken":"TOKEN","Expiration":"2026-12-20T10:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(credentials.access_key_id(), "AKID");
        assert_eq!(credentials.secret_access_key(), "SECRET");
        assert_eq!(credentials.session_token(), Some("TOKEN"));
        let expected: SystemTime = chrono::DateTime::parse_from_rfc3339("2026-12-20T10:00:00Z")
            .unwrap()
            .into();
        assert_eq!(credentials.expiry(), Some(expected));
    }

    #[test]
    fn rejects_other_versions_and_bad_expirations() {
        assert!(parse(br#"{"Version":2,"AccessKeyId":"a","SecretAccessKey":"b"}"#).is_err());
        assert!(
            parse(br#"{"Version":1,"AccessKeyId":"a","SecretAccessKey":"b","Expiration":"soon"}"#)
                .is_err()
        );
        assert!(parse(b"not json").is_err());
    }

    #[tokio::test]
    async fn runs_the_command_hidden_and_reads_its_output() {
        let provider = HiddenCredentialProcess {
            command: r#"echo {"Version":1,"AccessKeyId":"AKID","SecretAccessKey":"S"}"#.into(),
        };
        let credentials = provider.provide_credentials().await.unwrap();
        assert_eq!(credentials.access_key_id(), "AKID");

        let failing = HiddenCredentialProcess {
            command: "exit 3".into(),
        };
        assert!(failing.provide_credentials().await.is_err());
    }
}
