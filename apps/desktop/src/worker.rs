//! The agent's thread: a tokio runtime that owns the [`ChatAgent`] and answers one prompt at a
//! time.

use std::sync::Arc;

use agent::bedrock::{self, ModelChoice};
use agent::patch_history::{PatchHistory, PatchTools};
use agent::tools::Lookups;
use agent::{AgentEvent, ChatAgent, Reply, StrandsAgent};
use poe_sources::poe2db::Poe2DbClient;
use poe_sources::wiki::WikiClient;
use tokio::sync::mpsc;

/// The same prompt as the P0.3 console spike, plus what the desktop adds: the character context
/// and the wiki tool.
const SYSTEM_PROMPT: &str = "You are a Path of Exile 2 assistant. Be brief. Use Markdown. A \
message can start with a <character> block: that is the player's current gear, skills and \
guide, so answer questions about their items and gems from it instead of asking for them. Its \
resistances already include the penalty named in their label, so compare them with the cap as \
given. When an item or change affects resistances, give how much each element goes up or down, \
for example \"Lightning +22% (now 64%, 11 short of the cap)\", and leave out elements it \
doesn't change. Don't explain or convert between act and endgame penalties unless asked. For a \
resistance total before any penalty, call check_resistance for each element instead of doing \
the arithmetic yourself. Path of Exile 2 changes often and you may not know a gem, item or mechanic, so look up any name \
you aren't sure of before answering: lookup_wiki explains how a thing works, and lookup_poe2db \
gives exact numbers such as a gem's damage per level. Say when neither had anything. For \
anything about patches, such as what changed, when something was buffed or nerfed, or what the \
latest hotfix did, use list_patches and search_patch_notes and answer from the patch notes they \
return, naming the patch and its date, instead of from memory.";

const USER_AGENT: &str = concat!(
    "poe-agent-desktop/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/SathyaBhat/poe-agent)"
);

const MAX_TOKENS: u64 = 4096;

/// What the worker reports back to the window, in order.
#[derive(Debug)]
pub enum WorkerEvent {
    Agent(AgentEvent),
    Done(Reply),
    Failed(String),
}

/// What the window asks of the worker, handled in order.
#[derive(Debug)]
pub enum Command {
    /// Answer a message in the current conversation.
    Prompt(String),
    /// Forget the conversation; the next prompt starts a new one.
    NewConversation,
}

/// The window's handle on the worker.
pub struct AgentHandle {
    pub commands: mpsc::UnboundedSender<Command>,
    pub events: mpsc::UnboundedReceiver<WorkerEvent>,
}

/// Starts the worker thread. It exits when the window drops its [`AgentHandle`].
/// `patches` is where the patch-history tools read from.
pub fn spawn(choice: ModelChoice, patches: Arc<dyn PatchHistory>) -> AgentHandle {
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("agent".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = event_tx.send(WorkerEvent::Failed(format!("tokio runtime: {error}")));
                    return;
                }
            };
            runtime.block_on(run(choice, patches, command_rx, event_tx));
        })
        .expect("spawn the agent thread");
    AgentHandle {
        commands: command_tx,
        events: event_rx,
    }
}

async fn run(
    choice: ModelChoice,
    patches: Arc<dyn PatchHistory>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<WorkerEvent>,
) {
    let sdk_config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let model = bedrock::model(choice, sdk_config, MAX_TOKENS);
    tracing::info!(
        model = choice.model_id(),
        profile = bedrock::PROFILE,
        region = bedrock::REGION,
        "agent ready"
    );
    let lookups = lookups()
        .inspect_err(|error| tracing::warn!(%error, "lookups are off"))
        .ok();
    let mut agent = match StrandsAgent::new(
        model,
        SYSTEM_PROMPT,
        lookups,
        Some(PatchTools::new(patches)),
    ) {
        Ok(agent) => agent,
        Err(error) => {
            let _ = events.send(WorkerEvent::Failed(error.to_string()));
            return;
        }
    };

    while let Some(command) = commands.recv().await {
        let prompt = match command {
            Command::Prompt(prompt) => prompt,
            Command::NewConversation => {
                agent.reset();
                tracing::info!("new conversation");
                continue;
            }
        };
        let result = agent
            .send(&prompt, &mut |event| {
                let _ = events.send(WorkerEvent::Agent(event));
            })
            .await;
        let done = match result {
            Ok(reply) => {
                log_metrics(&reply);
                WorkerEvent::Done(reply)
            }
            Err(error) => {
                tracing::warn!(%error, "reply failed");
                WorkerEvent::Failed(error.to_string())
            }
        };
        if events.send(done).is_err() {
            break;
        }
    }
    if let Err(error) = agent.shutdown().await {
        tracing::warn!(%error, "agent shutdown");
    }
}

fn lookups() -> Result<Lookups, String> {
    let wiki = WikiClient::new(USER_AGENT).map_err(|e| e.to_string())?;
    let db = Poe2DbClient::new(USER_AGENT).map_err(|e| e.to_string())?;
    Ok(Lookups::new(wiki, db))
}

fn log_metrics(reply: &Reply) {
    let usage = reply.usage;
    tracing::info!(
        input_tokens = usage.input,
        output_tokens = usage.output,
        cache_read_tokens = usage.cache_read,
        cache_write_tokens = usage.cache_write,
        model_calls = reply.model_calls,
        tool_calls = reply.tool_calls,
        stop_reason = %reply.stop_reason,
        duration_ms = reply.duration_ms,
        "reply metrics"
    );
}
