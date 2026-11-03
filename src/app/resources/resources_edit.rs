use super::*;

impl Workspace {
    pub(in crate::app) fn resources_document_is_new(&self) -> bool {
        self.resources.editing && self.resources.selected.is_none()
    }
    pub(in crate::app) fn resource_document_revision(&self, cx: &App) -> Option<(u64, u64)> {
        if self.resources.editing
            && self.resources.kind == ResourceKind::Guide
            && self.resource_changed(cx)
        {
            let version = [
                &self.resources.name,
                &self.resources.description,
                &self.resources.duration,
                &self.resources.content,
            ]
            .iter()
            .fold(0u64, |version, editor| {
                version.wrapping_add(editor.read(cx).version())
            });
            return Some((self.resources.selected.unwrap_or(0), version));
        }
        let id = self.resources.document_id?;
        if self.resources.selected != Some(id) {
            return None;
        }
        self.resources
            .store
            .entries
            .iter()
            .find(|resource| resource.id == id)
            .filter(|resource| {
                resource.kind == ResourceKind::Guide
                    && resource.value != self.resources.content.read(cx).text()
            })
            .map(|_| (id, self.resources.content.read(cx).version()))
    }

    pub(in crate::app) fn save_resource_document(&mut self, cx: &mut Context<Self>) -> bool {
        if self.resources.editing
            && self.resources.kind == ResourceKind::Guide
            && self.resource_changed(cx)
        {
            // A new draft is only created once it can be: until its fields are valid, autosave
            // keeps it as a draft quietly instead of failing and flagging fields not filled yet.
            let (name_error, duration_error) = self.resource_field_errors(cx);
            if self.resources_document_is_new()
                && (name_error.is_some() || duration_error.is_some())
            {
                return true;
            }
            return self.save_resource_changes(false, cx);
        }
        let Some((id, _)) = self.resource_document_revision(cx) else {
            return true;
        };
        let value = self.resources.content.read(cx).text().to_owned();
        let mut store = self.resources.store.clone();
        let Some(resource) = store.entries.iter_mut().find(|resource| resource.id == id) else {
            return false;
        };
        resource.value = value.clone();
        if !self.store_resources(store, cx) {
            return false;
        }
        if let Some(baseline) = self
            .resources
            .baseline
            .as_mut()
            .filter(|draft| draft.selected == Some(id))
        {
            baseline.value = value;
        }
        true
    }

