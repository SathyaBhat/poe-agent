//! The chat page: a transcript of Markdown messages over a multi-line composer, scoped to the
//! selected character.

use std::time::Instant;

use agent::AgentEvent;
use agent::bedrock::ModelChoice;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio::sync::mpsc;

use crate::theme::{Palette, palette};
use crate::ui::{chip, icon, page_header};
use crate::worker::{AgentHandle, Command, WorkerEvent};

/// Widest the transcript and composer get. Wide enough to use a maximised window, narrow enough
/// that prose lines stay readable.
const CHAT_WIDTH: f32 = 1120.;
/// Longest tool input shown in a tool note, in characters.
const TOOL_INPUT_LIMIT: usize = 80;

/// Prompts offered on an empty chat.
const QUICK_PROMPTS: [&str; 4] = [
    "Is this item better than mine?",
    "What if I swap my main skill's supports?",
    "Which slot should I upgrade first?",
    "How do the latest patch notes affect my build?",
];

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
    /// A tool's full output, shown when the note is expanded.
    detail: Option<Entity<TextViewState>>,
    expanded: bool,
}

pub struct ChatView {
    commands: mpsc::UnboundedSender<Command>,
    model: ModelChoice,
    input: Entity<TextareaState>,
    /// The character the chat is about, shown in the header.
    scope: Option<String>,
    /// The character's builds as text, and whether the agent has seen this version yet.
    context: Option<String>,
    context_sent: bool,
    messages: Vec<ChatMessage>,
    scroller: Entity<MessageScrollerState>,
    /// The assistant message being streamed, by index into `messages`.
    streaming: Option<usize>,
    /// Tool-call notes waiting for their result: tool use id, note index and note text.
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
            commands,
            mut events,
        } = agent;
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Ask a what-if, or paste an item to compare. Shift+Enter adds a line.")
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.send(window, cx);
            }
        });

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
            commands,
            model,
            input,
            scope: None,
            context: None,
            context_sent: false,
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

    /// Sets the character the chat is about. `context` describes its builds and goes to the agent
    /// with the next message whenever it changes.
    pub fn set_scope(
        &mut self,
        scope: Option<String>,
        context: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.scope = scope;
        if context != self.context {
            self.context = context;
            self.context_sent = false;
        }
        cx.notify();
    }

    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Puts text in the composer without sending it.
    pub fn draft(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.focus_input(window, cx);
    }

    /// Clears the transcript and starts a new conversation with the agent. The character's
    /// context goes again with the next message, since the agent no longer has it.
    fn new_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.commands.send(Command::NewConversation).is_err() {
            self.push(Role::Note, "**Error:** the agent thread has stopped.", cx);
            return;
        }
        self.messages.clear();
        self.scroller
            .update(cx, |scroller, cx| scroller.reset(0, cx));
        self.context_sent = false;
        self.streaming = None;
        self.pending_tools.clear();
        self.focus_input(window, cx);
        cx.notify();
    }

    /// Shows or hides a tool note's full output.
    fn toggle_detail(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        message.expanded = !message.expanded;
        self.scroller.update(cx, |scroller, cx| {
            scroller.remeasure_items(index..index + 1, cx);
        });
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.input.read(cx).value().trim().to_owned();
        self.send_text(prompt, window, cx);
    }

    fn send_text(&mut self, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || prompt.is_empty() {
            return;
        }
        let message = match self.context.as_deref().filter(|_| !self.context_sent) {
            Some(context) => with_context(context, &prompt),
            None => prompt.clone(),
        };
        if self.commands.send(Command::Prompt(message)).is_err() {
            self.push(Role::Note, "**Error:** the agent thread has stopped.", cx);
            return;
        }
        self.context_sent = true;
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
            WorkerEvent::Agent(AgentEvent::ToolCall { id, name, input }) => {
                // Text after a tool call starts a new assistant message.
                self.streaming = None;
                let note = format!("`{name}` {}", describe_input(&input));
                let index = self.push(Role::Note, &format!("{note} …"), cx);
                self.pending_tools.push((id, index, note));
            }
            WorkerEvent::Agent(AgentEvent::ToolResult {
                id,
                name,
                ok,
                output,
            }) => {
                let summary = agent::tools::summarize_result(&name, ok, &output);
                let detail = cx.new(|cx| {
                    TextViewState::markdown(&detail_markdown(&output), cx).selectable(true)
                });
                let index = match self.pending_tools.iter().position(|(i, ..)| *i == id) {
                    Some(at) => {
                        let (_, index, note) = self.pending_tools.remove(at);
                        self.messages[index].text.update(cx, |text, cx| {
                            text.set_text(&format!("{note} → {summary}"), cx);
                        });
                        index
                    }
                    None => self.push(Role::Note, &format!("`{name}` → {summary}"), cx),
                };
                self.messages[index].detail = Some(detail);
                self.scroller.update(cx, |scroller, cx| {
                    scroller.remeasure_items(index..index + 1, cx);
                });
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
        self.messages.push(ChatMessage {
            role,
            text,
            detail: None,
            expanded: false,
        });
        self.scroller
            .update(cx, |scroller, cx| scroller.append(1, cx));
        cx.notify();
        self.messages.len() - 1
    }
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let messages = self.messages.clone();
        let view = cx.entity().downgrade();
        let transcript = MessageScroller::new("transcript", self.scroller.clone(), {
            move |index, _window, cx| {
                render_message(index, &messages[index], view.clone(), &palette(), cx)
            }
        })
        // Rows carry their own spacing; the default 32 px gap spreads tool notes too far apart.
        .with_row_style(StyleRefinement::default().pb(px(0.)));

        let body: AnyElement = if self.messages.is_empty() {
            self.welcome(&p, cx).into_any_element()
        } else {
            div()
                .size_full()
                .child(
                    div()
                        .size_full()
                        .max_w(px(CHAT_WIDTH))
                        .mx_auto()
                        .px_4()
                        .child(transcript),
                )
                .into_any_element()
        };

        let model = match self.model {
            ModelChoice::Sonnet => "Sonnet 5.5",
            ModelChoice::Haiku => "Haiku 5.5",
        };
        let status = if self.busy { "Thinking…" } else { model };

        v_flex()
            .size_full()
            .child(self.header(&p, status, cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div().flex_none().px_6().pb_5().pt_2().child(
                    h_flex()
                        .max_w(px(CHAT_WIDTH))
                        .mx_auto()
                        .gap_3()
                        .items_end()
                        .p_2()
                        .rounded_xl()
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div().flex_1().child(
                                Textarea::new(&self.input).appearance(false).bordered(false),
                            ),
                        )
                        .child(
                            Button::new("send")
                                .primary()
                                .icon(IconName::Send)
                                .loading(self.busy)
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                        ),
                ),
            )
    }
}

