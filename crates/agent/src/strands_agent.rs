use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use futures::StreamExt;
use poe_sources::wiki::WikiClient;
use strands::types::ToolResultStatus;
use strands::{Agent, AgentResult, AgentStreamEvent};
use strands::{ModelSource, ToolSource};

use crate::tools::Wiki;

use crate::{AgentError, AgentEvent, ChatAgent, Reply, TokenUsage};

/// [`ChatAgent`] on a Strands agent.
pub struct StrandsAgent {
    agent: Agent,
}

impl StrandsAgent {
    /// Builds an agent on `model` with the poe-agent tools and `system_prompt`. With `wiki`, the
    /// agent can look up gems, items and mechanics.
    pub fn new(
        model: impl Into<ModelSource>,
        system_prompt: &str,
        wiki: Option<WikiClient>,
    ) -> Result<Self, AgentError> {
        let mut tools: Vec<ToolSource> = vec![crate::tools::CheckResistance.into()];
        if let Some(client) = wiki {
            tools.extend(Arc::new(Wiki::new(client)).tools());
        }
        let agent = Agent::builder()
            .model(model)
            .system_prompt(system_prompt)
            .tools(tools)
            .printer(false)
            .build()?;
        Ok(Self { agent })
    }
}

#[async_trait]
impl ChatAgent for StrandsAgent {
    async fn send(
        &mut self,
        message: &str,
        on_event: &mut (dyn FnMut(AgentEvent) + Send),
    ) -> Result<Reply, AgentError> {
        let started = Instant::now();
        let mut tool_calls = 0;
        // Tool names by tool use id, to name each result.
        let mut pending: HashMap<String, String> = HashMap::new();
        let mut result = None;

        let mut stream = self.agent.stream(message);
        while let Some(event) = stream.next().await {
            match event? {
                AgentStreamEvent::ModelStreamUpdate(update) => {
                    if let Some(text) = update.text_delta() {
                        on_event(AgentEvent::TextDelta(text.to_owned()));
                    }
                }
                AgentStreamEvent::BeforeToolCall(call) => {
                    tool_calls += 1;
                    let tool_use = call.tool_use;
                    pending.insert(tool_use.tool_use_id, tool_use.name.clone());
                    on_event(AgentEvent::ToolCall {
                        name: tool_use.name,
                        input: tool_use.input,
                    });
                }
                AgentStreamEvent::ToolResult(done) => {
                    let name = pending.remove(&done.result.tool_use_id).unwrap_or_default();
                    on_event(AgentEvent::ToolResult {
                        name,
                        ok: done.result.status == ToolResultStatus::Success,
                    });
                }
                AgentStreamEvent::AgentResult(done) => result = Some(done),
                _ => {}
            }
        }
        let result = result.ok_or(AgentError::NoResult)?;
        Ok(reply(&result, tool_calls, started.elapsed().as_millis()))
    }

    async fn shutdown(&mut self) -> Result<(), AgentError> {
        Ok(self.agent.shutdown().await?)
    }
}

fn reply(result: &AgentResult, tool_calls: usize, duration_ms: u128) -> Reply {
    let invocation = result.metrics().and_then(|m| m.latest_agent_invocation());
    Reply {
        text: result.to_string(),
        stop_reason: result.stop_reason().to_string(),
        model_calls: invocation.map_or(0, |invocation| invocation.cycles.len()),
        tool_calls,
        usage: usage_of(result),
        duration_ms: u64::try_from(duration_ms).unwrap_or(u64::MAX),
    }
}

/// Token usage of the invocation that produced `result`.
pub(crate) fn usage_of(result: &AgentResult) -> TokenUsage {
    result
        .metrics()
        .and_then(|m| m.latest_agent_invocation())
        .map(|invocation| {
            let usage = &invocation.usage;
            TokenUsage {
                input: usage.input_tokens,
                output: usage.output_tokens,
                total: usage.total_tokens,
                cache_read: usage.cache_read_input_tokens.unwrap_or(0),
                cache_write: usage.cache_write_input_tokens.unwrap_or(0),
            }
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use strands::models::streaming::Usage;
    use strands::testing::{MockModel, MockTurn};
    use strands::types::ToolUseBlock;

    use super::*;

    #[tokio::test]
    async fn streams_text_and_tool_calls_and_sums_usage() {
        let model = MockModel::from_turns([
            MockTurn::content([ToolUseBlock::new(
                "check_resistance",
                "call-1",
                json!({"total": 120}),
            )])
            .with_usage(Usage::new(100, 20, 120)),
            MockTurn::text("Fire is 15 short of the cap.").with_usage(Usage::new(150, 10, 160)),
        ]);
        let mut agent = StrandsAgent::new(model.clone(), "test", None).unwrap();

        let mut events = Vec::new();
        let reply = agent
            .send("Is 120% fire capped?", &mut |event| events.push(event))
            .await
            .unwrap();

        assert_eq!(
            events,
            [
                AgentEvent::ToolCall {
                    name: "check_resistance".into(),
                    input: json!({"total": 120}),
                },
                AgentEvent::ToolResult {
                    name: "check_resistance".into(),
                    ok: true,
                },
                AgentEvent::TextDelta("Fire is 15 short of the cap.".into()),
            ]
        );
        assert_eq!(reply.text, "Fire is 15 short of the cap.");
        assert_eq!(reply.tool_calls, 1);
        assert_eq!(reply.model_calls, 2);
        assert_eq!(reply.usage.input, 250);
        assert_eq!(reply.usage.output, 30);
        assert_eq!(reply.usage.total, 280);

        // The model saw the tool's computed result, not its own arithmetic.
        let requests = model.requests();
        let tool_result = serde_json::to_string(&requests[1].messages).unwrap();
        assert!(tool_result.contains(r#""shortfall":15"#), "{tool_result}");
        agent.shutdown().await.unwrap();
    }
}
