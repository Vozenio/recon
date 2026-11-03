use super::*;

impl Workspace {
    pub(super) fn text_field_editor(&self, field: TextField) -> Option<Entity<Editor>> {
        match field {
            TextField::Input => self
                .context_menu
                .as_ref()
                .and_then(|menu| menu.editor.clone()),
            TextField::Decoder(super::Pane::Request) => Some(self.decoder.input.clone()),
            TextField::Decoder(super::Pane::Response) => Some(self.decoder.output.clone()),
            TextField::Target(pane) => {
                Some(self.host_editor(super::message_host::Host::Target, pane))
            }
            #[cfg(feature = "snapshot")]
            TextField::Description => self.findings.editor.as_ref().map(|e| e.description.clone()),
            TextField::Evidence(pane) => {
                Some(super::message_host::Host::Evidence).map(|host| self.host_editor(host, pane))
            }
        }
    }
    pub(super) fn text_menu_entries(&self, field: TextField, cx: &App) -> Vec<Option<MenuEntry>> {
        let mut entries = self.edit_menu_entries(field, cx);
        if let TextField::Decoder(pane) = field {
            entries.push(None);
            entries.extend(self.request_row_entries(super::RowRef::Decoder(pane), cx));
        }
        entries
    }
    fn edit_menu_entries(&self, field: TextField, cx: &App) -> Vec<Option<MenuEntry>> {
        let editable = self
            .text_field_editor(field)
            .is_some_and(|editor| editor.read(cx).editable);
        let entry = |label: &'static str, shortcut: &'static str, op| {
            Some(MenuEntry::new(
                label,
                shortcut,
                MenuCommand::Edit(op, field),
            ))
        };
        if editable {
            vec![
                entry("Cut", "⌘X", EditOp::Cut),
                entry("Copy", "⌘C", EditOp::Copy),
                entry("Paste", "⌘V", EditOp::Paste),
                None,
                entry("Select all", "⌘A", EditOp::SelectAll),
            ]
        } else {
            vec![
                entry("Copy", "⌘C", EditOp::Copy),
                entry("Select all", "⌘A", EditOp::SelectAll),
            ]
        }
    }
    pub(super) fn edit_is_enabled(&self, op: EditOp, field: TextField, cx: &App) -> bool {
        let Some(editor) = self.text_field_editor(field) else {
            return false;
        };
        let editor = editor.read(cx);
        let selected = !editor.selection().is_empty();
        match op {
            EditOp::Cut => editor.editable && selected,
            EditOp::Copy => selected,
            EditOp::Paste => {
                editor.editable
                    && cx
                        .read_from_clipboard()
                        .and_then(|item| item.text())
                        .is_some()
            }
            EditOp::SelectAll => !editor.text().is_empty(),
        }
    }
    pub(super) fn run_editor_edit(
        &mut self,
        op: EditOp,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = editor.read(cx);
        if matches!(op, EditOp::Paste | EditOp::Cut) && !state.editable {
            return;
        }
        self.close_context_menu(cx);
        editor.update(cx, |editor, cx| match op {
            EditOp::Cut => editor.cut(&crate::editor::Cut, window, cx),
            EditOp::Copy => editor.copy(&crate::editor::Copy, window, cx),
            EditOp::Paste => editor.paste(&crate::editor::Paste, window, cx),
            EditOp::SelectAll => editor.select_all(&crate::editor::SelectAll, window, cx),
        });
        self.restore_focus = Some(editor.read(cx).focus_handle.clone());
        cx.notify();
    }
    pub(super) fn run_edit(
        &mut self,
        op: EditOp,
        field: TextField,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.text_field_editor(field) else {
            return;
        };
        self.run_editor_edit(op, editor, window, cx);
    }
}