impl ChatView {
    fn header(&self, p: &Palette, status: &str, cx: &mut Context<Self>) -> Div {
        let scope = self.scope.clone().map_or_else(
            || "No character selected".to_owned(),
            |s| format!("About {s}"),
        );
        let tone = if self.busy { p.accent } else { p.neutral };
        let actions = h_flex()
            .gap_3()
            .items_center()
            .child(chip(status.to_owned(), tone))
            .child(
                Button::new("new-chat")
                    .outline()
                    .small()
                    .icon(IconName::SquarePen)
                    .label("New chat")
                    .tooltip("Start a new conversation. The agent forgets this one.")
                    .disabled(self.busy || self.messages.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.new_conversation(window, cx);
                    })),
            );
        page_header("Chat", scope, Some(actions.into_any_element()), p)
    }

    fn welcome(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let prompts: Vec<_> = QUICK_PROMPTS
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let text = (*text).to_owned();
                h_flex()
                    .id(("quick", i))
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded_lg()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(icon(IconName::MessageSquare, p.accent.fg))
                    .child(div().flex_1().text_sm().child(text.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.draft(&text, window, cx);
                    }))
            })
            .collect();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_6()
            .p_8()
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("What do you want to know?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .child("Ask a what-if, or paste an item from the game to compare."),
                    ),
            )
            .child(v_flex().w(px(560.)).gap_2().children(prompts))
    }
}

