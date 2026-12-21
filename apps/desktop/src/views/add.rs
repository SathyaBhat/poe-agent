//! The page that adds a build: paste a Path of Building code, paste a pobb.in link, or choose a
//! PoE2 Build Planner `.build` file. The page checks the build before it is added. It also
//! updates a PoB build with a newer code, in place of removing it and adding it again.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use tokio::runtime::Handle;

use crate::data::characters::{BuildEntry, Source};
use crate::net;
use crate::theme::{Palette, palette};
use crate::ui::{icon, kicker, page_header, panel};

/// The largest `.build` file read. Real ones are a few kilobytes.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

pub enum AddEvent {
    /// A checked build and the character name to put it under.
    Add { name: String, build: BuildEntry },
    /// A checked PoB build to replace the build the page was opened to update.
    Replace { build: BuildEntry },
}

enum Status {
    Idle,
    Working(&'static str),
    Failed(String),
}

pub struct AddView {
    runtime: Handle,
    /// A PoB code or a pobb.in link.
    code: Entity<TextareaState>,
    name: Entity<InputState>,
    status: Status,
    /// The character a build is being added to, when the page was opened from one.
    character: Option<String>,
    /// The build being updated, when the page was opened to update one. The page then takes
    /// only a PoB code or link.
    replacing: Option<String>,
    /// Bumped on every attempt, so a slow reply to an old one is ignored.
    attempt: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AddEvent> for AddView {}

impl AddView {
    pub fn new(runtime: Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let code = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder("Paste a Path of Building code or a pobb.in link")
        });
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Leave empty to use the build's class")
        });
        let subscription = cx.subscribe_in(&name, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add_pasted(window, cx);
            }
        });
        Self {
            runtime,
            code,
            name,
            status: Status::Idle,
            character: None,
            replacing: None,
            attempt: 0,
            _subscriptions: vec![subscription],
        }
    }

    /// Clears the page. `character` is filled into the name box, so a build added from a
    /// character's page goes under it.
    pub fn reset(&mut self, character: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.status = Status::Idle;
        self.attempt += 1;
        self.code
            .update(cx, |input, cx| input.set_value("", window, cx));
        let name = character.unwrap_or_default().to_owned();
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.character = character.map(str::to_owned);
        self.replacing = None;
        cx.notify();
    }

    /// Clears the page to update `build` with a newer PoB code.
    pub fn reset_for_update(
        &mut self,
        character: &str,
        build: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset(Some(character), window, cx);
        self.replacing = Some(build.to_owned());
        self.code.update(cx, |input, cx| input.focus(window, cx));
    }

    fn busy(&self) -> bool {
        matches!(self.status, Status::Working(_))
    }

    fn fail(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Status::Failed(message.into());
        cx.notify();
    }

    fn typed_name(&self, cx: &App) -> Option<String> {
        let name = self.name.read(cx).value().trim().to_owned();
        (!name.is_empty()).then_some(name)
    }

    /// Adds what is in the paste box: a pobb.in link or a PoB code.
    fn add_pasted(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let text = self.code.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return self.fail("Paste a Path of Building code or a pobb.in link first.", cx);
        }
        let name = self.typed_name(cx);
        self.attempt += 1;
        let attempt = self.attempt;
        if text.starts_with("http://") || text.starts_with("https://") {
            self.status = Status::Working("Fetching the build from pobb.in…");
            cx.notify();
            let runtime = self.runtime.clone();
            cx.spawn(async move |this, cx| {
                let result = net::fetch_pobb(&runtime, &text).await;
                let _ = this.update(cx, |this, cx| {
                    if this.attempt != attempt {
                        return;
                    }
                    match result {
                        Ok(code) => this.finish(Source::Pob { code }, name, cx),
                        Err(error) => this.fail(error, cx),
                    }
                });
            })
            .detach();
        } else {
            // Share codes are one long line; a copy can add line breaks or spaces.
            let code: String = text.split_whitespace().collect();
            self.finish(Source::Pob { code }, name, cx);
        }
    }

    /// Opens the file picker for a `.build` file.
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a build file".into()),
        });
        let name = self.typed_name(cx);
        self.attempt += 1;
        let attempt = self.attempt;
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.attempt != attempt {
                    return;
                }
                match read_build_file(&path) {
                    Ok(json) => this.finish(Source::BuildFile { json }, name, cx),
                    Err(error) => this.fail(error, cx),
                }
            });
        })
        .detach();
    }

    /// Checks the build, then hands it to the shell.
    fn finish(&mut self, source: Source, name: Option<String>, cx: &mut Context<Self>) {
        match BuildEntry::from_source(source) {
            Ok(build) if self.replacing.is_some() => {
                if build.is_plan() {
                    return self.fail("Paste a Path of Building code or a pobb.in link.", cx);
                }
                self.status = Status::Idle;
                cx.notify();
                cx.emit(AddEvent::Replace { build });
            }
            Ok(build) => {
                let name = name.unwrap_or_else(|| build.default_character_name());
                self.status = Status::Idle;
                cx.notify();
                cx.emit(AddEvent::Add { name, build });
            }
            Err(error) => self.fail(format!("Couldn't read that build. {error}"), cx),
        }
    }
}

