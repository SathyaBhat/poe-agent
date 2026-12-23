//! Strands agents, prompts and tool definitions shared by desktop and server.
//!
//! Callers use the [`ChatAgent`] trait, so the Strands Rust SDK (a developer preview) stays
//! replaceable. [`StrandsAgent`] is the implementation on the `strands` crate.

pub mod bedrock;
#[cfg(windows)]
pub mod credential_process;
pub mod patch_extract;
pub mod patch_history;
pub mod patch_summary;
mod strands_agent;
pub mod tools;

use async_trait::async_trait;

pub use strands_agent::StrandsAgent;

/// Something that happened while a reply was produced, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// A piece of the reply text, as streamed by the model.
    TextDelta(String),
    /// The model asked to run a tool. `id` pairs the call with its [`AgentEvent::ToolResult`].
    ToolCall {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    /// A tool finished. `output` is what the model got back: the tool's JSON, or a string for a
    /// text result such as an error message.
    ToolResult {
        id: String,
        name: String,
        ok: bool,
        output: serde_json::Value,
    },
}

/// Token counts for one reply, summed over all model calls it took.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub total: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// A finished reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub text: String,
    pub stop_reason: String,
    /// Model calls in this reply: one, plus one per round of tool calls.
    pub model_calls: usize,
    pub tool_calls: usize,
    pub usage: TokenUsage,
    pub duration_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Strands(#[from] strands::Error),
    #[error("the agent stream ended without a result")]
    NoResult,
}

/// A conversational agent that keeps its own history between calls.
#[async_trait]
pub trait ChatAgent: Send {
    /// Sends a user message and streams the reply's events to `on_event`.
    async fn send(
        &mut self,
        message: &str,
        on_event: &mut (dyn FnMut(AgentEvent) + Send),
    ) -> Result<Reply, AgentError>;

    /// Forgets the conversation so far, so the next message starts a new one.
    fn reset(&mut self);

    /// Runs pending cleanup. Call once before dropping the agent.
    async fn shutdown(&mut self) -> Result<(), AgentError>;
}
