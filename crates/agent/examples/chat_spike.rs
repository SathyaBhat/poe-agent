//! P0.3 spike: a console chat with the poe-agent Strands agent on Bedrock.
//!
//! ```text
//! cargo run -p agent --example chat_spike -- [--model sonnet|haiku] [--demo | prompt]
//! ```
//!
//! With a prompt it sends one message and exits; `--demo` sends a resistance question that needs
//! the tool; without one it reads messages from stdin until
//! an empty line or EOF. Credentials come from the `poe-agent` AWS profile only. Token metrics are
//! logged with `tracing` after each reply; set `RUST_LOG` to change the level.

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "a console app")]

use std::io::{BufRead, Write};

use agent::bedrock::{self, ModelChoice};
use agent::{AgentEvent, ChatAgent, StrandsAgent};
use tracing_subscriber::EnvFilter;

const SYSTEM_PROMPT: &str = "You are a Path of Exile 2 assistant. Be brief. When resistances come \
up, call check_resistance for each element instead of doing the arithmetic yourself.";

const DEFAULT_PROMPT: &str = "My gear gives 130% fire, 118% cold and 75% lightning resistance. \
Which are capped in endgame, and how much more do I need?";

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,aws=warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    if let Err(error) = run().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let mut choice = ModelChoice::Sonnet;
    if args.peek().map(String::as_str) == Some("--model") {
        args.next();
        choice = args.next().ok_or("--model needs a value")?.parse()?;
    }
    let mut prompt: Vec<String> = args.collect();
    if prompt == ["--demo"] {
        prompt = vec![DEFAULT_PROMPT.to_owned()];
    }

    let sdk_config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let model = bedrock::model(choice, sdk_config, 2048);
    tracing::info!(
        model = choice.model_id(),
        profile = bedrock::PROFILE,
        region = bedrock::REGION,
        "starting"
    );
    let mut agent = StrandsAgent::new(model, SYSTEM_PROMPT, None, None)?;

    if prompt.is_empty() {
        println!("Chat with the agent. An empty line exits.");
        let stdin = std::io::stdin();
        loop {
            print!("> ");
            std::io::stdout().flush()?;
            let mut line = String::new();
            if stdin.lock().read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            turn(&mut agent, line.trim()).await?;
        }
    } else {
        let prompt = prompt.join(" ");
        println!("> {prompt}");
        turn(&mut agent, &prompt).await?;
    }
    agent.shutdown().await?;
    Ok(())
}

async fn turn(agent: &mut dyn ChatAgent, message: &str) -> Result<(), Box<dyn std::error::Error>> {
    let reply = agent
        .send(message, &mut |event| match event {
            AgentEvent::TextDelta(text) => {
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
            AgentEvent::ToolCall { name, input, .. } => println!("\n[tool call] {name} {input}"),
            AgentEvent::ToolResult { name, ok, .. } => {
                println!("[tool {}] {name}", if ok { "ok" } else { "error" });
            }
        })
        .await?;
    println!();
    let usage = reply.usage;
    tracing::info!(
        input_tokens = usage.input,
        output_tokens = usage.output,
        total_tokens = usage.total,
        cache_read_tokens = usage.cache_read,
        cache_write_tokens = usage.cache_write,
        model_calls = reply.model_calls,
        tool_calls = reply.tool_calls,
        stop_reason = %reply.stop_reason,
        duration_ms = reply.duration_ms,
        "reply metrics"
    );
    Ok(())
}
