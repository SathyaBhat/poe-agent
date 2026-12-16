//! The server connection form. It is the first-launch welcome screen and also the Settings page.
//!
//! Connecting checks the address and token against the server, then saves the address to the
//! settings file and the token to the system credential store.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio::runtime::Handle;

use crate::net::Server;
use crate::settings::{self, Settings};
use crate::theme::{Palette, palette};
use crate::ui::{icon, icon_tile, kicker, page_header, panel};

pub enum ConnectEvent {
    Connected(Server),
    Disconnected,
    /// The user chose to look around with sample data first.
    Skipped,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Welcome,
    Settings,
}

enum Status {
    Idle,
    Testing,
    Failed(String),
}

struct Connection {
    host: String,
    version: Option<String>,
}

pub struct ConnectView {
    mode: Mode,
    settings: Settings,
    saved_token: Option<String>,
    runtime: Handle,
    url: Entity<InputState>,
    token: Entity<InputState>,
    status: Status,
    connection: Option<Connection>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConnectEvent> for ConnectView {}

impl ConnectView {
    pub fn new(
        settings: Settings,
        connected: Option<&Server>,
        runtime: Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://your-server.example/poe-agent")
        });
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste the access token")
        });
        if let Some(saved) = &settings.server_url {
            url.update(cx, |input, cx| input.set_value(saved.clone(), window, cx));
        }
        let mut subscriptions = Vec::new();
        for input in [&url, &token] {
            subscriptions.push(cx.subscribe_in(input, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.connect(cx);
                }
            }));
        }
        let mode = if settings.onboarded {
            Mode::Settings
        } else {
            Mode::Welcome
        };
        Self {
            mode,
            saved_token: settings::load_token(),
            runtime,
            url,
            token,
            status: Status::Idle,
            connection: connected.map(|s| Connection {
                host: s.host().to_owned(),
                version: None,
            }),
            settings,
            _subscriptions: subscriptions,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    pub fn connected_host(&self) -> Option<&str> {
        self.connection.as_ref().map(|c| c.host.as_str())
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Testing) {
            return;
        }
        let url = match settings::normalize_url(&self.url.read(cx).value()) {
            Ok(url) => url,
            Err(error) => return self.fail(error, cx),
        };
        let typed = self.token.read(cx).value().trim().to_owned();
        let token = if typed.is_empty() {
            self.saved_token.clone()
        } else {
            Some(typed)
        };
        let Some(token) = token else {
            return self.fail("Enter the access token.".into(), cx);
        };
        let server = match Server::new(&url, token.clone(), self.runtime.clone()) {
            Ok(server) => server,
            Err(error) => return self.fail(error, cx),
        };
        self.status = Status::Testing;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = server.check().await;
            let _ = this.update(cx, |this, cx| this.finish(result, server, url, token, cx));
        })
        .detach();
    }

    fn finish(
        &mut self,
        result: Result<String, String>,
        server: Server,
        url: String,
        token: String,
        cx: &mut Context<Self>,
    ) {
        let version = match result {
            Ok(version) => version,
            Err(error) => return self.fail(error, cx),
        };
        if let Err(error) = settings::save_token(&token) {
            return self.fail(error, cx);
        }
        let mut updated = self.settings.clone();
        updated.server_url = Some(url);
        updated.onboarded = true;
        if let Err(error) = updated.save() {
            return self.fail(error, cx);
        }
        self.settings = updated;
        self.saved_token = Some(token);
        self.connection = Some(Connection {
            host: server.host().to_owned(),
            version: Some(version),
        });
        self.status = Status::Idle;
        cx.notify();
        cx.emit(ConnectEvent::Connected(server));
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.status = Status::Failed(message);
        cx.notify();
    }

    fn disconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        settings::clear_token();
        self.saved_token = None;
        self.settings.server_url = None;
        if let Err(error) = self.settings.save() {
            tracing::warn!(%error, "saving settings failed");
        }
        self.connection = None;
        self.status = Status::Idle;
        self.url
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.token
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
        cx.emit(ConnectEvent::Disconnected);
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        self.settings.onboarded = true;
        if let Err(error) = self.settings.save() {
            tracing::warn!(%error, "saving settings failed");
        }
        cx.emit(ConnectEvent::Skipped);
    }
}

impl Render for ConnectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        match self.mode {
            Mode::Welcome => self.welcome(&p, cx).into_any_element(),
            Mode::Settings => self.settings_page(&p, cx).into_any_element(),
        }
    }
}

