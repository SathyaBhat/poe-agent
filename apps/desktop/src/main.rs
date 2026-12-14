//! GPUI desktop app with chat and local sensors.
//!
//! P0.4 spike: a chat window on the poe-agent Strands agent, with the reply streamed and rendered
//! as Markdown.
//!
//! ```text
//! cargo run -p poe-agent-desktop -- [--model sonnet|haiku]
//! ```
//!
//! The agent runs on its own tokio runtime thread (see [`worker`]); the window talks to it over
//! channels, so a slow model call never blocks the UI thread.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chat;
mod worker;

use agent::bedrock::ModelChoice;
use gpui_kit::*;
use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,aws=warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let choice = match model_choice() {
        Ok(choice) => choice,
        Err(error) => {
            tracing::error!("{error}");
            std::process::exit(2);
        }
    };
    let agent = worker::spawn(choice);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            component::Theme::change(component::ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(820.), px(900.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("PoE Agent".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| chat::ChatView::new(agent, choice, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

fn model_choice() -> Result<ModelChoice, String> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (None, _) => Ok(ModelChoice::Sonnet),
        (Some("--model"), Some(value)) => value.parse(),
        _ => Err("usage: poe-agent-desktop [--model sonnet|haiku]".into()),
    }
}