fn render_message(
    index: usize,
    message: &ChatMessage,
    view: WeakEntity<ChatView>,
    p: &Palette,
    _cx: &App,
) -> AnyElement {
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
                        .bg(p.hover)
                        .child(body),
                ),
            )
            .into_any_element(),
        Role::Assistant => row.child(body).into_any_element(),
        Role::Note => {
            let row = row.py_0p5().text_xs().text_color(p.muted);
            let Some(detail) = &message.detail else {
                return row.child(body).into_any_element();
            };
            let chevron = if message.expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            };
            let toggle = div()
                .id(("tool-detail", index))
                .flex_none()
                .pt(px(2.))
                .cursor_pointer()
                .child(icon(chevron, p.muted).size_3p5())
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.toggle_detail(index, cx));
                });
            row.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_start()
                            .child(toggle)
                            .child(div().flex_1().min_w_0().child(body)),
                    )
                    .when(message.expanded, |this| {
                        this.child(
                            div()
                                .ml_5()
                                .max_h(px(360.))
                                .overflow_hidden()
                                .child(TextView::new(detail)),
                        )
                    }),
            )
            .into_any_element()
        }
    }
}

/// A tool's input for its note: the values alone when they are all plain, such as `Soulrend`
/// for `{"name":"Soulrend"}`, otherwise the JSON. Cut to [`TOOL_INPUT_LIMIT`] characters.
fn describe_input(input: &serde_json::Value) -> String {
    use serde_json::Value;
    let plain = input.as_object().and_then(|fields| {
        fields
            .values()
            .map(|value| match value {
                Value::String(text) => Some(text.clone()),
                Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .filter(|values| !values.is_empty())
            .map(|values| values.join(", "))
    });
    let text = plain.unwrap_or_else(|| input.to_string());
    let text = if text.chars().count() > TOOL_INPUT_LIMIT {
        let cut: String = text.chars().take(TOOL_INPUT_LIMIT - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        text
    };
    // Backticks would end the inline code span early.
    format!("`{}`", text.replace('`', "'"))
}

/// A tool's full output as Markdown: text as it is, JSON pretty-printed in a code block.
fn detail_markdown(output: &serde_json::Value) -> String {
    match output {
        serde_json::Value::String(text) => format!("```\n{text}\n```"),
        other => format!(
            "```json\n{}\n```",
            serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string())
        ),
    }
}

/// The message the agent gets when the character's builds are new to it: the builds first, then
/// what the user typed. The transcript shows only what the user typed.
fn with_context(context: &str, prompt: &str) -> String {
    format!(
        "<character>\nThis is the player's character as the app knows it. It replaces any \
         character described earlier.\n\n{context}</character>\n\n{prompt}"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{describe_input, with_context};

    #[test]
    fn plain_tool_inputs_show_their_values() {
        assert_eq!(describe_input(&json!({"name": "Soulrend"})), "`Soulrend`");
        assert_eq!(
            describe_input(&json!({"total": 120, "max_resistance": 76})),
            "`120, 76`"
        );
        assert_eq!(
            describe_input(&json!({"list": [1, 2]})),
            r#"`{"list":[1,2]}`"#
        );
        let long = describe_input(&json!({"name": "x".repeat(200)}));
        assert_eq!(long.chars().count(), super::TOOL_INPUT_LIMIT + 2);
    }

    #[test]
    fn context_goes_before_the_prompt() {
        let message = with_context("Character: Lich\n", "Is my weapon good?");
        assert!(message.starts_with("<character>\n"));
        assert!(message.contains("Character: Lich\n</character>"));
        assert!(message.ends_with("</character>\n\nIs my weapon good?"));
    }
}
