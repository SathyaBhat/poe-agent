//! The chat window: a transcript of Markdown messages over an input line.

use std::time::Instant;

use agent::AgentEvent;
use agent::bedrock::ModelChoice;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use tokio::sync::mpsc;

use crate::worker::{AgentHandle, WorkerEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    User,
    Assistant,
    /// Tool calls, metrics and errors.
    Note,
}

#[derive(Clone)]
struct ChatMessage {
    role: Role,
    text: Entity<TextViewState>,
}

pub struct ChatView {
    prompts: mpsc::UnboundedSender<String>,
    model: ModelChoice,
    input: Entity<InputState>,
    messages: Vec<ChatMessage>,
    scroller: Entity<MessageScrollerState>,
    /// The assistant message being streamed, by index into `messages`.
    streaming: Option<usize>,
    /// Tool-call notes waiting for their result: tool name, note index and note text.
    pending_tools: Vec<(String, usize, String)>,
    busy: bool,
    sent_at: Option<Instant>,
    _subscriptions: Vec<Subscription>,
    _events: Task<()>,
}

impl ChatView {
    pub fn new(
        agent: AgentHandle,
        model: ModelChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let AgentHandle {
            prompts,
            mut events,
        } = agent;
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Ask about Path of Exile 2. Enter sends.")
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.send(window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));

        // Events arrive from the agent thread; applying them on the UI thread keeps every
        // entity update here.
        let events_task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| this.on_worker_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        Self {
            prompts,
            model,
            input,
            messages: Vec::new(),
            scroller: cx.new(|cx| MessageScrollerState::new(0, cx)),
            streaming: None,
            pending_tools: Vec::new(),
            busy: false,
            sent_at: None,
            _subscriptions: vec![subscription],
            _events: events_task,
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = self.input.read(cx).value().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        if self.prompts.send(prompt.clone()).is_err() {
            self.push(Role::Note, "**Error:** the agent thread has stopped.", cx);
            return;
        }
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.push(Role::User, &prompt, cx);
        self.busy = true;
        self.sent_at = Some(Instant::now());
        self.streaming = None;
        cx.notify();
    }

    fn on_worker_event(&mut self, event: WorkerEvent, cx: &mut Context<Self>) {
        match event {
            WorkerEvent::Agent(AgentEvent::TextDelta(delta)) => {
                let index = match self.streaming {
                    Some(index) => index,
                    None => {
                        let index = self.push(Role::Assistant, "", cx);
                        self.streaming = Some(index);
                        index
                    }
                };
                self.messages[index]
                    .text
                    .update(cx, |text, cx| text.push_str(&delta, cx));
                self.scroller.update(cx, |scroller, cx| {
                    scroller.remeasure_items(index..index + 1, cx);
                });
            }
            WorkerEvent::Agent(AgentEvent::ToolCall { name, input }) => {
                // Text after a tool call starts a new assistant message.
                self.streaming = None;
                let note = format!("Tool `{name}` `{input}`");
                let index = self.push(Role::Note, &format!("{note} …"), cx);
                self.pending_tools.push((name, index, note));
            }
            WorkerEvent::Agent(AgentEvent::ToolResult { name, ok }) => {
                let status = if ok { "ok" } else { "**error**" };
                match self.pending_tools.iter().position(|(n, ..)| *n == name) {
                    Some(at) => {
                        let (_, index, note) = self.pending_tools.remove(at);
                        self.messages[index].text.update(cx, |text, cx| {
                            text.set_text(&format!("{note}: {status}"), cx);
                        });
                        self.scroller.update(cx, |scroller, cx| {
                            scroller.remeasure_items(index..index + 1, cx);
                        });
                    }
                    None => {
                        self.push(Role::Note, &format!("Tool `{name}`: {status}"), cx);
                    }
                }
            }
            WorkerEvent::Done(reply) => {
                let usage = reply.usage;
                let first = self.sent_at.take().map(|at| at.elapsed().as_millis());
                tracing::debug!(?first, "reply done");
                self.push(
                    Role::Note,
                    &format!(
                        "{} model calls, {} tool calls, {} in / {} out tokens, cache read {} / \
                         write {}, {:.1} s",
                        reply.model_calls,
                        reply.tool_calls,
                        usage.input,
                        usage.output,
                        usage.cache_read,
                        usage.cache_write,
                        reply.duration_ms as f64 / 1000.0,
                    ),
                    cx,
                );
                self.finish(cx);
            }
            WorkerEvent::Failed(error) => {
                self.push(Role::Note, &format!("**Error:** {error}"), cx);
                self.finish(cx);
            }
        }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.busy = false;
        self.streaming = None;
        self.pending_tools.clear();
        cx.notify();
    }

    /// Appends a message and returns its index.
    fn push(&mut self, role: Role, markdown: &str, cx: &mut Context<Self>) -> usize {
        let text = cx.new(|cx| TextViewState::markdown(markdown, cx).selectable(true));
        self.messages.push(ChatMessage { role, text });
        self.scroller
            .update(cx, |scroller, cx| scroller.append(1, cx));
        cx.notify();
        self.messages.len() - 1
    }
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let messages = self.messages.clone();
        let transcript = MessageScroller::new("transcript", self.scroller.clone(), {
            move |index, _window, cx| render_message(&messages[index], cx)
        })
        // Rows carry their own spacing; the default 32 px gap spreads tool notes too far apart.
        .with_row_style(StyleRefinement::default().pb(px(0.)));

        let status = if self.busy {
            "Thinking…"
        } else {
            match self.model {
                ModelChoice::Sonnet => "Sonnet 5.5",
                ModelChoice::Haiku => "Haiku 5.5",
            }
        };

        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(div().flex_1().min_h_0().child(transcript))
            .child(
                h_flex()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(div().flex_1().child(Input::new(&self.input)))
                    .child(
                        Button::new("send")
                            .primary()
                            .label("Send")
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(status),
            )
    }
}

fn render_message(message: &ChatMessage, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let body = TextView::new(&message.text).stream_fade(message.role == Role::Assistant);
    let row = div().w_full().px_1().py_2();
    match message.role {
        Role::User => row
            .child(
                h_flex().justify_end().child(
                    div()
                        .max_w(relative(0.8))
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(theme.secondary)
                        .child(body),
                ),
            )
            .into_any_element(),
        Role::Assistant => row.child(body).into_any_element(),
        Role::Note => row
            .py_0p5()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(body)
            .into_any_element(),
    }
}