impl ConnectView {
    fn welcome(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .min_h_full()
                    .items_center()
                    .justify_center()
                    .py_10()
                    .child(
                        v_flex()
                            .w(px(480.))
                            .gap_6()
                            .child(
                                v_flex()
                                    .gap_3()
                                    .child(
                                        div()
                                            .size_12()
                                            .rounded_xl()
                                            .bg(p.accent.solid)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon(IconName::Gem, p.on_accent).size_6()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(30.))
                                            .font_weight(FontWeight::BOLD)
                                            .child("Welcome to PoE Agent"),
                                    )
                                    .child(
                                        div().text_color(p.muted).line_height(relative(1.5)).child(
                                            "Read patch notes, review your gear and ask what-if \
                                     questions. Connect to your PoE Agent server to get the \
                                     latest patch notes.",
                                        ),
                                    ),
                            )
                            .child(panel(p).p_6().child(self.form(p, cx)))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(self.connect_button(cx))
                                    .child(
                                        Button::new("skip")
                                            .ghost()
                                            .label("Skip, use sample data")
                                            .on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn settings_page(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let connected = self.connection.is_some();
        let status = match &self.connection {
            Some(c) => {
                let detail = c
                    .version
                    .as_ref()
                    .map_or(String::new(), |v| format!(" · server v{v}"));
                (p.buff, format!("Connected to {}{detail}", c.host))
            }
            None => (
                p.neutral,
                "Not connected. The app is showing sample data.".to_owned(),
            ),
        };
        let path = Settings::path().map_or_else(
            || "Unavailable".to_owned(),
            |path| path.display().to_string(),
        );
        v_flex()
            .size_full()
            .child(page_header(
                "Settings",
                "Connect to your server and manage where settings are stored.",
                None,
                p,
            ))
            .child(
                div().flex_1().min_h_0().child(
                    v_flex().size_full().overflow_y_scrollbar().child(
                        v_flex()
                            .w_full()
                            .max_w(px(680.))
                            .mx_auto()
                            .px_8()
                            .py_8()
                            .gap_8()
                            .child(
                                v_flex()
                                    .gap_3()
                                    .child(kicker("Patch notes server", p.faint))
                                    .child(
                                        panel(p)
                                            .p_6()
                                            .flex()
                                            .flex_col()
                                            .gap_5()
                                            .child(
                                                h_flex()
                                                    .gap_3()
                                                    .items_center()
                                                    .child(icon_tile(
                                                        if connected {
                                                            IconName::CircleCheck
                                                        } else {
                                                            IconName::Plug
                                                        },
                                                        status.0,
                                                    ))
                                                    .child(div().flex_1().child(status.1)),
                                            )
                                            .child(self.form(p, cx))
                                            .child(
                                                h_flex()
                                                    .gap_3()
                                                    .child(self.connect_button(cx))
                                                    .when(connected, |row| {
                                                        row.child(
                                                            Button::new("disconnect")
                                                                .outline()
                                                                .label("Disconnect")
                                                                .on_click(cx.listener(
                                                                    |this, _, window, cx| {
                                                                        this.disconnect(window, cx);
                                                                    },
                                                                )),
                                                        )
                                                    }),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_3()
                                    .child(kicker("Where things are stored", p.faint))
                                    .child(
                                        panel(p)
                                            .p_6()
                                            .flex()
                                            .flex_col()
                                            .gap_4()
                                            .child(info_row(
                                                "Access token",
                                                "The system credential store (Windows Credential \
                                                 Manager). It is never written to a file.",
                                                p,
                                            ))
                                            .child(info_row("Server address", &path, p)),
                                    ),
                            ),
                    ),
                ),
            )
    }

    fn form(&self, p: &Palette, _cx: &mut Context<Self>) -> Div {
        let has_saved = self.saved_token.is_some();
        let status: Option<Div> = match &self.status {
            Status::Idle => None,
            Status::Testing => Some(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(p.muted)
                    .child(icon(IconName::LoaderCircle, p.muted))
                    .child("Checking the server…"),
            ),
            Status::Failed(message) => Some(
                h_flex()
                    .gap_3()
                    .items_start()
                    .p_3()
                    .rounded_lg()
                    .bg(p.nerf.bg)
                    .border_1()
                    .border_color(p.nerf.border)
                    .child(
                        div()
                            .mt(px(2.))
                            .child(icon(IconName::TriangleAlert, p.nerf.fg)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(p.nerf.fg)
                            .child(message.clone()),
                    ),
            ),
        };
        v_flex()
            .gap_5()
            .child(field(
                "Server address",
                "Include any path, for example https://host.ts.net/poe-agent",
                Input::new(&self.url),
                p,
            ))
            .child(field(
                "Access token",
                if has_saved {
                    "A token is already saved. Leave this empty to keep using it."
                } else {
                    "Saved in the system credential store, not in a file."
                },
                Input::new(&self.token).mask_toggle(),
                p,
            ))
            .children(status)
    }

    fn connect_button(&self, cx: &mut Context<Self>) -> Button {
        let testing = matches!(self.status, Status::Testing);
        let label = match (self.connection.is_some(), testing) {
            (_, true) => "Checking…",
            (true, false) => "Save and reconnect",
            (false, false) => "Connect",
        };
        Button::new("connect")
            .primary()
            .label(label)
            .loading(testing)
            .disabled(testing)
            .on_click(cx.listener(|this, _, _, cx| this.connect(cx)))
    }
}

fn field(label: &str, hint: &str, input: impl IntoElement, p: &Palette) -> Div {
    v_flex()
        .gap_2()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(label.to_owned()),
        )
        .child(input)
        .child(
            div()
                .text_size(px(13.))
                .text_color(p.faint)
                .child(hint.to_owned()),
        )
}

fn info_row(label: &str, value: &str, p: &Palette) -> Div {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(label.to_owned()),
        )
        .child(div().text_sm().text_color(p.muted).child(value.to_owned()))
}