    pub(super) fn bind_resource_document(&mut self, cx: &mut Context<Self>) {
        self.reset_document_save(crate::app::document_view::DocumentKind::Resource);
        let resource = self.resources.store.entries.iter().find(|resource| {
            Some(resource.id) == self.resources.selected && resource.kind == ResourceKind::Guide
        });
        self.resources.document_id = resource.map(|resource| resource.id);
        if let Some(resource) = resource {
            let value = resource.value.clone();
            self.resources
                .content
                .update(cx, |editor, cx| editor.set_text(value, cx));
        }
    }
    pub(in crate::app) fn conceal_resource_secrets(&mut self, cx: &mut Context<Self>) {
        self.resources.revealed_secret = None;
        let credential = self.resources.credential.clone();
        let main = self.main_window;
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                credential.update(cx, |state, cx| state.set_masked(true, window, cx));
            })
            .ok();
        });
    }
    pub fn save_current(&mut self, _: &SaveCurrent, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.tool == Tool::Resources {
            if self.resources.editing && self.resources.kind != ResourceKind::Guide {
                self.save_resource(cx);
            } else {
                self.save_document(crate::app::document_view::DocumentKind::Resource, cx);
            }
        } else if self.tool == REPEATER {
            self.save_response(&SaveResponse, window, cx);
        }
    }
    pub(in crate::app) fn resource_command_enabled(&self, command: MenuCommand) -> bool {
        let id = match command {
            MenuCommand::ResourceEdit(id)
            | MenuCommand::ResourceCopyName(id)
            | MenuCommand::ResourceCopyContent(id)
            | MenuCommand::ResourceCopyReference(id)
            | MenuCommand::ResourceCopyForAgent(id)
            | MenuCommand::ResourceDelete(id) => id,
            _ => return false,
        };
        self.resources
            .store
            .entries
            .iter()
            .find(|r| r.id == id)
            .is_some_and(|resource| match command {
                MenuCommand::ResourceCopyReference(_) => resource.kind != ResourceKind::Guide,
                MenuCommand::ResourceDelete(_) => {
                    self.resources.selected != Some(id) || !self.resources.editing
                }
                _ => true,
            })
    }
    pub(in crate::app) fn run_resource_command(
        &mut self,
        command: MenuCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.resource_command_enabled(command) {
            return;
        }
        let (id, copy) = match command {
            MenuCommand::ResourceEdit(id) => {
                self.navigate_resource(ResourceNavigation::Edit(id), window, cx);
                return;
            }
            MenuCommand::ResourceDelete(id) => {
                self.delete_resource(id, window, cx);
                return;
            }
            MenuCommand::ResourceCopyName(id) => (id, 0),
            MenuCommand::ResourceCopyContent(id) => (id, 1),
            MenuCommand::ResourceCopyReference(id) => (id, 2),
            MenuCommand::ResourceCopyForAgent(id) => (id, 3),
            _ => return,
        };
        let resource = self
            .resources
            .store
            .entries
            .iter()
            .find(|r| r.id == id)
            .unwrap();
        let text = match copy {
            0 => resource.name.clone(),
            1 => resource.value.clone(),
            3 => self.resource_agent_instruction(id).unwrap_or_default(),
            _ if resource.kind == ResourceKind::Guide => format!(
                "get_project_resource(name={})",
                serde_json::to_string(&resource.name).unwrap()
            ),
            _ => resource.reference(),
        };
        let copied_secret = copy == 1 && resource.kind == ResourceKind::Credential;
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.notify_user(
            match copy {
                0 => "Copied name",
                1 if copied_secret => "Secret copied",
                1 => "Copied content",
                3 => "Copied Agent instructions",
                _ => "Copied reference",
            },
            cx,
        );
    }

    pub(in crate::app) fn resources_detail_visible(&self) -> bool {
        self.resources.editing || self.resources.detail_open
    }
    pub(in crate::app) fn resource_work_position(
        &self,
        cx: &App,
    ) -> crate::session::ResourcesPosition {
        let choice = |state: &Entity<SelectState<SearchableVec<ResourceChoice>>>| {
            state
                .read(cx)
                .selected_value()
                .and_then(|choice| serde_json::to_string(choice).ok())
                .unwrap_or_default()
        };
        crate::session::ResourcesPosition {
            query: self.resources.search.read(cx).text().into(),
            selected: self.resources.selected,
            type_filter: choice(&self.resources.type_filter),
            state_filter: choice(&self.resources.state_filter),
            detail_open: self.resources.detail_open,
            scroll: crate::app::work_position::saved_offset(
                self.resources.list_scroll.base_handle(),
            ),
        }
    }
    pub(in crate::app) fn restore_resource_position(
        &mut self,
        position: crate::session::ResourcesPosition,
        cx: &mut Context<Self>,
    ) {
        self.resources
            .search
            .update(cx, |e, cx| e.set_text(position.query.clone(), cx));
        if !self.resources.editing {
            self.resources.selected = position
                .selected
                .filter(|id| self.resources.store.entries.iter().any(|r| r.id == *id));
            self.resources.detail_open = position.detail_open && self.resources.selected.is_some();
            self.bind_resource_document(cx);
        }
        self.resources.restored_position = Some(position);
    }
    pub(in crate::app) fn new_resource_of(
        &mut self,
        kind: ResourceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_resource(ResourceNavigation::New(Some(kind)), window, cx);
    }
    pub(super) fn resource_creation_kind(&self, cx: &App) -> ResourceKind {
        if let Some(kind) = self.resources.new_kind {
            return kind;
        }
        match self.resources.type_filter.read(cx).selected_value() {
            Some(ResourceChoice::Variable) => ResourceKind::Variable,
            Some(ResourceChoice::Credential) => ResourceKind::Credential,
            _ => ResourceKind::Guide,
        }
    }
    pub(super) fn resource_form_title(kind: ResourceKind, editing: bool) -> String {
        rust_i18n::t!(match (kind, editing) {
            (ResourceKind::Guide, false) => "ui.resources.new_instructions",
            (ResourceKind::Guide, true) => "ui.resources.edit_instructions",
            (ResourceKind::Variable, false) => "ui.resources.new_variable",
            (ResourceKind::Variable, true) => "ui.resources.edit_variable",
            (ResourceKind::Credential, false) => "ui.resources.new_secret",
            (ResourceKind::Credential, true) => "ui.resources.edit_secret",
        })
        .to_string()
    }
    pub(in crate::app) fn populate_resource(
        &mut self,
        resource: Option<&Resource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_document_save(crate::app::document_view::DocumentKind::Resource);
        self.resources.revealed_secret = None;
        let resource = resource.cloned().unwrap_or_else(|| Resource {
            kind: self.resource_creation_kind(cx),
            ..Default::default()
        });
        self.resources.selected = (resource.id != 0).then_some(resource.id);
        self.resources.document_id = (resource.kind == ResourceKind::Guide)
            .then_some(resource.id)
            .filter(|id| *id != 0);
        self.resources.kind = resource.kind;
        self.resources.name.update(cx, |input, _| {
            input.placeholder = Some(
                match resource.kind {
                    ResourceKind::Guide => "login.instructions",
                    ResourceKind::Variable => "test.organization_id",
                    ResourceKind::Credential => "login.password",
                }
                .into(),
            );
        });
        self.resources.expanded_code.clear();
        self.resources.info_open = resource.id == 0 || resource.kind != ResourceKind::Guide;
        self.resources.expires_at = resource.expires_at;
        self.resources
            .name
            .update(cx, |e, cx| e.set_text(resource.name, cx));
        self.resources
            .description
            .update(cx, |e, cx| e.set_text(resource.description, cx));
        self.resources.content.update(cx, |e, cx| {
            e.ui_font = resource.kind == ResourceKind::Guide;
            e.set_text(resource.value.clone(), cx);
        });
        self.resources.credential.update(cx, |e, cx| {
            e.set_value(resource.value, window, cx);
            e.set_masked(true, window, cx);
        });
        let duration = resource
            .valid_for_minutes
            .or_else(|| {
                resource
                    .expires_at
                    .map(|at| at.saturating_sub(crate::project::now()).div_ceil(60))
            })
            .map(|minutes| minutes.to_string())
            .unwrap_or_default();
        self.resources
            .duration
            .update(cx, |e, cx| e.set_text(duration, cx));
        self.sync_resource_expiry(window, cx);
        self.resources.editing = true;
        self.resources.detail_open = true;
        self.resources.error = None;
        self.resources.validation_shown = false;
        self.resources.baseline = Some(self.resource_draft(cx));
        cx.notify();
    }
    pub(super) fn sync_resource_expiry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let duration = self.resources.duration.read(cx).text().to_owned();
        let index = ResourceChoice::EXPIRY
            .iter()
            .position(|choice| choice.duration() == Some(duration.as_str()))
            .unwrap_or(5);
        self.resources.expiry.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(index)), window, cx)
        });
    }
    pub(in crate::app) fn store_resources(
        &mut self,
        store: Resources,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.resources.load_error.is_some() {
            self.resources.error = self.resources.load_error.clone();
            cx.notify();
            return false;
        }
        if let Some(directory) = crate::shared_library::directory()
            && let Err(error) = store.save(&directory)
        {
            self.resources.error = Some(error.clone());
            self.report_failure(error, cx);
            return false;
        }
        self.resources.store = store;
        self.resources.error = None;
        cx.notify();
        true
    }
    pub(super) fn save_resource(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_resource_changes(true, cx)
    }
    fn save_resource_changes(&mut self, announce: bool, cx: &mut Context<Self>) -> bool {
        self.resources.validation_shown = true;
        let draft = self.resource_draft(cx);
        let (name_error, duration_error) = self.resource_field_errors(cx);
        if name_error.or(duration_error).is_some() {
            cx.notify();
            return false;
        }
        let result = (|| {
            let renew = !self.resources.baseline.as_ref().is_some_and(|baseline| {
                baseline.duration == draft.duration && baseline.value == draft.value
            });
            let minutes =
                crate::resource::parse_duration(&draft.duration).map_err(crate::i18n::text)?;
            let mut entry = Resource {
                id: draft.selected.unwrap_or(0),
                name: draft.name.trim().into(),
                kind: draft.kind,
                description: draft.description,
                value: draft.value,
                expires_at: draft.expires_at,
                valid_for_minutes: minutes,
            };
            entry.set_validity(minutes, renew, crate::project::now());
            let expires_at = entry.expires_at;
            let mut store = self.resources.store.clone();
            let id = store.upsert(entry)?;
            Ok::<_, String>((store, id, expires_at))
        })();
        match result {
            Ok((store, id, expires_at)) => {
                if !self.store_resources(store, cx) {
                    return false;
                }
                self.resources.selected = Some(id);
                if self.resources.kind == ResourceKind::Guide {
                    self.resources.document_id = Some(id);
                }
                self.resources.expires_at = expires_at;
                self.resources.baseline = Some(self.resource_draft(cx));
                if let Err(error) = self.persist_resource_draft(cx) {
                    self.report_failure(error, cx);
                }
                self.schedule_save(cx);
                if announce {
                    self.notify_user("Saved resource", cx);
                }
                cx.notify();
                true
            }
            Err(error) => {
                self.resources.error = Some(crate::i18n::text(error));
                cx.notify();
                false
            }
        }
    }
    pub(super) fn navigate_resource(
        &mut self,
        action: ResourceNavigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_document(crate::app::document_view::DocumentKind::Resource, cx)
            && !self.resource_changed(cx)
        {
            return;
        }
        if matches!(action, ResourceNavigation::Menu(id, _) if self.resources.selected == Some(id))
        {
            if let ResourceNavigation::Menu(id, position) = action {
                self.open_context_menu(position, MenuTarget::Resource(id), cx);
            }
            return;
        }
        if self.resource_changed(cx) {
            let view = cx.entity().downgrade();
            let theme = *cx.global::<Theme>();
            window.open_dialog(cx, move |dialog, _, cx| {
                let cancel = ButtonStyle::Bordered
                    .button(
                        "resource-cancel",
                        crate::i18n::text("Cancel"),
                        None,
                        true,
                        cx,
                    )
                    .on_click(|_, window, cx| window.close_dialog(cx));
                let discard_view = view.clone();
                let discard = ButtonStyle::Bordered
                    .button(
                        "resource-discard",
                        crate::i18n::text("Discard"),
                        None,
                        true,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        discard_view
                            .update(cx, |this, cx| {
                                this.resources.baseline = Some(this.resource_draft(cx));
                                this.apply_resource_navigation(action, window, cx);
                            })
                            .ok();
                        window.close_dialog(cx);
                    });
                let save_view = view.clone();
                let save = ButtonStyle::Filled
                    .button(
                        "resource-save-close",
                        crate::i18n::text("Save"),
                        None,
                        true,
                        cx,
                    )
                    .on_click(move |_, window, cx| {
                        let saved = save_view
                            .update(cx, |this, cx| {
                                if this.save_resource(cx) {
                                    this.apply_resource_navigation(action, window, cx);
                                    true
                                } else {
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if saved {
                            window.close_dialog(cx);
                        } else {
                            window.refresh();
                        }
                    });
                let error = view.upgrade().and_then(|view| {
                    let this = view.read(cx);
                    let (name, duration) = this.resource_field_errors(cx);
                    this.resources.error.clone().or_else(|| {
                        this.resources
                            .validation_shown
                            .then(|| name.or(duration))
                            .flatten()
                            .map(crate::i18n::text)
                    })
                });
                dialog
                    .overlay(false)
                    .title(crate::i18n::text("Save resource changes?"))
                    .child(crate::i18n::text(
                        "Keep your changes or discard them before leaving",
                    ))
                    .when_some(error, |dialog, error| {
                        dialog.child(
                            div()
                                .id("resource-dialog-error")
                                .debug_selector(|| "resource-dialog-error".into())
                                .text_color(theme.danger)
                                .child(error),
                        )
                    })
                    .footer(
                        div()
                            .flex()
                            .justify_end()
                            .gap(ui::space().sm)
                            .child(cancel)
                            .child(discard)
                            .child(save),
                    )
            });
            return;
        }
        self.apply_resource_navigation(action, window, cx);
    }
    pub(super) fn apply_resource_navigation(
        &mut self,
        action: ResourceNavigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resources.error = None;
        self.resources.revealed_secret = None;
        self.resources.credential.update(cx, |state, cx| {
            state.set_masked(true, window, cx);
        });
        match action {
            ResourceNavigation::FilterType(index) => {
                self.resources.editing = false;
                self.resources.type_filter.update(cx, |state, cx| {
                    state.set_selected_index(Some(IndexPath::new(index)), window, cx)
                });
                self.reconcile_resource_selection(cx);
            }
            ResourceNavigation::FilterState(index) => {
                self.resources.editing = false;
                self.resources.state_filter.update(cx, |state, cx| {
                    state.set_selected_index(Some(IndexPath::new(index)), window, cx)
                });
                self.reconcile_resource_selection(cx);
            }
            ResourceNavigation::New(kind) => {
                self.resources.new_kind = kind;
                self.populate_resource(None, window, cx);
                self.resources.new_kind = None;
                cx.focus_view(&self.resources.name, window);
            }
            ResourceNavigation::Edit(id) => {
                if let Some(resource) = self
                    .resources
                    .store
                    .entries
                    .iter()
                    .find(|r| r.id == id)
                    .cloned()
                {
                    self.populate_resource(Some(&resource), window, cx);
                    if resource.kind == ResourceKind::Guide {
                        self.resources.info_open = true;
                    }
                    cx.focus_view(&self.resources.name, window);
                }
            }
            ResourceNavigation::Menu(id, position) => {
                self.apply_resource_navigation(ResourceNavigation::Select(id), window, cx);
                self.open_context_menu(position, MenuTarget::Resource(id), cx);
                return;
            }
            ResourceNavigation::Select(id) => {
                if self.resources.selected != Some(id) {
                    self.resources.expanded_code.clear();
                    self.resources
                        .scroll
                        .set_offset(gpui_kit::point(px(0.0), px(0.0)));
                }
                self.resources.selected = Some(id);
                self.bind_resource_document(cx);
                self.resources.editing = false;
                self.resources.detail_open = true;
                let compact =
                    ui::master_detail_compact(self.page_width(window), cx.global::<Typography>());
                window.focus(
                    if compact {
                        &self.focus_handle
                    } else {
                        &self.resources.list_focus
                    },
                    cx,
                );
            }
            ResourceNavigation::Close => {
                self.resources.editing = false;
                self.resources.detail_open = false;
                window.focus(&self.resources.list_focus, cx);
            }
        }
        if let Err(error) = self.persist_resource_draft(cx) {
            self.report_failure(error, cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }
    pub(in crate::app) fn close_resource(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.tool == Tool::Resources && (self.resources.editing || self.resources.detail_open) {
            self.navigate_resource(ResourceNavigation::Close, window, cx);
            true
        } else {
            false
        }
    }
    pub(super) fn delete_resource(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resource) = self.resources.store.entries.iter().find(|r| r.id == id) else {
            return;
        };
        let name = resource.name.clone();
        // The popup menu's focus disappears when its command runs. Capture a
        // live list target so the framework can restore focus after the dialog.
        window.focus(&self.resource_list_focus(), cx);
        self.restore_focus = None;
        let epoch = self.project_epoch;
        let view = cx.entity().downgrade();
        let theme = *cx.global::<Theme>();
        window.open_dialog(cx, move |dialog, _, cx| {
            let view = view.clone();
            let error = view
                .upgrade()
                .and_then(|view| view.read(cx).resources.error.clone());
            dialog
                .overlay(false)
                .title(crate::i18n::text("Delete resource?"))
                .child(name.clone())
                .when_some(error, |dialog, error| {
                    dialog.child(div().text_color(theme.danger).child(error))
                })
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap(ui::space().sm)
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "resource-delete-cancel",
                                    crate::i18n::text("Cancel"),
                                    None,
                                    true,
                                    cx,
                                )
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            ButtonStyle::Destructive
                                .button(
                                    "resource-delete-confirm",
                                    crate::i18n::text("Delete"),
                                    Some(Icon::Trash),
                                    true,
                                    cx,
                                )
                                .on_click(move |_, window, cx| {
                                    let deleted = view
                                        .update(cx, |this, cx| {
                                            if this.project_epoch != epoch {
                                                return false;
                                            }
                                            this.remove_resource(id, cx)
                                        })
                                        .unwrap_or(false);
                                    if deleted {
                                        window.close_dialog(cx);
                                    } else {
                                        window.refresh();
                                    }
                                }),
                        ),
                )
        });
    }

    pub(in crate::app) fn new_resource(
        &mut self,
        _: &NewResource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (window.root::<gpui_kit::base::Root>().flatten().is_some()
            && window.has_active_dialog(cx))
            || self.documents.confirm_link.is_some()
        {
            return;
        }
        self.navigate_resource(ResourceNavigation::New(None), window, cx);
    }

    pub(in crate::app) fn remove_resource(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        if !self.save_resource_document(cx) {
            return false;
        }
        let mut store = self.resources.store.clone();
        let Some(index) = store.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        let removed = store.entries.remove(index);
        if !self.store_resources(store, cx) {
            return false;
        }
        if self.resources.selected == Some(id) {
            self.resources.selected = None;
            self.resources.detail_open = false;
        }
        if removed.kind != ResourceKind::Credential {
            self.resources.deleted = Some((removed, index));
            self.deleted("Deleted resource", Undo::Resource, cx);
        }
        true
    }

    pub(in crate::app) fn resource_undo_label(&self) -> Option<&'static str> {
        self.resources
            .deleted
            .as_ref()
            .map(|(resource, _)| match resource.kind {
                ResourceKind::Guide => "Undo delete guide",
                ResourceKind::Variable => "Undo delete variable",
                ResourceKind::Credential => unreachable!("credentials are not retained for undo"),
            })
    }

    pub(in crate::app) fn undo_resource_delete(&mut self, cx: &mut Context<Self>) {
        if !self.save_resource_document(cx) {
            return;
        }
        let Some((mut resource, index)) = self.resources.deleted.clone() else {
            return;
        };
        let mut store = self.resources.store.clone();
        if store.get(&resource.name).is_some() {
            self.report_failure("A resource with this name already exists", cx);
            return;
        }
        // Deleting the highest ID permits a subsequent addition to reuse it.
        if store.entries.iter().any(|entry| entry.id == resource.id) {
            let Some(id) = store
                .entries
                .iter()
                .map(|entry| entry.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
            else {
                self.report_failure("Resource IDs are exhausted", cx);
                return;
            };
            resource.id = id;
        }
        let id = resource.id;
        store
            .entries
            .insert(index.min(store.entries.len()), resource);
        if !self.store_resources(store, cx) {
            return;
        }
        self.resources.deleted = None;
        if !self.resources.editing {
            self.resources.selected = Some(id);
            self.resources.detail_open = false;
        }
        if self.transient.as_ref().and_then(|notice| notice.undo) == Some(Undo::Resource) {
            self.clear_notice(cx);
        }
        cx.notify();
    }
    #[cfg(feature = "snapshot")]
    pub(in crate::app) fn mark_snapshot_resource_dirty(&mut self, cx: &mut Context<Self>) {
        self.resources.description.update(cx, |editor, cx| {
            editor.set_text("Updated sign-in instructions", cx)
        });
    }
    #[cfg(feature = "snapshot")]
    pub(in crate::app) fn show_snapshot_resource(&mut self, id: u64, cx: &mut Context<Self>) {
        self.resources.editing = false;
        self.restore_resource_position(
            crate::session::ResourcesPosition {
                selected: Some(id),
                detail_open: true,
                ..Default::default()
            },
            cx,
        );
    }
}
