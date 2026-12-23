//! Bedrock configuration for poe-agent: the AWS profile, region and the two allowed models.
//!
//! The IAM roles (see `infra/aws/`) can only invoke the `au.` Sonnet and Haiku inference
//! profiles, so [`ModelChoice`] offers only those.

use aws_config::profile::ProfileFileCredentialsProvider;
use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_credential_types::provider::SharedCredentialsProvider;
use aws_types::service_config::{LoadServiceConfig, ServiceConfigKey};
use strands::models::CacheConfig;
use strands::models::bedrock::BedrockModel;

/// AWS profile whose `credential_process` gets IAM Roles Anywhere credentials.
pub const PROFILE: &str = "poe-agent";
/// Region of the Bedrock endpoint and the `au.` inference profiles.
pub const REGION: &str = "ap-southeast-2";

/// The models the poe-agent roles may invoke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelChoice {
    /// Orchestration and analysis.
    Sonnet,
    /// Extraction.
    Haiku,
}

impl ModelChoice {
    pub fn model_id(self) -> &'static str {
        match self {
            Self::Sonnet => "au.anthropic.claude-sonnet-5-5",
            Self::Haiku => "au.anthropic.claude-haiku-5-5",
        }
    }
}

impl std::str::FromStr for ModelChoice {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "sonnet" => Ok(Self::Sonnet),
            "haiku" => Ok(Self::Haiku),
            other => Err(format!("unknown model {other:?}, expected sonnet or haiku")),
        }
    }
}

/// Loads AWS config that always uses `profile`'s credentials in `region`.
///
/// Credentials come only from the profile, so `AWS_PROFILE` and `AWS_ACCESS_KEY_ID` in the
/// environment are ignored. On Windows, a profile's `credential_process` runs without a console
/// window (see [`crate::credential_process`]). `AWS_BEARER_TOKEN_BEDROCK` (a Bedrock API key, which the SDK would
/// otherwise prefer over SigV4) is hidden from the Bedrock client.
pub async fn sdk_config(profile: &str, region: &str) -> SdkConfig {
    let credentials = credentials_provider(profile).await;
    let loaded = aws_config::defaults(BehaviorVersion::latest())
        .profile_name(profile)
        .region(Region::new(region.to_owned()))
        .credentials_provider(credentials)
        .load()
        .await;
    let filtered = WithoutBedrockApiKey(loaded.clone());
    loaded.into_builder().service_config(filtered).build()
}

#[cfg(windows)]
async fn credentials_provider(profile: &str) -> SharedCredentialsProvider {
    match crate::credential_process::HiddenCredentialProcess::for_profile(profile).await {
        Some(provider) => SharedCredentialsProvider::new(provider),
        None => SharedCredentialsProvider::new(profile_provider(profile)),
    }
}

#[cfg(not(windows))]
async fn credentials_provider(profile: &str) -> SharedCredentialsProvider {
    SharedCredentialsProvider::new(profile_provider(profile))
}

fn profile_provider(profile: &str) -> ProfileFileCredentialsProvider {
    ProfileFileCredentialsProvider::builder()
        .profile_name(profile)
        .build()
}

/// How much the model reasons before answering. Haiku 5.5 defaults to medium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl std::str::FromStr for Effort {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            other => Err(format!(
                "unknown effort {other:?}, expected low, medium or high"
            )),
        }
    }
}

/// A Bedrock model on `sdk_config`, with prompt caching on and the model's default effort.
pub fn model(choice: ModelChoice, sdk_config: SdkConfig, max_tokens: u64) -> BedrockModel {
    build(choice, sdk_config, max_tokens, None)
}

/// Like [`model`], at a set reasoning effort.
pub fn model_with_effort(
    choice: ModelChoice,
    sdk_config: SdkConfig,
    max_tokens: u64,
    effort: Effort,
) -> BedrockModel {
    build(choice, sdk_config, max_tokens, Some(effort))
}

fn build(
    choice: ModelChoice,
    sdk_config: SdkConfig,
    max_tokens: u64,
    effort: Option<Effort>,
) -> BedrockModel {
    let fields =
        effort.map(|effort| serde_json::json!({"output_config": {"effort": effort.as_str()}}));
    BedrockModel::builder()
        .model_id(choice.model_id())
        .max_tokens(max_tokens)
        .maybe_additional_request_fields(fields)
        .maybe_region(sdk_config.region().map(ToString::to_string))
        .sdk_config(sdk_config)
        .cache_config(CacheConfig::default())
        .build()
}

/// Service config that hides the Bedrock API key and passes every other key through.
#[derive(Debug)]
struct WithoutBedrockApiKey(SdkConfig);

/// The env key the Bedrock client reads its API key from (`AWS_BEARER_TOKEN_BEDROCK`).
const BEARER_TOKEN_ENV: &str = "AWS_BEARER_TOKEN";

impl LoadServiceConfig for WithoutBedrockApiKey {
    fn load_config(&self, key: ServiceConfigKey<'_>) -> Option<String> {
        if is_bedrock_api_key(&key) {
            return None;
        }
        self.0.service_config()?.load_config(key)
    }
}

fn is_bedrock_api_key(key: &ServiceConfigKey<'_>) -> bool {
    key.env() == BEARER_TOKEN_ENV && key.service_id().eq_ignore_ascii_case("bedrock")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key<'a>(service_id: &'a str, env: &'a str) -> ServiceConfigKey<'a> {
        ServiceConfigKey::builder()
            .service_id(service_id)
            .env(env)
            .profile("")
            .build()
            .unwrap()
    }

    #[test]
    fn hides_only_the_bedrock_api_key() {
        assert!(is_bedrock_api_key(&key("bedrock", "AWS_BEARER_TOKEN")));
        assert!(!is_bedrock_api_key(&key("bedrock", "AWS_ENDPOINT_URL")));
        assert!(!is_bedrock_api_key(&key("s3", "AWS_BEARER_TOKEN")));
    }

    #[test]
    fn parses_model_choice() {
        assert_eq!("Sonnet".parse(), Ok(ModelChoice::Sonnet));
        assert_eq!("haiku".parse(), Ok(ModelChoice::Haiku));
        assert!("opus".parse::<ModelChoice>().is_err());
    }
}
