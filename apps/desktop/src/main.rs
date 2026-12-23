//! GPUI desktop app: patch notes feed, gear review and chat.
//!
//! ```text
//! cargo run -p poe-agent-desktop -- [--model sonnet|haiku]
//! ```
//!
//! Patch notes come from a server set up on the welcome screen or the Settings page; until then
//! the app shows sample data. The agent runs on its own tokio runtime thread (see [`worker`]), and
//! server requests run on another (see [`net`]), so a slow call never blocks the UI thread.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod data;
mod net;
mod settings;
mod theme;
mod ui;
mod views;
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
    let runtime = net::start_runtime();
    let characters = settings::characters_path()
        .map(|path| data::characters::load_from(&path))
        .unwrap_or_default();
    let settings = settings::Settings::load();
    let server = settings
        .server_url
        .as_deref()
        .zip(settings::load_token())
        .and_then(|(url, token)| net::Server::new(url, token, runtime.clone()).ok());
    if server.is_none() {
        tracing::info!("no saved server; showing sample patch notes");
    }
    let server_slot = net::ServerSlot::default();
    server_slot.set(server.clone());
    let agent = worker::spawn(choice, std::sync::Arc::new(server_slot.clone()));

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let options = WindowOptions {
                // The shell draws its own title bar.
                titlebar: Some(component::TitleBar::title_bar_options()),
                app_owns_titlebar_drag: true,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1320.), px(840.)),
                    cx,
                ))),
                window_min_size: Some(size(px(980.), px(600.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    app::Shell::new(
                        agent,
                        choice,
                        settings,
                        server,
                        server_slot,
                        runtime,
                        characters,
                        window,
                        cx,
                    )
                })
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
