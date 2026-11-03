use super::*;
/// How many recent projects the switcher lists before New project and Manage projects.
const PROJECT_SWITCHER_RECENT: usize = 8;
impl Workspace {
    /// Message actions share labels and shortcuts; each surface supplies its own commands and order.
    pub(super) fn message_menu_entries<const N: usize>(
        &self,
        target: MenuTarget,
        commands: [Option<MenuCommand>; N],
    ) -> Vec<Option<MenuEntry>> {
        use MenuCommand::*;
        let rows = match target {
            MenuTarget::History(which) => self.menu_target_count(which),
            _ => 1,
        };
        commands
            .into_iter()
            .map(|command| {
                command.map(|command| {
                    let (label, shortcut) = match command {
                        Edit(EditOp::Copy, _) | CopySelection => ("Copy selection", "⌘C"),
                        Edit(EditOp::SelectAll, _) => ("Select all", "⌘A"),
                        Find(_) | TargetFind(_) => ("Find", "⌘F"),
                        TargetToLogger => ("View in Logger", ""),
                        RequestToRepeater | RowToRepeater(_) => {
                            ("Send to Repeater", if rows > 1 { "" } else { "⌘R" })
                        }
                        TargetToRepeater | HeldToRepeater | EvidenceToRepeater => {
                            ("Send to Repeater", "")
                        }
                        RequestToComparer | ResponseToComparer | RowToComparer(_)
                        | HeldToComparer | EvidenceToComparer => ("Send to Comparer", ""),
                        HeldToIntruder | RequestToIntruder | RowToIntruder(_)
                        | EvidenceToIntruder => ("Send to Intruder", ""),
                        ToDecoder(_) => ("Send to Decoder", ""),
                        RowToFinding(_) | TabToFinding => ("Add to Findings", ""),
                        RowToScope(_) => ("Add host to scope", ""),
                        CopyAsCurl => ("Copy as curl", "⌘⇧C"),
                        RowAsCurl(_) | HeldAsCurl | EvidenceAsCurl => ("Copy as curl", ""),
                        RowUrl(_) | HeldUrl | EvidenceUrl => ("Copy URL", ""),
                        RowDelete(_) => ("Delete", ""),
                        ClearHistory(_) => ("Clear", ""),
                        HeldForward => ("Forward", ""),
                        HeldDrop => ("Drop", ""),
                        Send => ("Send", "⌘↵"),
                        Format => ("Format body", "⌘⇧F"),
                        Minify => ("Minify body", ""),
                        ToggleWrap(Pane::Request) => ("Wrap", "⌥⌘R"),
                        ToggleWrap(Pane::Response) => ("Wrap", "⌥⌘⇧R"),
                        AddHeader => ("Add header", ""),
                        ChangeMethod => ("Change method", "⌃⌘M"),
                        PasteFromCurl => ("Paste from curl", ""),
                        CopyBody => ("Copy body", ""),
                        SaveResponse => ("Save response", "⌘S"),
                        FollowRedirect => ("Follow redirection", "⌃⌘R"),
                        Show(ResponseView::Pretty) => ("Show pretty", ""),
                        Show(ResponseView::Raw) => ("Show raw", ""),
                        Show(ResponseView::Headers) => ("Show headers", ""),
                        Show(ResponseView::Body) => ("Show body", ""),
                        EvidenceRename => ("Rename evidence", ""),
                        _ => unreachable!("not a message menu command"),
                    };
                    let label = match command {
                        RowToRepeater(_) | RowToFinding(_) | RowAsCurl(_) | RowUrl(_)
                        | RowDelete(_) => multiselect::counted(label, rows),
                        _ => label.to_owned(),
                    };
                    MenuEntry::new(label, shortcut, command)
                })
            })
            .collect()
    }
    pub(super) fn menu_entries(&self, target: MenuTarget, cx: &App) -> Vec<Option<MenuEntry>> {
        let mut entries = match target {
            MenuTarget::TargetMessage(pane) => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::Edit(EditOp::Copy, TextField::Target(pane))),
                    Some(MenuCommand::Edit(
                        EditOp::SelectAll,
                        TextField::Target(pane),
                    )),
                    Some(MenuCommand::TargetFind(pane)),
                    None,
                    Some(MenuCommand::TargetToLogger),
                    (pane == Pane::Request).then_some(MenuCommand::TargetToRepeater),
                    Some(MenuCommand::ToDecoder(target)),
                ],
            ),
            MenuTarget::LocalTool(index) => {
                let available = self
                    .settings
                    .mcp
                    .tools
                    .get(index)
                    .is_some_and(|tool| self.tool_catalog().local(&tool.name).is_some());
                vec![
                    Some(MenuEntry::new(
                        if available {
                            "Disable in project"
                        } else {
                            "Enable in project"
                        },
                        "",
                        MenuCommand::LocalToolToggle(index),
                    )),
                    None,
                    Some(MenuEntry::new(
                        "Delete globally",
                        "",
                        MenuCommand::LocalToolDelete(index),
                    )),
                ]
            }
            MenuTarget::ResourceNew => [
                ("Instructions", crate::resource::ResourceKind::Guide),
                ("Variable", crate::resource::ResourceKind::Variable),
                ("Secret", crate::resource::ResourceKind::Credential),
            ]
            .into_iter()
            .map(|(label, kind)| Some(MenuEntry::new(label, "", MenuCommand::ResourceNew(kind))))
            .collect(),
            MenuTarget::ResourceTypes => ["All", "Guides", "Variables", "Credentials"]
                .into_iter()
                .enumerate()
                .map(|(index, label)| {
                    Some(MenuEntry::new(
                        label,
                        "",
                        MenuCommand::ResourceFilterType(index),
                    ))
                })
                .collect(),
            MenuTarget::FindingsStatuses => self
                .finding_status_filter_labels(cx)
                .into_iter()
                .enumerate()
                .map(|(index, label)| {
                    Some(MenuEntry::new(
                        label,
                        "",
                        MenuCommand::FindingsFilterStatus(index),
                    ))
                })
                .collect(),
            MenuTarget::FindingsProjects => self
                .finding_project_choices()
                .into_iter()
                .enumerate()
                .map(|(index, (_, name))| {
                    Some(MenuEntry::new(
                        name,
                        "",
                        MenuCommand::FindingsFilterProject(index),
                    ))
                })
                .collect(),
            MenuTarget::FindingsActions => vec![
                Some(MenuEntry::new(
                    "Scan traffic",
                    "",
                    MenuCommand::ScanFindings,
                )),
                Some(MenuEntry::new(
                    "Export report",
                    "",
                    MenuCommand::ExportFindings,
                )),
            ],
            MenuTarget::ResourceFilters => ["All states", "Available", "Expired", "Needs input"]
                .into_iter()
                .enumerate()
                .map(|(index, label)| {
                    Some(MenuEntry::new(
                        label,
                        "",
                        MenuCommand::ResourceFilterState(index),
                    ))
                })
                .collect(),
            MenuTarget::ToolFilters => vec![Some(MenuEntry::new(
                "Enabled only",
                "",
                MenuCommand::ToolsEnabledOnly,
            ))],
            MenuTarget::ToolSets => crate::mcp::tools::BuiltinToolSet::ALL
                .into_iter()
                .map(|preset| {
                    Some(MenuEntry::new(
                        preset.label(),
                        "",
                        MenuCommand::ToolsApplySet(preset),
                    ))
                })
                .collect(),
            MenuTarget::Resource(id) => {
                let copy_label = self
                    .resources
                    .store
                    .entries
                    .iter()
                    .find(|resource| resource.id == id)
                    .filter(|resource| resource.kind == crate::resource::ResourceKind::Credential)
                    .map_or("Copy content", |_| "Copy secret value");
                vec![
                    Some(MenuEntry::new("Edit", "", MenuCommand::ResourceEdit(id))),
                    None,
                    Some(MenuEntry::new(
                        "Copy name",
                        "",
                        MenuCommand::ResourceCopyName(id),
                    )),
                    Some(MenuEntry::new(
                        copy_label,
                        "",
                        MenuCommand::ResourceCopyContent(id),
                    )),
                    Some(MenuEntry::new(
                        "Copy reference",
                        "",
                        MenuCommand::ResourceCopyReference(id),
                    )),
                    Some(MenuEntry::new(
                        "Copy for Agent",
                        "",
                        MenuCommand::ResourceCopyForAgent(id),
                    )),
                    None,
                    Some(MenuEntry::new(
                        "Delete",
                        "",
                        MenuCommand::ResourceDelete(id),
                    )),
                ]
            }
            MenuTarget::McpMessage(pane) => {
                let title = match (self.mcp.http, pane) {
                    (true, Pane::Request) => "Copy request",
                    (true, Pane::Response) => "Copy response",
                    (false, Pane::Request) => "Copy arguments",
                    (false, Pane::Response) => "Copy result",
                };
                let mut entries = vec![Some(MenuEntry::new(
                    title,
                    "",
                    MenuCommand::CopyMcpMessage(pane),
                ))];
                if self.mcp.page == McpPage::Context
                    && let Some(id) = self.mcp.selected_context
                {
                    entries.extend(self.menu_entries(MenuTarget::AgentContext(id), cx));
                }
                entries
            }
            MenuTarget::ToolResult => vec![Some(MenuEntry::new(
                "Copy output",
                "",
                MenuCommand::CopyToolResult,
            ))],
            MenuTarget::AgentContext(id) => vec![
                Some(MenuEntry::new(
                    rust_i18n::t!("ui.context.copy_instruction").to_string(),
                    "",
                    MenuCommand::CopyContextInstruction(id),
                )),
                Some(MenuEntry::new(
                    rust_i18n::t!("ui.context.copy_reference").to_string(),
                    "",
                    MenuCommand::CopyContextReference(id),
                )),
                Some(MenuEntry::new(
                    rust_i18n::t!("ui.context.copy_full").to_string(),
                    "",
                    MenuCommand::CopyAgentContext(id),
                )),
            ],

            MenuTarget::ForwardBatch | MenuTarget::DropBatch => {
                let (label, command) = if target == MenuTarget::ForwardBatch {
                    ("Forward all", MenuCommand::ForwardAllHeld)
                } else {
                    ("Drop all", MenuCommand::DropAllHeld)
                };
                vec![Some(MenuEntry {
                    shortcut: Some(items(self.held_count()).into()),
                    ..MenuEntry::new(label, "", command)
                })]
            }
            MenuTarget::Tab(index) => {
                let coloured = self
                    .repeater
                    .tabs
                    .get(index)
                    .and_then(|tab| tab.colour)
                    .is_some();
                let mut entries = vec![
                    Some(MenuEntry::new("Rename", "", MenuCommand::RenameTab(index))),
                    None,
                ];
                for (colour, label) in TabColour::ALL {
                    entries.push(Some(
                        MenuEntry::new(label, "", MenuCommand::ColourTab(index, Some(colour)))
                            .with_swatch(colour),
                    ));
                }
                if coloured {
                    entries.push(Some(MenuEntry::new(
                        "No colour",
                        "",
                        MenuCommand::ColourTab(index, None),
                    )));
                }
                entries.push(None);
                entries.push(Some(MenuEntry::new(
                    "Close",
                    "⌘W",
                    MenuCommand::CloseOneTab(index),
                )));
                entries.push(Some(MenuEntry::new(
                    "Close others",
                    "",
                    MenuCommand::CloseOtherTabs(index),
                )));
                entries
            }
            MenuTarget::ProjectSwitcher => {
                let current = self.current_project.id().map(str::to_owned);
                let mut entries: Vec<Option<MenuEntry>> = self
                    .projects
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(_, meta)| !meta.archived)
                    .filter(|(_, meta)| current.as_deref() != Some(meta.id.as_str()))
                    .take(PROJECT_SWITCHER_RECENT)
                    .map(|(index, meta)| {
                        Some(MenuEntry::new(
                            meta.name.clone(),
                            "",
                            MenuCommand::ProjectOpen(index),
                        ))
                    })
                    .collect();
                if !entries.is_empty() {
                    entries.push(None);
                }
                entries.push(Some(MenuEntry::new(
                    "New project",
                    "",
                    MenuCommand::ProjectNew,
                )));
                entries.push(Some(MenuEntry::new(
                    "Manage projects",
                    "",
                    MenuCommand::ProjectManage,
                )));
                entries
            }
            MenuTarget::AllTabs => {
                let mut entries: Vec<Option<MenuEntry>> = (0..self.repeater.tabs.len())
                    .map(|index| {
                        let request =
                            derive_tab_label(self.repeater.tabs[index].request.read(cx).text());
                        // A named tab shows its name, an unnamed one its request; the number stays
                        // at the right so repeated requests can still be told apart.
                        let label = match &self.repeater.tabs[index].name {
                            Some(name) if !name.is_empty() => name.to_string(),
                            _ => request,
                        };
                        Some(
                            MenuEntry::new(label, "", MenuCommand::ShowTab(index))
                                .numbered(index + 1),
                        )
                    })
                    .collect();
                entries.push(None);
                entries.push(Some(MenuEntry::new(
                    "Close other tabs",
                    "",
                    MenuCommand::CloseOtherTabs(self.repeater.active),
                )));
                entries
            }
            MenuTarget::History(which) => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::RowToRepeater(which)),
                    Some(MenuCommand::RowToComparer(which)),
                    Some(MenuCommand::RowToIntruder(which)),
                    Some(MenuCommand::RowToFinding(which)),
                    Some(MenuCommand::RowToScope(which)),
                    None,
                    Some(MenuCommand::RowAsCurl(which)),
                    Some(MenuCommand::RowUrl(which)),
                    None,
                    Some(MenuCommand::RowDelete(which)),
                    Some(MenuCommand::ClearHistory(which)),
                ],
            ),
            MenuTarget::HistoryActions(which) => vec![
                Some(MenuEntry::new("Export HAR", "", MenuCommand::ExportHistory)),
                None,
                Some(MenuEntry::new(
                    "Clear",
                    "",
                    MenuCommand::ClearHistory(which),
                )),
            ],
            MenuTarget::Project(index) => {
                let archived = self
                    .projects
                    .list
                    .get(index)
                    .is_some_and(|meta| meta.archived);
                vec![
                    Some(MenuEntry::new(
                        "Rename",
                        "",
                        MenuCommand::ProjectRename(index),
                    )),
                    Some(MenuEntry::new(
                        "Duplicate",
                        "",
                        MenuCommand::ProjectDuplicate(index),
                    )),
                    Some(MenuEntry::new(
                        if archived { "Unarchive" } else { "Archive" },
                        "",
                        MenuCommand::ProjectArchive(index),
                    )),
                    None,
                    Some(MenuEntry::new(
                        "Delete…",
                        "",
                        MenuCommand::ProjectDelete(index),
                    )),
                ]
            }
            MenuTarget::Held => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::HeldForward),
                    Some(MenuCommand::HeldDrop),
                    None,
                    Some(MenuCommand::HeldToRepeater),
                    Some(MenuCommand::HeldToComparer),
                    Some(MenuCommand::HeldToIntruder),
                    Some(MenuCommand::ToDecoder(target)),
                    None,
                    Some(MenuCommand::HeldAsCurl),
                    Some(MenuCommand::HeldUrl),
                ],
            ),
            MenuTarget::Finding(id) => self.finding_menu_entries(id),
            MenuTarget::FindingsList => self.findings_undo_menu_entries(),
            MenuTarget::Text(field) => self.text_menu_entries(field, cx),
            MenuTarget::Evidence(pane) => self.evidence_menu_entries(pane),
            MenuTarget::RequestRow(row) => self.request_row_entries(row, cx),
            MenuTarget::FindingPicker => self.finding_picker_entries(),
            MenuTarget::TargetHost => self.target_host_entries(),
            MenuTarget::IntruderResult => {
                use super::IntruderAction::*;
                vec![
                    Some(MenuEntry::new(
                        "Send to Repeater",
                        "",
                        MenuCommand::Intruder(SendToRepeater),
                    )),
                    Some(MenuEntry::new(
                        "Add to Findings",
                        "",
                        MenuCommand::Intruder(AddToFindings),
                    )),
                    Some(MenuEntry::new(
                        "Copy response",
                        "",
                        MenuCommand::Intruder(CopyResponse),
                    )),
                    None,
                    Some(MenuEntry::new(
                        "Pin baseline",
                        "",
                        MenuCommand::Intruder(PinBaseline),
                    )),
                    Some(MenuEntry::new(
                        "Compare with baseline",
                        "",
                        MenuCommand::Intruder(CompareBaseline),
                    )),
                    Some(MenuEntry::new(
                        "Show request",
                        "",
                        MenuCommand::Intruder(ShowRequest),
                    )),
                ]
            }
            MenuTarget::HistoryPane(which, _) => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::RowToRepeater(which)),
                    Some(MenuCommand::RowToIntruder(which)),
                    Some(MenuCommand::ToDecoder(target)),
                    Some(MenuCommand::RowToFinding(which)),
                    Some(MenuCommand::RowToScope(which)),
                    None,
                    Some(MenuCommand::RowAsCurl(which)),
                    Some(MenuCommand::RowUrl(which)),
                    None,
                    Some(MenuCommand::RowDelete(which)),
                    Some(MenuCommand::ClearHistory(which)),
                ],
            ),
            MenuTarget::Pane(Pane::Request) => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::Send),
                    None,
                    Some(MenuCommand::Format),
                    Some(MenuCommand::Minify),
                    Some(MenuCommand::ToggleWrap(Pane::Request)),
                    Some(MenuCommand::AddHeader),
                    Some(MenuCommand::ChangeMethod),
                    None,
                    Some(MenuCommand::CopyAsCurl),
                    Some(MenuCommand::PasteFromCurl),
                    Some(MenuCommand::RequestToRepeater),
                    Some(MenuCommand::RequestToComparer),
                    Some(MenuCommand::RequestToIntruder),
                    Some(MenuCommand::ToDecoder(target)),
                    Some(MenuCommand::TabToFinding),
                    Some(MenuCommand::Find(Pane::Request)),
                ],
            ),
            MenuTarget::Pane(Pane::Response) => self.message_menu_entries(
                target,
                [
                    Some(MenuCommand::CopySelection),
                    Some(MenuCommand::CopyBody),
                    Some(MenuCommand::SaveResponse),
                    Some(MenuCommand::ToggleWrap(Pane::Response)),
                    None,
                    Some(MenuCommand::FollowRedirect),
                    None,
                    Some(MenuCommand::Show(ResponseView::Pretty)),
                    Some(MenuCommand::Show(ResponseView::Raw)),
                    Some(MenuCommand::Show(ResponseView::Headers)),
                    Some(MenuCommand::Show(ResponseView::Body)),
                    None,
                    Some(MenuCommand::ResponseToComparer),
                    Some(MenuCommand::ToDecoder(target)),
                    Some(MenuCommand::TabToFinding),
                    Some(MenuCommand::Find(Pane::Response)),
                ],
            ),
        };
        if self.comparison_message(target, cx).is_some() {
            entries.retain(|entry| {
                !entry.as_ref().is_some_and(|entry| {
                    matches!(
                        entry.command,
                        MenuCommand::RequestToComparer
                            | MenuCommand::ResponseToComparer
                            | MenuCommand::RowToComparer(_)
                            | MenuCommand::EvidenceToComparer
                    )
                })
            });
            entries.push(None);
            for slot in 0..2 {
                entries.push(Some(MenuEntry::new(
                    rust_i18n::t!(if slot == 0 {
                        "ui.comparer.side_a"
                    } else {
                        "ui.comparer.side_b"
                    })
                    .to_string(),
                    "",
                    MenuCommand::CompareMessage(target, slot),
                )));
            }
        }
        if matches!(
            target,
            MenuTarget::History(_)
                | MenuTarget::HistoryPane(_, _)
                | MenuTarget::Pane(_)
                | MenuTarget::Held
                | MenuTarget::Evidence(_)
        ) {
            entries.push(None);
            entries.push(Some(MenuEntry::new(
                rust_i18n::t!("ui.context.share").to_string(),
                "",
                MenuCommand::ShareWithAgent(target),
            )));
        }
        entries
    }
}
