//! One Markdown surface: edit the active block with Kit, retain rendered surrounding blocks.
use crate::editor::Editor;
use crate::theme::{Theme, Typography};
use crate::ui;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::{
    Context, Entity, EventEmitter, FocusHandle, IntoElement, Render, Subscription,
    TestSupportExt as _, Window, div, prelude::*,
};
use std::ops::Range;

pub(super) enum DocumentEvent {
    OpenLink(String),
}

struct Block {
    id: u64,
    range: Range<usize>,
    heading: bool,
}

pub(super) struct MarkdownDocument {
    kind: super::document_view::DocumentKind,
    source: Entity<Editor>,
    context_title: Option<Entity<Editor>>,
    buffer: Entity<Editor>,
    text: String,
    blocks: Vec<Block>,
    active: Option<u64>,
    previewing: bool,
    next_id: u64,
    focus: FocusHandle,
    scroll: gpui_kit::ScrollHandle,
    watches: Vec<Subscription>,
    extensions: gpui_kit::base::text::MarkdownExtensions,
}

impl EventEmitter<DocumentEvent> for MarkdownDocument {}

impl MarkdownDocument {
    pub(super) fn new(
        kind: super::document_view::DocumentKind,
        source: Entity<Editor>,
        context_title: Option<Entity<Editor>>,
        extensions: gpui_kit::base::text::MarkdownExtensions,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = source.read(cx).text().to_owned();
        let buffer = cx.new(|cx| {
            let mut editor = Editor::prose("", cx);
            editor.auto_grow = true;
            // The active block keeps the rendered text's face and size, so editing in place
            // does not reflow the page.
            editor.ui_font = true;
            editor.context = "MarkdownField";
            editor
        });
        let mut this = Self {
            kind,
            source: source.clone(),
            context_title: context_title.clone(),
            buffer: buffer.clone(),
            text,
            blocks: Vec::new(),
            active: None,
            previewing: false,
            next_id: 0,
            focus: cx.focus_handle().tab_stop(true),
            scroll: Default::default(),
            watches: Vec::new(),
            extensions,
        };
        this.reparse();
        this.watches = vec![
            cx.observe(&source, |this, source, cx| {
                let text = source.read(cx).text();
                if text != this.text {
                    this.text = text.to_owned();
                    this.active = None;
                    this.reparse();
                    cx.notify();
                }
            }),
            cx.observe(&buffer, |this, _, cx| {
                this.sync_block(cx);
                // Wrapping can resize the active block without changing its source.
                cx.notify();
            }),
        ];
        if let Some(title) = context_title {
            this.watches
                .push(cx.observe(&title, |_, _, cx| cx.notify()));
        }
        this
    }

    fn reparse(&mut self) {
        // Ranges come from Kit's own CommonMark/GFM parser, never from splitting blank lines.
        let previous: std::collections::HashMap<_, _> = std::mem::take(&mut self.blocks)
            .into_iter()
            .map(|block| (block.range, block.id))
            .collect();
        self.blocks = parse_blocks(&self.text)
            .into_iter()
            .map(|mut block| {
                let id = previous.get(&block.range).copied().unwrap_or_else(|| {
                    self.next_id += 1;
                    self.next_id
                });
                block.id = id;
                block
            })
            .collect();
    }

    fn sync_block(&mut self, cx: &mut Context<Self>) {
        let Some(block) = self
            .blocks
            .iter_mut()
            .find(|block| Some(block.id) == self.active)
        else {
            return;
        };
        let next = self.buffer.read(cx).text().to_owned();
        if self.text[block.range.clone()] == next {
            return;
        }
        let range = block.range.clone();
        let delta = next.len() as isize - range.len() as isize;
        self.text.replace_range(range.clone(), &next);
        block.range.end = range.start + next.len();
        for block in self
            .blocks
            .iter_mut()
            .filter(|block| block.range.start >= range.end && Some(block.id) != self.active)
        {
            block.range = block.range.start.checked_add_signed(delta).unwrap()
                ..block.range.end.checked_add_signed(delta).unwrap();
        }
        self.source
            .update(cx, |source, cx| source.replace_range(range, &next, cx));
        cx.notify();
    }

