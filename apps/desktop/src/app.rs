//! The window: a title bar, a sidebar with page navigation and the character switcher, and the
//! active page. First launch shows the welcome screen instead.

use agent::bedrock::ModelChoice;
use gpui_kit::assets::IconName;
use gpui_kit::component::TitleBar;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use tokio::runtime::Handle;

use crate::data::characters::{
    BuildEntry, Character, add_build, remove_build, replace_build, save_to,
};
use crate::net::{Server, ServerSlot};
use crate::settings::{self, Settings};
use crate::theme::{Palette, palette};
use crate::ui::{dot, icon, kicker};
use crate::views::add::{AddEvent, AddView};
use crate::views::build::{BuildEvent, BuildView};
use crate::views::changelog::{self, ChangelogView};
use crate::views::chat::ChatView;
use crate::views::connect::{ConnectEvent, ConnectView, Mode};
use crate::views::patches::{PatchesEvent, PatchesView};
use crate::worker::AgentHandle;

const SIDEBAR_WIDTH: f32 = 256.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Patches,
    /// The selected character's selected build.
    Build,
    Add,
    Chat,
    Settings,
    Changelog,
}

pub struct Shell {
    page: Page,
    characters: Vec<Character>,
    selected: usize,
    build: usize,
    patches: Entity<PatchesView>,
    gear: Entity<BuildView>,
    add: Entity<AddView>,
    chat: Entity<ChatView>,
    connect: Entity<ConnectView>,
    changelog: Entity<ChangelogView>,
    /// A failed save, shown in the sidebar until the next one works.
    save_error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        agent: AgentHandle,
        model: ModelChoice,
        settings: Settings,
        server: Option<Server>,
        server_slot: ServerSlot,
        runtime: Handle,
        characters: Vec<Character>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connect =
            cx.new(|cx| ConnectView::new(settings, server.as_ref(), runtime.clone(), window, cx));
        let patches = cx.new(|cx| PatchesView::new(server, cx));
        let gear = cx.new(|_| BuildView::new());
        let add = cx.new(|cx| AddView::new(runtime.clone(), window, cx));
        let chat = cx.new(|cx| ChatView::new(agent, model, window, cx));
        let changelog = cx.new(ChangelogView::new);

        let subscriptions = vec![
            cx.subscribe_in(&gear, window, |this, _, event, window, cx| match event {
                BuildEvent::Ask(prompt) => this.ask(prompt, window, cx),
                BuildEvent::Remove => this.remove_selected(cx),
                BuildEvent::Add => this.open_add(true, window, cx),
                BuildEvent::Update => this.open_update(window, cx),
            }),
            cx.subscribe_in(&add, window, |this, _, event, _, cx| match event {
                AddEvent::Add { name, build } => this.add(name, build.clone(), cx),
                AddEvent::Replace { build } => this.replace_selected(build.clone(), cx),
            }),
            cx.subscribe(&patches, |this, _, event, cx| match event {
                PatchesEvent::OpenSettings => this.go(Page::Settings, cx),
            }),
            cx.subscribe(&connect, move |this, _, event, cx| match event {
                ConnectEvent::Connected(server) => {
                    server_slot.set(Some(server.clone()));
                    this.patches
                        .update(cx, |view, cx| view.set_server(Some(server.clone()), cx));
                    this.finish_welcome(cx);
                }
                ConnectEvent::Disconnected => {
                    server_slot.set(None);
                    this.patches
                        .update(cx, |view, cx| view.set_server(None, cx));
                    cx.notify();
                }
                ConnectEvent::Skipped => this.finish_welcome(cx),
            }),
        ];