/// Reads a `.build` file, refusing other kinds of file and very large ones.
fn read_build_file(path: &PathBuf) -> Result<String, String> {
    let is_build = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("build"));
    if !is_build {
        return Err("Choose a file that ends in .build.".into());
    }
    let size = std::fs::metadata(path)
        .map_err(|_| "Couldn't open that file.".to_owned())?
        .len();
    if size > MAX_FILE_BYTES {
        return Err("That file is too large to be a build file.".into());
    }
    std::fs::read_to_string(path).map_err(|_| "Couldn't read that file as text.".to_owned())
}

impl Render for AddView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let busy = self.busy();
        let status: Option<Div> = match &self.status {
            Status::Idle => None,
            Status::Working(text) => Some(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(p.muted)
                    .child(icon(IconName::LoaderCircle, p.muted))
                    .child(*text),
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

        if let Some(build) = &self.replacing {
            return v_flex()
                .size_full()
                .child(page_header(
                    format!("Update {build}"),
                    "Paste a newer code for this build. It replaces the current one, and the \
                     character's other builds stay as they are."
                        .to_owned(),
                    None,
                    &p,
                ))
                .child(
                    div().flex_1().min_h_0().child(
                        v_flex().size_full().overflow_y_scrollbar().child(
                            v_flex()
                                .w_full()
                                .max_w(px(760.))
                                .px_8()
                                .py_6()
                                .gap_6()
                                .child(self.paste_section(&p, busy, cx))
                                .children(status),
                        ),
                    ),
                )
                .into_any_element();
        }

        v_flex()
            .size_full()
            .child(page_header(
                match &self.character {
                    Some(name) => format!("Add a build to {name}"),
                    None => "Add a build".to_owned(),
                },
                match &self.character {
                    Some(_) => "Import your gear from Path of Building, or a guide's build file, \
                                to compare against what is already here."
                        .to_owned(),
                    None => "Import a build from Path of Building or from a guide's build file."
                        .to_owned(),
                },
                None,
                &p,
            ))
            .child(
                div().flex_1().min_h_0().child(
                    v_flex().size_full().overflow_y_scrollbar().child(
                        v_flex()
                            .w_full()
                            .max_w(px(760.))
                            .px_8()
                            .py_6()
                            .gap_6()
                            .child(self.paste_section(&p, busy, cx))
                            .child(self.file_section(&p, busy, cx))
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(kicker("Character name", p.faint))
                                    .child(Input::new(&self.name))
                                    .child(div().text_size(px(13.)).text_color(p.faint).child(
                                        "Builds with the same name are grouped under one \
                                             character.",
                                    )),
                            )
                            .children(status),
                    ),
                ),
            )
            .into_any_element()
    }
}

impl AddView {
    fn paste_section(&self, p: &Palette, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap_3()
            .child(kicker("Path of Building", p.faint))
            .child(
                panel(p)
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_sm().text_color(p.muted).child(
                        "Imports your gear, so the app can flag weak items and suggest \
                                 affixes. In Path of Building choose Import/Export Build, then \
                                 Generate and copy the code, or share a pobb.in link.",
                    ))
                    .child(Textarea::new(&self.code))
                    .child(
                        h_flex().child(
                            Button::new("add-pasted")
                                .primary()
                                .icon(if self.replacing.is_some() {
                                    IconName::RefreshCw
                                } else {
                                    IconName::Plus
                                })
                                .label(if self.replacing.is_some() {
                                    "Update build"
                                } else {
                                    "Add build"
                                })
                                .loading(busy)
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_pasted(window, cx);
                                })),
                        ),
                    ),
            )
    }

    fn file_section(&self, p: &Palette, busy: bool, cx: &mut Context<Self>) -> Div {
        v_flex().gap_3().child(kicker("Build file", p.faint)).child(
            panel(p)
                .p_5()
                .flex()
                .flex_col()
                .gap_4()
                .child(div().text_sm().text_color(p.muted).child(
                    "A Path of Exile 2 Build Planner file (.build) from a guide. It shows \
                         the guide's skills, supports and advice for each gear slot.",
                ))
                .child(
                    h_flex().child(
                        Button::new("choose-file")
                            .outline()
                            .icon(IconName::FolderOpen)
                            .label("Choose a .build file")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_file(cx))),
                    ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::read_build_file;

    #[test]
    fn only_small_build_files_are_read() {
        let dir = std::env::temp_dir().join(format!("poe-agent-add-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("guide.BUILD");
        std::fs::write(&good, "{\"name\": \"x\"}").unwrap();
        assert_eq!(read_build_file(&good).unwrap(), "{\"name\": \"x\"}");

        let wrong = dir.join("notes.txt");
        std::fs::write(&wrong, "x").unwrap();
        assert!(read_build_file(&wrong).unwrap_err().contains(".build"));
        assert!(read_build_file(&dir.join("missing.build")).is_err());

        let binary = dir.join("binary.build");
        std::fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        assert!(read_build_file(&binary).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