    fn activate(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.previewing || self.active == Some(id) {
            return;
        }
        self.sync_block(cx);
        let Some(range) = self
            .blocks
            .iter()
            .find(|block| block.id == id)
            .map(|block| block.range.clone())
        else {
            return;
        };
        self.active = Some(id);
        self.buffer
            .update(cx, |editor, cx| editor.set_text(&self.text[range], cx));
        cx.focus_view(&self.buffer, window);
        cx.notify();
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_block(cx);
        self.active = None;
        self.reparse();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn previewing(&self) -> bool {
        self.previewing
    }

    pub(super) fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.previewing = !self.previewing;
        self.finish(window, cx);
    }
}

impl Render for MarkdownDocument {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let owner = cx.entity().downgrade();
        let kind = self.kind;
        let editing = self.active.is_some();
        let source = gpui_kit::SharedString::from(self.text.clone());
        let suppress_leading_heading = !editing
            && self.blocks.len() > 1
            && self
                .context_title
                .as_ref()
                .zip(self.blocks.first())
                .is_some_and(|(title, block)| {
                    is_repeated_title_heading(
                        &self.text[block.range.clone()],
                        title.read(cx).text(),
                    )
                });
        let mut first_visible = true;
        let mut body = div()
            .id(kind.body_id())
            .test_support()
            .debug_selector(move || kind.body_id().into())
            .flex()
            .flex_col()
            // Prose and its active editor share all available panel width.
            .w_full()
            .min_w_0()
            .gap(ui::space().sm);
        for (index, block) in self.blocks.iter().enumerate() {
            if index == 0 && suppress_leading_heading {
                continue;
            }
            let id = block.id;
            let text = self.text[block.range.clone()].to_owned();
            let active = self.active == Some(id);
            let first = first_visible;
            first_visible = false;
            let node = if active {
                // The block being edited sits where its rendered text was, with no frame.
                div()
                    .id("markdown-active-block")
                    .debug_selector(|| "markdown-active-block".into())
                    .min_w_0()
                    .min_h(typography.ui_size * 1.75)
                    .child(self.buffer.clone())
                    .into_any_element()
            } else {
                let link_owner = owner.clone();
                let source = source.clone();
                let markdown = ui::document_markdown(
                    ("markdown-block", id),
                    text.clone(),
                    &theme,
                    &typography,
                    cx,
                )
                .markdown_extensions(self.extensions.clone())
                .on_link_click(move |url, _, _, cx| {
                    cx.stop_propagation();
                    let _ = link_owner.update(cx, |_, cx| {
                        cx.emit(DocumentEvent::OpenLink(url.to_string()))
                    });
                });
                let element_id = if first {
                    gpui_kit::ElementId::from("markdown-first-block")
                } else {
                    ("markdown-block", id).into()
                };
                if self.previewing {
                    let node = div()
                        .id(element_id)
                        .debug_selector(move || {
                            if first {
                                "markdown-first-block".into()
                            } else {
                                format!("markdown-block-{id}")
                            }
                        })
                        .w_full()
                        .min_w_0()
                        .cursor_text()
                        .child(ui::document_body(&typography).child(markdown));
                    body = body.child(document_block(node, block.heading && !first));
                    continue;
                }
                let block = gpui_kit::base::Button::new(element_id)
                    .debug_selector(move || {
                        if first {
                            "markdown-first-block".into()
                        } else {
                            format!("markdown-block-{id}")
                        }
                    })
                    .accessibility_label(if text.trim().is_empty() {
                        crate::i18n::text("Add text")
                    } else {
                        text.clone()
                    })
                    .w_full()
                    .min_w_0()
                    .min_h(typography.ui_size * 1.5)
                    .cursor_text()
                    .justify_start()
                    .focus_visible(move |style| style.bg(theme.control_hover))
                    .child(ui::document_body(&typography).child(markdown))
                    .when(text.trim().is_empty(), |block| {
                        block.child(
                            div()
                                .text_color(theme.tertiary)
                                .child(crate::i18n::text("Add text")),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if gpui_kit::base::TextSelection::selected_text(window, cx).is_empty() {
                            this.activate(id, window, cx);
                        }
                    }));
                if editing {
                    // Keep rendered menus outside the active input's ancestry: Kit's
                    // ContextMenu trigger sees right-down before child bubble listeners.
                    div()
                        .id(("markdown-read", id))
                        .min_w_0()
                        .child(block)
                        .context_menu(move |menu, window, cx| {
                            ui::copy_menu(
                                menu,
                                gpui_kit::base::TextSelection::selected_text(window, cx),
                                source.clone(),
                            )
                        })
                        .into_any_element()
                } else {
                    block.into_any_element()
                }
            };
            body = body.child(document_block(node, block.heading && !first));
        }
        div()
            .id(kind.scroll_id())
            .test_support()
            .debug_selector(move || kind.scroll_id().into())
            .track_focus(&self.focus)
            .key_context("LiveMarkdown")
            .on_action(cx.listener(|this, _: &super::Dismiss, window, cx| {
                if this.active.is_some() {
                    this.finish(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .size_full()
            .min_h_0()
            .min_w_0()
            .relative()
            .child(
                div()
                    .id("markdown-document-scroll")
                    .size_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        // No inset of its own: the text starts on the same edge as the fields
                        // and labels above it; only the scrollbar side keeps room.
                        div()
                            .w_full()
                            .pr(ui::space().lg)
                            .py(ui::space().sm)
                            .child(body),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .debug_selector(move || format!("{}-preview-scrollbar", kind.prefix()))
                    .child(Scrollbar::vertical(&self.scroll).mode(ScrollbarMode::Always)),
            )
            .map(|document| {
                if editing {
                    document.into_any_element()
                } else {
                    document
                        .context_menu(move |menu, window, cx| {
                            ui::copy_menu(
                                menu,
                                gpui_kit::base::TextSelection::selected_text(window, cx),
                                source.clone(),
                            )
                        })
                        .into_any_element()
                }
            })
    }
}

fn has_reference_definitions(node: &markdown::mdast::Node) -> bool {
    matches!(
        node,
        markdown::mdast::Node::Definition(_) | markdown::mdast::Node::FootnoteDefinition(_)
    ) || node
        .children()
        .is_some_and(|children| children.iter().any(has_reference_definitions))
}

fn document_block(content: impl IntoElement, section_start: bool) -> gpui_kit::Div {
    // The container owns space between blocks, including while a heading is edited.
    div()
        .w_full()
        .min_w_0()
        .when(section_start, |block| block.pt(ui::space().lg))
        .child(content)
}

fn parse_blocks(source: &str) -> Vec<Block> {
    let blocks = markdown::to_mdast(source, &markdown::ParseOptions::gfm())
        .ok()
        .and_then(|node| match node {
            markdown::mdast::Node::Root(root) => {
                // Reference definitions and footnotes need the complete document context.
                if root.children.iter().any(has_reference_definitions) {
                    return None;
                }
                Some(
                    root.children
                        .into_iter()
                        .filter_map(|node| {
                            node.position().map(|position| Block {
                                id: 0,
                                range: position.start.offset..position.end.offset,
                                heading: matches!(node, markdown::mdast::Node::Heading(_)),
                            })
                        })
                        .collect::<Vec<_>>(),
                )
            }
            _ => None,
        })
        .unwrap_or_default();
    if blocks.is_empty() {
        vec![Block {
            id: 0,
            range: 0..source.len(),
            heading: false,
        }]
    } else {
        blocks
    }
}

fn normalized_heading(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_repeated_title_heading(source: &str, title: &str) -> bool {
    let Ok(markdown::mdast::Node::Root(root)) =
        markdown::to_mdast(source, &markdown::ParseOptions::gfm())
    else {
        return false;
    };
    let [markdown::mdast::Node::Heading(heading)] = root.children.as_slice() else {
        return false;
    };
    let normalized_title = normalized_heading(title);
    heading.depth == 1
        && !normalized_title.is_empty()
        && normalized_heading(
            &heading
                .children
                .iter()
                .map(ToString::to_string)
                .collect::<String>(),
        ) == normalized_title
}
