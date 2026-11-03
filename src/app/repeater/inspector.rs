use super::*;
#[path = "inspector_surface.rs"]
mod surface;
use crate::request_fields::{DisabledField, Error, Patch, RequestFields};
use crate::ui;
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// The panel is optional. Drafts belong to request editor identities, not reusable tab positions.
pub(super) struct Inspector {
    open: bool,
    pages: HashMap<gpui_kit::EntityId, InspectorPage>,
}
struct InspectorPage {
    source: Entity<Editor>,
    document: Arc<RequestFields>,
    selected: Option<usize>,
    decoded_mode: bool,
    input: Entity<Editor>,
    original_raw: Entity<Editor>,
    original_decoded: Entity<Editor>,
    preview: Entity<Editor>,
    initial_input: String,
    preview_error: Option<Error>,
    feedback: Option<&'static str>,
    stale: bool,
    source_version: u64,
    input_version: u64,
    disabled: Vec<DisabledField>,
    focus: FocusHandle,
    scroll: gpui_kit::component::VirtualListScrollHandle,
    row_sizes: Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
    _watches: Vec<Subscription>,
}
impl Inspector {
    pub(super) fn new(_: &mut Context<Workspace>) -> Self {
        Self {
            open: false,
            pages: HashMap::new(),
        }
    }
}
impl InspectorPage {
    fn new(source: Entity<Editor>, cx: &mut Context<Workspace>) -> Self {
        let source_version = source.read(cx).version();
        let document = Arc::new(RequestFields::parse(source.read(cx).text()));
        let input = cx.new(|cx| Editor::new("", cx).context("RequestInspectorValue"));
        let original_raw = cx.new(|cx| Editor::read_only("", cx));
        let original_decoded = cx.new(|cx| Editor::read_only("", cx));
        let preview = cx.new(|cx| Editor::read_only("", cx));
        let source_id = source.entity_id();
        let watches = vec![
            cx.observe(&input, move |this, _, cx| {
                if let Some(page) = this.repeater.inspector.pages.get_mut(&source_id) {
                    let version = page.input.read(cx).version();
                    if version == page.input_version {
                        return;
                    }
                    page.input_version = version;
                    page.update_preview(cx);
                    cx.notify();
                }
            }),
            cx.observe(&source, move |this, _, cx| {
                if let Some(page) = this.repeater.inspector.pages.get_mut(&source_id) {
                    let source = page.source.read(cx);
                    if source.version() == page.source_version {
                        return;
                    }
                    page.source_version = source.version();
                    page.stale = source.text() != page.document.raw();
                    cx.notify();
                }
            }),
        ];
        let row_sizes = Rc::new(vec![
            gpui_kit::size(
                gpui_kit::px(0.0),
                gpui_kit::px(ui::ControlSize::Medium.height())
            );
            document.fields().len()
        ]);
        let mut page = Self {
            source,
            document,
            selected: None,
            decoded_mode: true,
            input,
            original_raw,
            original_decoded,
            preview,
            initial_input: String::new(),
            preview_error: None,
            feedback: None,
            stale: false,
            source_version,
            input_version: 0,
            disabled: Vec::new(),
            focus: cx.focus_handle().tab_stop(true),
            scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            row_sizes,
            _watches: watches,
        };
        if !page.document.fields().is_empty() {
            page.select(0, cx);
        }
        page
    }
    fn is_dirty(&self, cx: &App) -> bool {
        self.input.read(cx).text() != self.initial_input
    }
    fn select(&mut self, ix: usize, cx: &mut Context<Workspace>) {
        let Some(field) = self.document.fields().get(ix) else {
            return;
        };
        self.selected = Some(ix);
        self.feedback = None;
        let raw = self.document.original(ix).unwrap_or("").to_string();
        let decoded = self.document.decoded(ix);
        self.decoded_mode = decoded.is_ok();
        let input = if self.decoded_mode {
            decoded.as_ref().cloned().unwrap_or_default()
        } else {
            raw.clone()
        };
        let editable = field.is_editable();
        self.original_raw
            .update(cx, |editor, cx| editor.set_text(raw, cx));
        self.original_decoded.update(cx, |editor, cx| {
            editor.set_text(
                decoded.unwrap_or_else(|error| crate::i18n::text(error.message()).to_string()),
                cx,
            )
        });
        self.input.update(cx, |editor, cx| {
            editor.editable = editable;
            editor.set_text(input.clone(), cx);
        });
        self.initial_input = input;
        self.update_preview(cx);
    }
    fn update_preview(&mut self, cx: &mut Context<Workspace>) {
        let Some(ix) = self.selected else {
            return;
        };
        self.input_version = self.input.read(cx).version();
        let result = self
            .document
            .preview(ix, self.input.read(cx).text(), self.decoded_mode);
        self.preview_error = result.as_ref().err().copied();
        let value = result.unwrap_or_default();
        if self.preview.read(cx).text() != value {
            self.preview
                .update(cx, |editor, cx| editor.set_text(value, cx));
        }
    }
    fn refresh(&mut self, cx: &mut Context<Workspace>) {
        self.document = Arc::new(RequestFields::parse(self.source.read(cx).text()));
        self.source_version = self.source.read(cx).version();
        self.stale = false;
        self.feedback = None;
        self.row_sizes = Rc::new(vec![
            gpui_kit::size(
                gpui_kit::px(0.0),
                gpui_kit::px(ui::ControlSize::Medium.height())
            );
            self.document.fields().len()
        ]);
        if self.document.fields().is_empty() {
            self.selected = None;
            self.initial_input.clear();
            for editor in [
                &self.input,
                &self.original_raw,
                &self.original_decoded,
                &self.preview,
            ] {
                editor.update(cx, |editor, cx| editor.set_text("", cx));
            }
        } else {
            self.select(
                self.selected
                    .unwrap_or(0)
                    .min(self.document.fields().len() - 1),
                cx,
            );
        }
    }
}
impl Workspace {
    #[cfg(feature = "snapshot")]
    pub(super) fn seed_request_inspector_snapshot(&mut self, cx: &mut Context<Self>) {
        self.repeater.inspector.open = true;
        self.ensure_request_inspector(cx);
    }
    pub(super) fn request_inspector_is_open(&self) -> bool {
        self.repeater.inspector.open
    }
    pub(super) fn request_inspector_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.repeater.inspector.open
            && self
                .request_inspector_page()
                .is_some_and(|page| page.input.read(cx).focus_handle.is_focused(window))
    }
    pub(super) fn sync_request_inspector(&mut self, cx: &mut Context<Self>) {
        let sources: Vec<_> = self
            .repeater
            .tabs
            .iter()
            .map(|tab| tab.request.entity_id())
            .collect();
        self.repeater
            .inspector
            .pages
            .retain(|id, _| sources.contains(id));
        if self.repeater.inspector.open {
            self.ensure_request_inspector(cx);
        }
    }
    pub(super) fn toggle_request_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.repeater.inspector.open = !self.repeater.inspector.open;
        if self.repeater.inspector.open {
            self.ensure_request_inspector(cx);
            if let Some(page) = self.request_inspector_page() {
                window.focus(&page.focus, cx);
            }
        } else {
            cx.focus_view(&self.active_tab().request_surface(), window);
        }
        cx.notify();
    }
    fn request_inspector_page(&self) -> Option<&InspectorPage> {
        self.repeater
            .inspector
            .pages
            .get(&self.active_tab().request.entity_id())
    }
    fn request_inspector_page_mut(&mut self) -> Option<&mut InspectorPage> {
        let id = self.active_tab().request.entity_id();
        self.repeater.inspector.pages.get_mut(&id)
    }
    fn ensure_request_inspector(&mut self, cx: &mut Context<Self>) {
        let sources: Vec<_> = self
            .repeater
            .tabs
            .iter()
            .map(|tab| tab.request.entity_id())
            .collect();
        self.repeater
            .inspector
            .pages
            .retain(|id, _| sources.contains(id));
        let source = self.active_tab().request.clone();
        let id = source.entity_id();
        if let std::collections::hash_map::Entry::Vacant(slot) =
            self.repeater.inspector.pages.entry(id)
        {
            slot.insert(InspectorPage::new(source, cx));
        }
    }
    fn refresh_request_inspector(&mut self, cx: &mut Context<Self>) {
        self.ensure_request_inspector(cx);
        if let Some(page) = self.request_inspector_page_mut() {
            if page.is_dirty(cx) {
                page.feedback = Some("Apply or reset the current field before refreshing.");
            } else {
                page.refresh(cx);
            }
        }
        cx.notify();
    }
    fn select_request_inspector_field(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(page) = self.request_inspector_page_mut() {
            if page.selected == Some(ix) {
                return;
            }
            if page.is_dirty(cx) {
                page.feedback = Some("Apply or reset the current field before selecting another.");
            } else {
                page.select(ix, cx);
            }
        }
        cx.notify();
    }
    fn reset_request_inspector_field(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.request_inspector_page_mut()
            && let Some(ix) = page.selected
        {
            page.select(ix, cx);
        }
        cx.notify();
    }
    fn set_request_inspector_mode(&mut self, decoded: bool, cx: &mut Context<Self>) {
        if let Some(page) = self.request_inspector_page_mut() {
            if page.is_dirty(cx) {
                page.feedback =
                    Some("Apply or reset the current field before changing encoding mode.");
            } else if let Some(ix) = page.selected {
                let value = if decoded {
                    page.document.decoded(ix)
                } else {
                    page.document.original(ix).map(str::to_string)
                };
                match value {
                    Ok(value) => {
                        page.decoded_mode = decoded;
                        page.initial_input = value.clone();
                        page.feedback = None;
                        page.input
                            .update(cx, |editor, cx| editor.set_text(value, cx));
                        page.update_preview(cx);
                    }
                    Err(error) => page.feedback = Some(error.message()),
                }
            }
        }
        cx.notify();
    }
    fn apply_request_inspector_patch(
        &mut self,
        patch: Patch,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let request = self.active_tab().request.clone();
        request.update(cx, |editor, cx| {
            patch.validate(editor.text())?;
            if !editor.editable {
                return Err(Error::Readonly);
            }
            editor.replace_range(patch.range(), patch.replacement(), cx);
            Ok(())
        })
    }
    fn apply_request_inspector_field(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.request_inspector_page() else {
            return;
        };
        let Some(ix) = page.selected else {
            return;
        };
        let result = page
            .document
            .edit(ix, page.input.read(cx).text(), page.decoded_mode)
            .and_then(|patch| self.apply_request_inspector_patch(patch, cx));
        if let Some(page) = self.request_inspector_page_mut() {
            match result {
                Ok(()) => page.refresh(cx),
                Err(error) => page.feedback = Some(error.message()),
            }
        }
        cx.notify();
    }
    fn disable_request_inspector_field(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.request_inspector_page() else {
            return;
        };
        if page.is_dirty(cx) {
            if let Some(page) = self.request_inspector_page_mut() {
                page.feedback = Some("Apply or reset the current field before disabling it.");
            }
            cx.notify();
            return;
        }
        let Some(ix) = page.selected else {
            return;
        };
        let result = page
            .document
            .disable(ix, self.active_tab().request.read(cx).text())
            .and_then(|(patch, disabled)| {
                self.apply_request_inspector_patch(patch, cx)
                    .map(|()| disabled)
            });
        if let Some(page) = self.request_inspector_page_mut() {
            match result {
                Ok(disabled) => {
                    page.disabled.push(disabled);
                    page.refresh(cx);
                }
                Err(error) => page.feedback = Some(error.message()),
            }
        }
        cx.notify();
    }
    fn restore_request_inspector_field(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.request_inspector_page() else {
            return;
        };
        if page.is_dirty(cx) {
            if let Some(page) = self.request_inspector_page_mut() {
                page.feedback = Some("Apply or reset the current field before restoring it.");
            }
            cx.notify();
            return;
        }
        let Some(disabled) = page.disabled.last() else {
            return;
        };
        let result = disabled
            .restore(self.active_tab().request.read(cx).text())
            .and_then(|patch| self.apply_request_inspector_patch(patch, cx));
        if let Some(page) = self.request_inspector_page_mut() {
            match result {
                Ok(()) => {
                    page.disabled.pop();
                    page.refresh(cx);
                }
                Err(_) => {
                    page.feedback = Some(
                        "Request changed since disable. Undo later Raw edits before restoring.",
                    )
                }
            }
        }
        cx.notify();
    }
    fn copy_request_inspector_value(&mut self, decoded: bool, cx: &mut Context<Self>) {
        let Some(page) = self.request_inspector_page() else {
            return;
        };
        let Some(ix) = page.selected else {
            return;
        };
        let value = if decoded {
            page.document.decoded(ix)
        } else {
            page.document.original(ix).map(str::to_string)
        };
        match value {
            Ok(value) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(value));
            }
            Err(error) => {
                if let Some(page) = self.request_inspector_page_mut() {
                    page.feedback = Some(error.message());
                }
            }
        }
        cx.notify();
    }
    fn mark_request_inspector_intruder(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.request_inspector_page() else {
            return;
        };
        let Some(ix) = page.selected else {
            return;
        };
        if page.is_dirty(cx) {
            if let Some(page) = self.request_inspector_page_mut() {
                page.feedback = Some("Apply or reset the current field before marking it.");
            }
            cx.notify();
            return;
        }
        let marked = page
            .document
            .marked_request(ix, self.active_tab().request.read(cx).text());
        match marked {
            Ok(raw) => self.load_into_intruder(raw, crate::i18n::text("Inspector field"), cx),
            Err(error) => {
                if let Some(page) = self.request_inspector_page_mut() {
                    page.feedback = Some(error.message());
                }
            }
        }
        cx.notify();
    }
}
