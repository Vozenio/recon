#[path = "resources_detail.rs"]
mod detail;

#[path = "resources_surface.rs"]
mod surface;

#[path = "resources_agent.rs"]
mod agent;
#[path = "resources_draft.rs"]
mod draft;
#[path = "resources_edit.rs"]
mod editing;
#[path = "resources_filter.rs"]
mod filter;

use super::*;
use crate::resource::{Resource, ResourceKind, Resources};
use crate::ui::{self, ButtonStyle, ControlSize, Hint as _, Named as _};
use gpui_kit::component::IndexPath;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::WindowExt;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::{
    AnyElement, ClipboardItem, Focusable as _, TestSupportExt as _, div, prelude::*, px,
};
use serde::{Deserialize, Serialize};

fn resource_symbol(kind: ResourceKind) -> (Icon, crate::theme::Tile) {
    match kind {
        ResourceKind::Guide => (Icon::Book, crate::theme::Tile::Green),
        ResourceKind::Variable => (Icon::Braces, crate::theme::Tile::Purple),
        ResourceKind::Credential => (Icon::Key, crate::theme::Tile::Orange),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ResourceChoice {
    AllTypes,
    Guide,
    Variable,
    Credential,
    AllStates,
    Available,
    Expired,
    NeedsInput,
    Never,
    FiveMinutes,
    FifteenMinutes,
    Hour,
    Day,
    Custom,
}

impl ResourceChoice {
    const TYPES: [Self; 4] = [
        Self::AllTypes,
        Self::Guide,
        Self::Variable,
        Self::Credential,
    ];
    const STATES: [Self; 4] = [
        Self::AllStates,
        Self::Available,
        Self::Expired,
        Self::NeedsInput,
    ];
    const EXPIRY: [Self; 6] = [
        Self::Never,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::Hour,
        Self::Day,
        Self::Custom,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::AllTypes => "All types",
            Self::Guide => "Guides",
            Self::Variable => "Variables",
            Self::Credential => "Credentials",
            Self::AllStates => "All states",
            Self::Available => "Available",
            Self::Expired => "Expired",
            Self::NeedsInput => "Needs input",
            Self::Never => "No expiry",
            Self::FiveMinutes => "5 minutes",
            Self::FifteenMinutes => "15 minutes",
            Self::Hour => "1 hour",
            Self::Day => "1 day",
            Self::Custom => "Custom duration",
        }
    }
    fn duration(self) -> Option<&'static str> {
        match self {
            Self::Never => Some(""),
            Self::FiveMinutes => Some("5"),
            Self::FifteenMinutes => Some("15"),
            Self::Hour => Some("60"),
            Self::Day => Some("1440"),
            _ => None,
        }
    }
}
impl SelectItem for ResourceChoice {
    type Value = Self;
    fn title(&self) -> SharedString {
        crate::i18n::text(self.label()).into()
    }
    fn value(&self) -> &Self {
        self
    }
    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let selector = format!("resource-choice-{self:?}");
        div()
            .debug_selector(move || selector.clone())
            .child(self.title())
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ResourceDraft {
    #[serde(default)]
    shared: bool,
    selected: Option<u64>,
    name: String,
    description: String,
    value: String,
    kind: ResourceKind,
    duration: String,
    expires_at: Option<u64>,
}
pub(super) struct ResourcesPanel {
    pub(super) store: Resources,
    selected: Option<u64>,
    editing: bool,
    deleted: Option<(Resource, usize)>,
    detail_open: bool,
    /// Whether the page was last drawn as list plus detail; kept while a search or filter is
    /// active so typing never flips the layout under the cursor.
    split_layout: std::cell::Cell<bool>,
    kind: ResourceKind,
    name: Entity<Editor>,
    description: Entity<Editor>,
    content: Entity<Editor>,
    document: Entity<super::markdown_document::MarkdownDocument>,
    document_id: Option<u64>,
    credential: Entity<InputState>,
    revealed_secret: Option<u64>,
    duration: Entity<Editor>,
    search: Entity<Editor>,
    type_filter: Entity<SelectState<SearchableVec<ResourceChoice>>>,
    state_filter: Entity<SelectState<SearchableVec<ResourceChoice>>>,
    expiry: Entity<SelectState<SearchableVec<ResourceChoice>>>,
    split: Entity<gpui_kit::component::ResizableState>,
    list_focus: gpui_kit::FocusHandle,
    validation_shown: bool,
    restored_position: Option<crate::session::ResourcesPosition>,
    baseline: Option<ResourceDraft>,
    expires_at: Option<u64>,
    error: Option<String>,
    pub(super) load_error: Option<String>,
    draft_error: Option<String>,
    list_scroll: gpui_kit::component::VirtualListScrollHandle,
    scroll: gpui_kit::ScrollHandle,
    form_scroll: gpui_kit::ScrollHandle,
    pub(super) expanded_code: std::collections::BTreeSet<u64>,
    info_open: bool,
    /// The kind picked from the New menu, used for the one form it opens.
    new_kind: Option<ResourceKind>,
    _subscriptions: Vec<Subscription>,
}
impl ResourcesPanel {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let name = cx.new(Editor::single_line);
        let mut field = || cx.new(|cx| Editor::single_line(cx).ui_font(true));
        let description = field();
        let duration = field();
        let search = field();
        name.update(cx, |input, _| {
            input.placeholder = Some("login.guide".into())
        });
        description.update(cx, |input, _| {
            input.mode = crate::editor::EditorMode::Prose;
            input.wrap = true;
            input.placeholder = Some("When should an agent use this?".into());
        });
        search.update(cx, |input, _| {
            input.placeholder = Some("Search resources".into());
        });
        let content = cx.new(|cx| Editor::prose("", cx).ui_font(true));
        let extensions = super::document_view::markdown_extensions(
            super::document_view::DocumentKind::Resource,
            cx.entity().downgrade(),
        );
        let document = cx.new(|cx| {
            super::markdown_document::MarkdownDocument::new(
                super::document_view::DocumentKind::Resource,
                content.clone(),
                None,
                extensions,
                cx,
            )
        });
        let credential = cx.new(|cx| InputState::new(window, cx).masked(true).context_menu(false));
        let mut subscriptions = Vec::new();
        for input in [&name, &description, &duration, &content] {
            subscriptions.push(cx.observe(input, |this, _, cx| {
                this.schedule_save(cx);
                this.schedule_document_save(super::document_view::DocumentKind::Resource, cx);
                cx.notify();
            }));
        }
        subscriptions.push(cx.subscribe(&document, |this, _, event, cx| match event {
            super::markdown_document::DocumentEvent::OpenLink(url) => this.ask_open_link(url, cx),
        }));
        subscriptions.push(cx.observe(&credential, |this, _, cx| {
            this.schedule_save(cx);
            cx.notify();
        }));
        subscriptions.push(cx.observe(&search, |this, _, cx| {
            this.reconcile_resource_selection(cx);
            this.schedule_save(cx);
            cx.notify();
        }));
        let type_filter = cx.new(|cx| {
            SelectState::new(
                SearchableVec::from(ResourceChoice::TYPES.to_vec()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let state_filter = cx.new(|cx| {
            SelectState::new(
                SearchableVec::from(ResourceChoice::STATES.to_vec()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let expiry = cx.new(|cx| {
            SelectState::new(
                SearchableVec::from(ResourceChoice::EXPIRY.to_vec()),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        for filter in [&type_filter, &state_filter] {
            subscriptions.push(cx.subscribe(
                filter,
                |this, _, _: &SelectEvent<SearchableVec<ResourceChoice>>, cx| {
                    this.reconcile_resource_selection(cx);
                    this.schedule_save(cx);
                    cx.notify();
                },
            ));
        }
        subscriptions.push(cx.subscribe(
            &expiry,
            |this, state, event: &SelectEvent<SearchableVec<ResourceChoice>>, cx| {
                if matches!(event, SelectEvent::Confirm(_)) {
                    if let Some(duration) = state
                        .read(cx)
                        .selected_value()
                        .and_then(|choice| choice.duration())
                    {
                        this.resources
                            .duration
                            .update(cx, |e, cx| e.set_text(duration, cx));
                    }
                    this.schedule_save(cx);
                    cx.notify();
                }
            },
        ));
        let split = cx.new(|_| gpui_kit::component::ResizableState::default());
        subscriptions.push(Workspace::remember_split(
            &split,
            0,
            1.0,
            |window| &mut window.resources_list_width,
            cx,
        ));
        Self {
            store: Resources::default(),
            selected: None,
            editing: false,
            deleted: None,
            detail_open: false,
            split_layout: Default::default(),
            kind: ResourceKind::Variable,
            name,
            description,
            duration,
            search,
            type_filter,
            state_filter,
            expiry,
            split,
            list_focus: cx.focus_handle(),
            validation_shown: false,
            restored_position: None,
            content,
            credential,
            document,
            document_id: None,
            revealed_secret: None,
            baseline: None,
            expires_at: None,
            error: None,
            load_error: None,
            draft_error: None,
            list_scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            scroll: Default::default(),
            form_scroll: Default::default(),
            expanded_code: Default::default(),
            info_open: true,
            new_kind: None,
            _subscriptions: subscriptions,
        }
    }
}
#[derive(Clone, Copy)]
enum ResourceNavigation {
    Select(u64),
    Menu(u64, gpui_kit::Point<gpui_kit::Pixels>),
    Edit(u64),
    New(Option<ResourceKind>),
    Close,
    FilterType(usize),
    FilterState(usize),
}
