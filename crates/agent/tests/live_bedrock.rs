//! Live Bedrock checks. They need the `poe-agent` AWS profile, so they are ignored by default:
//!
//! ```text
//! cargo test -p agent --test live_bedrock -- --ignored
//! ```

use agent::bedrock::{self, ModelChoice};
use strands::Agent;
use strands::models::bedrock::BedrockModel;

/// The poe-agent roles can invoke only the `au.` profiles; this one must be denied. If the
/// Bedrock client fell back to an `AWS_BEARER_TOKEN_BEDROCK` API key or another profile, it
/// could succeed.
const DENIED_MODEL: &str = "global.anthropic.claude-sonnet-5-5";

#[tokio::test]
#[ignore = "calls Bedrock with the poe-agent AWS profile"]
async fn allowed_model_replies() {
    let config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let mut agent = Agent::builder()
        .model(bedrock::model(ModelChoice::Haiku, config, 16))
        .printer(false)
        .build()
        .unwrap();
    let result = agent.invoke("Reply with the word ok.").await.unwrap();
    assert!(result.to_string().to_lowercase().contains("ok"), "{result}");
}

#[tokio::test]
#[ignore = "calls Bedrock with the poe-agent AWS profile"]
async fn other_models_are_denied_through_the_poe_agent_role() {
    let config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let model = BedrockModel::builder()
        .model_id(DENIED_MODEL)
        .max_tokens(16)
        .sdk_config(config)
        .build();
    let mut agent = Agent::builder()
        .model(model)
        .printer(false)
        .build()
        .unwrap();
    let error = agent.invoke("Reply with the word ok.").await.unwrap_err();
    let message = format!("{error:?}");
    assert!(message.contains("AccessDenied"), "{message}");
}
