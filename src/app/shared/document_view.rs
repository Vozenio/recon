use super::Workspace;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Named as _};
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::{SharedString, TestSupportExt as _, div, prelude::*};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DocumentKind {
    Finding,
    Resource,
}

#[derive(Default)]
pub(super) enum SaveState {
    #[default]
    Saved,
    Editing,
    Saving,
    Failed,
}

#[derive(Default)]
struct DocumentSave {
    state: SaveState,
    source: Option<(u64, u64, u64)>,
    task: Option<gpui_kit::Task<()>>,
}

impl DocumentKind {
    fn view_button_id(self) -> &'static str {
        match self {
            Self::Finding => "finding-document-view",
            Self::Resource => "resource-document-view",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Finding => 0,
            Self::Resource => 1,
        }
    }
}

impl Workspace {
    pub(super) fn document_view_button(
        &self,
        kind: DocumentKind,
        document: &gpui_kit::Entity<super::markdown_document::MarkdownDocument>,
        theme: &Theme,
        cx: &mut gpui_kit::Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let document = document.clone();
        let previewing = document.read(cx).previewing();
        ui::icon_button(
            kind.view_button_id(),
            if previewing { Icon::Pencil } else { Icon::Eye },
            false,
            theme,
        )
        .named(
            if previewing {
                "Edit document"
            } else {
                "View document"
            },
            None,
        )
        .debug_selector(move || kind.view_button_id().into())
        .on_click(cx.listener(move |_, _, window, cx| {
            document.update(cx, |document, cx| document.toggle_preview(window, cx));
            cx.notify();
        }))
    }

    pub(super) fn reset_document_save(&mut self, kind: DocumentKind) {
        self.documents.saves[kind.index()] = DocumentSave::default();
    }
    pub(super) fn schedule_document_save(
        &mut self,
        kind: DocumentKind,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let source = match kind {
            DocumentKind::Finding => self
                .findings
                .editor
                .as_ref()
                .filter(|_| self.finding_text_dirty(cx))
                .map(|editors| {
                    (
                        editors.id,
                        editors
                            .description
                            .read(cx)
                            .version()
                            .wrapping_add(editors.title.read(cx).version()),
                    )
                }),
            DocumentKind::Resource => self.resource_document_revision(cx),
        };
        let Some((id, version)) = source else {
            let save = &mut self.documents.saves[kind.index()];
            if matches!(save.state, SaveState::Editing) {
                *save = DocumentSave::default();
                cx.notify();
            }
            return;
        };
        let source = (self.project_epoch, id, version);
        let save = &mut self.documents.saves[kind.index()];
        if save.source == Some(source) {
            return;
        }
        save.source = Some(source);
        save.state = SaveState::Editing;
        save.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.project_epoch == source.0
                    && this.documents.saves[kind.index()].source == Some(source)
                {
                    this.save_document(kind, cx);
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn save_document(
        &mut self,
        kind: DocumentKind,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        self.documents.saves[kind.index()].state = SaveState::Saving;
        let saved = match kind {
            DocumentKind::Finding => self.commit_finding_edits(cx),
            DocumentKind::Resource => self.save_resource_document(cx),
        };
        self.documents.saves[kind.index()].state = if saved {
            SaveState::Saved
        } else {
            SaveState::Failed
        };
        cx.notify();
        saved
    }

    pub(super) fn document_save_status(
        &self,
        kind: DocumentKind,
        theme: &Theme,
        typography: &Typography,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::base::ObservedElement<gpui_kit::Stateful<gpui_kit::Div>>> {
        let state = &self.documents.saves[kind.index()].state;
        let failed = matches!(state, SaveState::Failed);
        // A saved document says nothing, and draws nothing, so it leaves no gap in its row.
        let label = match state {
            // A new document's title already says it is new; saved or draft, nothing to add.
            SaveState::Saved => return None,
            SaveState::Editing => "Unsaved changes",
            SaveState::Saving => "Saving…",
            SaveState::Failed => "Could not save changes",
        };
        Some(
            div()
                .id(("document-save-status", kind.index()))
                .test_support()
                .debug_selector(|| "document-save-status".into())
                .flex()
                .items_center()
                .gap(ui::space().sm)
                .flex_none()
                .text_size(typography.small)
                .text_color(if failed {
                    theme.danger
                } else {
                    theme.secondary
                })
                .child(crate::i18n::text(label))
                .when(failed, |row| {
                    row.child(
                        ButtonStyle::Bordered
                            .small_button(("document-retry", kind.index()), "Retry", None, true, cx)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.save_document(kind, cx);
                            })),
                    )
                }),
        )
    }
}
impl DocumentKind {
    pub(super) fn prefix(self) -> &'static str {
        match self {
            Self::Finding => "finding",
            Self::Resource => "resource",
        }
    }
    pub(super) fn scroll_id(self) -> &'static str {
        match self {
            Self::Finding => "finding-markdown-scroll",
            Self::Resource => "resource-markdown-preview",
        }
    }
    pub(super) fn body_id(self) -> &'static str {
        match self {
            Self::Finding => "finding-markdown-text",
            Self::Resource => "resource-markdown-text",
        }
    }
    fn expanded(self, workspace: &Workspace) -> &std::collections::BTreeSet<u64> {
        match self {
            Self::Finding => &workspace.findings.ui.expanded_code,
            Self::Resource => &workspace.resources.expanded_code,
        }
    }
    fn expanded_mut(self, workspace: &mut Workspace) -> &mut std::collections::BTreeSet<u64> {
        match self {
            Self::Finding => &mut workspace.findings.ui.expanded_code,
            Self::Resource => &mut workspace.resources.expanded_code,
        }
    }
}