        let page = if characters.is_empty() {
            Page::Patches
        } else {
            Page::Build
        };
        let mut this = Self {
            page,
            characters,
            selected: 0,
            build: 0,
            patches,
            gear,
            add,
            chat,
            connect,
            changelog,
            save_error: None,
            _subscriptions: subscriptions,
        };
        this.apply_selection(cx);
        this
    }

    fn welcoming(&self, cx: &App) -> bool {
        self.connect.read(cx).mode() == Mode::Welcome
    }

    fn finish_welcome(&mut self, cx: &mut Context<Self>) {
        if self.welcoming(cx) {
            self.connect
                .update(cx, |view, cx| view.set_mode(Mode::Settings, cx));
            self.page = Page::Patches;
        }
        cx.notify();
    }

    fn current_build(&self) -> Option<&BuildEntry> {
        self.characters
            .get(self.selected)
            .and_then(|c| c.builds.get(self.build))
    }

    /// The selected character's build to compare with `build`: the first one of the opposite
    /// kind, so a PoB export finds the guide and a guide finds the PoB export.
    fn partner_of(&self, build: Option<&BuildEntry>) -> Option<BuildEntry> {
        let build = build?;
        self.characters
            .get(self.selected)?
            .builds
            .iter()
            .find(|other| other.is_plan() != build.is_plan())
            .cloned()
    }

    /// Pushes the selected character and build to every page that depends on them.
    fn apply_selection(&mut self, cx: &mut Context<Self>) {
        let build = self.current_build().cloned();
        let name = self.characters.get(self.selected).map(|c| c.name.clone());
        let context = self.characters.get(self.selected).map(Character::context);
        let watch = build
            .as_ref()
            .map(BuildEntry::watch_names)
            .unwrap_or_default();
        let partner = self.partner_of(build.as_ref());
        self.gear
            .update(cx, |view, cx| view.set_build(build, partner, cx));
        self.patches.update(cx, |view, cx| {
            view.set_watch(name.clone().unwrap_or_default(), watch, cx);
        });
        self.chat
            .update(cx, |view, cx| view.set_scope(name, context, cx));
        cx.notify();
    }

    fn pick_character(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.selected {
            self.selected = index;
            self.build = 0;
            self.apply_selection(cx);
        }
        self.go(Page::Build, cx);
    }

    fn pick_build(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.build {
            self.build = index;
            self.apply_selection(cx);
        }
        self.go(Page::Build, cx);
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    /// Opens the Add page. With `to_selected`, new builds go under the selected character.
    fn open_add(&mut self, to_selected: bool, window: &mut Window, cx: &mut Context<Self>) {
        let character = to_selected
            .then(|| self.characters.get(self.selected).map(|c| c.name.clone()))
            .flatten();
        self.add
            .update(cx, |view, cx| view.reset(character.as_deref(), window, cx));
        self.go(Page::Add, cx);
    }

    /// Opens the Add page to update the selected PoB build with a newer code.
    fn open_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(character) = self.characters.get(self.selected) else {
            return;
        };
        let Some(build) = character.builds.get(self.build) else {
            return;
        };
        let (character, build) = (character.name.clone(), build.name.clone());
        self.add.update(cx, |view, cx| {
            view.reset_for_update(&character, &build, window, cx);
        });
        self.go(Page::Add, cx);
    }

    /// Replaces the selected build with a newer export, shows it, and saves. The chat gets the
    /// new gear with its next message.
    fn replace_selected(&mut self, build: BuildEntry, cx: &mut Context<Self>) {
        if let Err(error) = replace_build(&mut self.characters, self.selected, self.build, build) {
            tracing::warn!(%error, "updating a build failed");
            return self.go(Page::Build, cx);
        }
        self.save(cx);
        self.apply_selection(cx);
        self.go(Page::Build, cx);
    }

    /// Adds a checked build, shows it, and saves.
    fn add(&mut self, name: &str, build: BuildEntry, cx: &mut Context<Self>) {
        let (character, build) = add_build(&mut self.characters, name, build);
        self.selected = character;
        self.build = build;
        self.save(cx);
        self.apply_selection(cx);
        self.go(Page::Build, cx);
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        remove_build(&mut self.characters, self.selected, self.build);
        self.selected = self.selected.min(self.characters.len().saturating_sub(1));
        self.build = 0;
        self.save(cx);
        self.apply_selection(cx);
        self.go(
            if self.characters.is_empty() {
                Page::Patches
            } else {
                Page::Build
            },
            cx,
        );
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(path) = settings::characters_path() else {
            self.save_error = Some("This system has no config folder to save to.".into());
            return cx.notify();
        };
        self.save_error = save_to(&path, &self.characters).err();
        if let Some(error) = &self.save_error {
            tracing::warn!(%error, "saving characters failed");
        }
    }

    /// Opens the chat with a drafted question.
    fn ask(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Chat;
        self.chat
            .update(cx, |chat, cx| chat.draft(prompt, window, cx));
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let body: AnyElement = if self.welcoming(cx) {
            div()
                .size_full()
                .bg(p.bg)
                .child(self.connect.clone())
                .into_any_element()
        } else {
            let page: AnyElement = match self.page {
                Page::Patches => self.patches.clone().into_any_element(),
                Page::Build => self.gear.clone().into_any_element(),
                Page::Add => self.add.clone().into_any_element(),
                Page::Chat => self.chat.clone().into_any_element(),
                Page::Settings => self.connect.clone().into_any_element(),
                Page::Changelog => self.changelog.clone().into_any_element(),
            };
            h_flex()
                .size_full()
                .child(self.sidebar(&p, cx))
                .child(div().flex_1().min_w_0().h_full().bg(p.bg).child(page))
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(p.bg)
            .text_color(p.text)
            .text_size(px(15.))
            .child(TitleBar::new().child(div().text_sm().text_color(p.muted).child("PoE Agent")))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl Shell {
    fn sidebar(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let unseen = self.patches.read(cx).unseen_count();
        let host = self.connect.read(cx).connected_host().map(str::to_owned);

        let nav = v_flex()
            .gap_0p5()
            .child(self.nav_item(
                "nav-patches",
                IconName::Newspaper,
                "Patch notes",
                Page::Patches,
                (unseen > 0).then(|| (unseen.to_string(), p.accent.solid)),
                p,
                cx,
            ))
            .child(self.nav_item(
                "nav-chat",
                IconName::MessageSquare,
                "Chat",
                Page::Chat,
                None,
                p,
                cx,
            ));

        let mut characters = Vec::new();
        for (i, c) in self.characters.iter().enumerate() {
            characters.push(self.character_row(i, c, p, cx));
        }

        let status = match &host {
            Some(host) => (p.buff.solid, host.clone()),
            None => (p.faint, "Sample data".to_owned()),
        };

        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_5()
                    .pt_5()
                    .pb_4()
                    .child(
                        div()
                            .size_8()
                            .rounded_lg()
                            .bg(p.accent.solid)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Gem, p.on_accent)),
                    )
                    .child(
                        v_flex()
                            .child(div().font_weight(FontWeight::BOLD).child("PoE Agent"))
                            .child(
                                div()
                                    .id("version")
                                    .text_size(px(13.))
                                    .text_color(if self.page == Page::Changelog {
                                        p.accent.fg
                                    } else {
                                        p.faint
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(p.text))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("What's new").build(window, cx)
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.go(Page::Changelog, cx)),
                                    )
                                    .child(format!("Path of Exile 2 · v{}", changelog::VERSION)),
                            ),
                    ),
            )
            .child(div().px_3().child(nav))
            .child(
                h_flex()
                    .items_center()
                    .pl_5()
                    .pr_3()
                    .pt_6()
                    .pb_1()
                    .child(div().flex_1().child(kicker("Characters", p.faint)))
                    .child(
                        div()
                            .id("add-build")
                            .p_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if self.page == Page::Add {
                                p.active
                            } else {
                                transparent_black()
                            })
                            .hover(|s| s.bg(p.hover))
                            .tooltip(|window, cx| Tooltip::new("Add a build").build(window, cx))
                            .on_click(cx.listener(|this, _, window, cx| this.open_add(false, window, cx)))
                            .child(icon(IconName::Plus, p.muted)),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    v_flex().size_full().overflow_y_scrollbar().child(
                        v_flex().gap_0p5().px_3().pb_3().children(characters).children(
                            self.characters.is_empty().then(|| {
                                v_flex()
                                    .id("no-characters")
                                    .gap_2()
                                    .p_3()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_add(false, window, cx);
                                    }))
                                    .child(div().font_weight(FontWeight::MEDIUM).child("Add your first build"))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(p.faint)
                                            .child("Paste a Path of Building code, a pobb.in link or a build file."),
                                    )
                            }),
                        ),
                    ),
                ),
            )
            .children(self.save_error.clone().map(|error| {
                div()
                    .flex_none()
                    .mx_3()
                    .mb_2()
                    .p_2p5()
                    .rounded_lg()
                    .bg(p.nerf.bg)
                    .border_1()
                    .border_color(p.nerf.border)
                    .text_size(px(13.))
                    .text_color(p.nerf.fg)
                    .child(error)
            }))
            .child(
                div()
                    .flex_none()
                    .p_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(self.settings_item(status, p, cx)),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_item(
        &self,
        id: &'static str,
        name: IconName,
        label: &'static str,
        page: Page,
        badge: Option<(String, Hsla)>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.page == page;
        h_flex()
            .id(id)
            .gap_3()
            .items_center()
            .px_3()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .bg(if active {
                p.active
            } else {
                transparent_black()
            })
            .text_color(if active { p.text } else { p.muted })
            .hover(|s| {
                s.bg(if active { p.active } else { p.hover })
                    .text_color(p.text)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.go(page, cx)))
            .child(icon(name, if active { p.accent.fg } else { p.faint }))
            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(label))
            .children(badge.map(|(text, color)| {
                div()
                    .min_w(px(20.))
                    .px_1p5()
                    .py_px()
                    .rounded_full()
                    .bg(color)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.on_accent)
                    .text_center()
                    .child(text)
            }))
    }

    fn settings_item(
        &self,
        status: (Hsla, String),
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.page == Page::Settings;
        h_flex()
            .id("nav-settings")
            .gap_3()
            .items_center()
            .px_3()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .bg(if active {
                p.active
            } else {
                transparent_black()
            })
            .hover(|s| s.bg(if active { p.active } else { p.hover }))
            .on_click(cx.listener(|this, _, _, cx| this.go(Page::Settings, cx)))
            .child(icon(
                IconName::Settings,
                if active { p.accent.fg } else { p.faint },
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if active { p.text } else { p.muted })
                            .child("Settings"),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(dot(status.0))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.faint)
                                    .truncate()
                                    .child(status.1),
                            ),
                    ),
            )
    }

    fn character_row(
        &self,
        index: usize,
        character: &Character,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = index == self.selected;
        let active = selected && self.page == Page::Build;
        let build = if selected { self.build } else { 0 };
        let weak = character
            .builds
            .get(build)
            .map_or(0, BuildEntry::weak_count);
        let mut card = v_flex()
            .id(("character", index))
            .rounded_lg()
            .cursor_pointer()
            .bg(if active {
                p.active
            } else {
                transparent_black()
            })
            .hover(|s| s.bg(if active { p.active } else { p.hover }))
            .on_click(cx.listener(move |this, _, _, cx| this.pick_character(index, cx)))
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .size_8()
                            .flex_none()
                            .rounded_full()
                            .bg(if active { p.accent.solid } else { p.hover })
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::BOLD)
                            .text_color(if active { p.on_accent } else { p.muted })
                            .child(character.initial()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(character.name.clone()),
                                    )
                                    .children(character.guide_name().map(|guide| {
                                        div()
                                            .min_w_0()
                                            .text_color(p.muted)
                                            .truncate()
                                            .child(format!("({guide})"))
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.faint)
                                    .truncate()
                                    .child(character.summary_line()),
                            ),
                    )
                    .children((weak > 0).then(|| {
                        div()
                            .min_w(px(20.))
                            .px_1p5()
                            .py_px()
                            .rounded_full()
                            .bg(p.nerf.solid)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.on_accent)
                            .text_center()
                            .child(weak.to_string())
                    })),
            );

        if selected {
            let mut builds = Vec::new();
            for (i, build) in character.builds.iter().enumerate() {
                let selected = i == self.build;
                builds.push(
                    h_flex()
                        .id(("build", i))
                        .gap_2()
                        .items_center()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(if selected { p.text } else { p.muted })
                        .hover(|s| s.text_color(p.text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_build(i, cx);
                        }))
                        .child(dot(if selected {
                            p.accent.solid
                        } else {
                            p.border_strong
                        }))
                        .child(div().truncate().child(build.name.clone())),
                );
            }
            // Always last, so a character with one build can still take another.
            builds.push(
                h_flex()
                    .id(("add-to", index))
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(p.accent.fg)
                    .hover(|s| s.bg(p.hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_add(true, window, cx);
                    }))
                    .child(icon(IconName::Plus, p.accent.fg))
                    .child("Add a build"),
            );
            card = card.child(v_flex().pl_12().pr_3().pb_2().children(builds));
        }
        card
    }
}