pub(super) fn markdown_extensions(
    kind: DocumentKind,
    view: gpui_kit::WeakEntity<Workspace>,
) -> gpui_kit::base::text::MarkdownExtensions {
    use gpui_kit::base::TextView;
    let code_view = view;
    gpui_kit::base::text::MarkdownExtensions::default()
        .block_parser(fold_long_code)
        .block_renderer("finding-long-code", move |node, window, cx| {
            use std::hash::{Hash, Hasher};
            let block = node.data::<FoldedCode>().expect("parsed code block");
            // Top-level Markdown blocks are parsed independently, so identical code
            // blocks can share a source-local key. Keep disclosure state per element.
            let key = window.with_global_id("document-code-disclosure".into(), |id, _| {
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                id.hash(&mut hash);
                block.key.hash(&mut hash);
                hash.finish()
            });
            let open = code_view
                .read_with(cx, |this, _| kind.expanded(this).contains(&key))
                .unwrap_or(false);
            let theme = cx.global::<Theme>();
            let typography = cx.global::<Typography>();
            let view = code_view.clone();
            let trigger = ButtonStyle::Ghost
                .small_button(
                    SharedString::from(format!("{}-code-toggle-{key}", kind.prefix())),
                    rust_i18n::t!(
                        "ui.findings.code_summary",
                        language = block.language.as_str(),
                        lines = block.lines.to_string()
                    )
                    .to_string(),
                    Some(if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    }),
                    true,
                    cx,
                )
                .debug_selector(move || format!("{}-long-code-toggle", kind.prefix()))
                .toggled(open)
                .max_w_full()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| {
                        let expanded = kind.expanded_mut(this);
                        if !expanded.remove(&key) {
                            expanded.insert(key);
                        }
                        cx.notify();
                    })
                    .ok();
                });
            div()
                .id("document-code-disclosure")
                .test_support()
                .w_full()
                .min_w_0()
                .child(
                    Collapsible::new()
                        .open(open)
                        .child(div().flex().child(trigger))
                        .content(
                            div()
                                .id("document-code-content")
                                .test_support()
                                .debug_selector(move || {
                                    format!("{}-long-code-content", kind.prefix())
                                })
                                .child(
                                    TextView::markdown(
                                        SharedString::from(format!("{}-code-{key}", kind.prefix())),
                                        block.markdown.clone(),
                                    )
                                    .style(ui::markdown_style(theme, typography, cx))
                                    .code_block_actions(|_, _, _| div())
                                    .selectable(true),
                                ),
                        ),
                )
        })
}

/// Delegate Markdown parsing to Kit, folding only actual code nodes. Lists,
/// quotes, escaped fences, and unclosed fences retain the parser's semantics.
fn fold_long_code(
    node: &gpui_kit::base::text::markdown_ast::Node,
    context: &gpui_kit::base::text::MarkdownParseContext<'_>,
) -> Option<gpui_kit::base::text::MarkdownNode> {
    use gpui_kit::base::text::{MarkdownNode, markdown_ast::Node};
    use std::hash::{Hash, Hasher};
    let Node::Code(code) = node else {
        return None;
    };
    let lines = code.value.lines().count();
    if lines <= 24 {
        return None;
    }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    code.value.hash(&mut hash);
    code.lang.hash(&mut hash);
    node.position()
        .map(|position| position.start.offset)
        .hash(&mut hash);
    // Render the parsed code through Kit again, without the folding extension.
    // A fence longer than any backtick run in the code preserves literal content.
    let fence = "`".repeat(
        code.value
            .split(|ch| ch != '`')
            .map(str::len)
            .max()
            .unwrap_or(0)
            .max(2)
            + 1,
    );
    let language = code.lang.clone().unwrap_or_else(|| "Code".into());
    let markdown: SharedString = format!(
        "{fence}{}\n{}\n{fence}",
        code.lang.as_deref().unwrap_or_default(),
        code.value
    )
    .into();
    let block = FoldedCode {
        key: hash.finish(),
        language,
        lines,
        markdown,
    };
    Some(
        MarkdownNode::new("finding-long-code", block)
            .text(code.value.clone())
            .markdown(context.node_source(node).unwrap_or_default().to_string()),
    )
}

struct FoldedCode {
    key: u64,
    language: String,
    lines: usize,
    markdown: SharedString,
}

/// Window-owned confirmation for links from every shared document preview.
/// Opens a confirmed document link; swapped out in tests.
pub(super) type LinkOpener = std::rc::Rc<dyn Fn(&str, &mut gpui_kit::App)>;
pub(super) struct DocumentState {
    saves: [DocumentSave; 2],
    pub(super) confirm_link: Option<SharedString>,
    pub(super) open_link: LinkOpener,
}
impl Default for DocumentState {
    fn default() -> Self {
        Self {
            saves: Default::default(),
            confirm_link: None,
            open_link: std::rc::Rc::new(|url, cx| cx.open_url(url)),
        }
    }
}
/// The URL a clicked Markdown link may open: only `http` and `https`, anything else
/// (`javascript:`, `file:`, `data:`, a bare path) is ignored.
pub(super) fn safe_link(url: &str) -> Option<&str> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let scheme_ok = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    (scheme_ok && !rest.is_empty() && !url.chars().any(|c| c.is_control() || c == ' '))
        .then_some(url)
}

impl Workspace {
    /// A link clicked in the Markdown preview: http(s) ones wait on "Open this link?",
    /// everything else is dropped.
    pub(super) fn ask_open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(url) = safe_link(url) {
            self.documents.confirm_link = Some(url.to_string().into());
            cx.notify();
        }
    }
    pub(super) fn render_document_link_confirmation(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let link_focus = Self::confirmation_focus_state("document-link-focus", window, cx);
        let (link_panel, _) = Self::confirmation_handles(&link_focus, cx);
        self.step_confirmation_focus(
            self.documents.confirm_link.is_some(),
            &link_focus,
            window,
            cx,
        );
        self.documents.confirm_link.clone().and_then(|url| {
            self.render_confirmation(
                true,
                super::confirm::ConfirmSpec {
                    key_context: "OpenDocumentLink",
                    title: "Open this link?".into(),
                    detail: url.clone(),
                    cancel_id: "document-link-cancel",
                    cancel_label: "Cancel".into(),
                    confirm_id: "document-link-confirm",
                    confirm_label: "Open".into(),
                    confirm_icon: None,
                    destructive: false,
                    extra_action: None,
                    subject: None,
                },
                theme,
                typography,
                &link_panel,
                std::rc::Rc::new(|this: &mut Self, _, cx| {
                    this.documents.confirm_link = None;
                    cx.notify();
                }),
                std::rc::Rc::new(move |this: &mut Self, _, cx| {
                    this.documents.confirm_link = None;
                    (this.documents.open_link.clone())(&url, cx);
                    cx.notify();
                }),
                cx,
            )
            .map(IntoElement::into_any_element)
        })
    }
}
