#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");
mod agent_context;
mod app;
mod assets;
mod attack;
mod cli;
mod codec;
mod content_hash;
mod diff;
mod editor;
mod events;
mod finding;
mod format;
mod guard;
mod har;
mod i18n;
mod identity;
mod inspect;
mod local_tool;
mod logger;
mod mcp;
mod net;
mod oob;
mod passive;
mod paths;
mod platform;
mod project;
mod proxy;
mod query;
mod request_fields;
mod resource;
mod samples;
mod scope;
mod session;
mod settings;
mod shared_library;
mod sitemap;
mod socket_log;
mod theme;
mod ui;
mod updater;
mod websocket;
mod websocket_client;
mod wire;
use crate::app::{self as rp, Workspace};
use crate::assets::Assets;
use crate::theme::{FontCatalog, Theme, Typography};
use gpui_kit::{
    App, Bounds, KeyBinding, Menu, MenuItem, OsAction, TitlebarOptions, WindowBounds,
    WindowOptions, actions, point, prelude::*, px, size,
};
use std::sync::Arc;
actions!(recon, [Quit, Hide, HideOthers, SaveWorkspace]);
actions!(recon, [FocusNext, FocusPrev]);
#[derive(Clone, Copy, Default)]
pub struct MenuState {
    pub undo_label: Option<&'static str>,
    pub sidebar_open: bool,
    pub layout: crate::settings::Layout,
    pub translucent: bool,
    pub request_wrapped: bool,
    pub response_wrapped: bool,
    pub follow_redirects: bool,
    pub find_case: bool,
    pub find_word: bool,
    pub proxy_on: bool,
    pub intercept_enabled: bool,
}
fn toggle_title(on: bool, hide: &'static str, show: &'static str) -> String {
    crate::i18n::text(if on { hide } else { show })
}
pub fn app_menus(state: MenuState) -> Vec<Menu> {
    let menus = vec![
        Menu {
            disabled: false,
            name: "Recon".into(),
            items: vec![
                MenuItem::action(crate::i18n::text("About Recon"), rp::About),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Settings"), rp::OpenSettings),
                MenuItem::action(crate::i18n::text("Close Settings"), rp::CloseSettings),
                MenuItem::separator(),
                MenuItem::action(
                    crate::i18n::text("Regenerate MCP Token"),
                    rp::RegenerateMcpToken,
                ),
                MenuItem::separator(),
                MenuItem::os_submenu(
                    crate::i18n::text("Services"),
                    gpui_kit::SystemMenuType::Services,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Hide Recon"), Hide),
                MenuItem::action(crate::i18n::text("Hide Others"), HideOthers),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Quit Recon"), Quit),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("File").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("New resource"), rp::NewResource),
                MenuItem::action(crate::i18n::text("New finding"), rp::NewFinding),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("New Tab"), rp::NewTab),
                MenuItem::action(crate::i18n::text("Close Tab"), rp::CloseTab),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Save workspace"), SaveWorkspace),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Reopen Closed Tab"), rp::ReopenTab),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Rename Tab"), rp::RenameTab),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Clear Logger"), rp::ClearLog),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Export HAR"), rp::ExportHar),
                MenuItem::action(
                    crate::i18n::text("Export Findings Report"),
                    rp::ExportFindingsReport,
                ),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Edit").into(),
            items: vec![
                MenuItem::os_action(
                    crate::i18n::text(state.undo_label.unwrap_or("Undo")),
                    gpui_kit::base::input::Undo,
                    OsAction::Undo,
                ),
                MenuItem::os_action(
                    crate::i18n::text("Redo"),
                    gpui_kit::base::input::Redo,
                    OsAction::Redo,
                ),
                MenuItem::separator(),
                MenuItem::os_action(
                    crate::i18n::text("Cut"),
                    gpui_kit::base::input::Cut,
                    OsAction::Cut,
                ),
                MenuItem::os_action(
                    crate::i18n::text("Copy"),
                    gpui_kit::base::input::Copy,
                    OsAction::Copy,
                ),
                MenuItem::os_action(
                    crate::i18n::text("Paste"),
                    gpui_kit::base::input::Paste,
                    OsAction::Paste,
                ),
                MenuItem::os_action(
                    crate::i18n::text("Select All"),
                    gpui_kit::base::input::SelectAll,
                    OsAction::SelectAll,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Find"), rp::Find),
                MenuItem::action(crate::i18n::text("Find Next"), rp::FindNext),
                MenuItem::action(crate::i18n::text("Find Previous"), rp::FindPrevious),
                MenuItem::action(
                    toggle_title(state.find_case, "Ignore Case", "Match Case"),
                    rp::ToggleFindCase,
                ),
                MenuItem::action(
                    toggle_title(
                        state.find_word,
                        "Match Any Part of a Word",
                        "Match Whole Word",
                    ),
                    rp::ToggleFindWord,
                ),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Request").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("Send"), rp::Send),
                MenuItem::action(crate::i18n::text("Cancel"), rp::Cancel),
                MenuItem::separator(),
                MenuItem::action(
                    toggle_title(
                        state.follow_redirects,
                        "Do Not Follow Redirects",
                        "Follow Redirects",
                    ),
                    rp::ToggleFollowRedirects,
                ),
                MenuItem::action(crate::i18n::text("Follow Redirection"), rp::FollowRedirect),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Format Body"), rp::FormatRequest),
                MenuItem::action(crate::i18n::text("Minify Body"), rp::MinifyRequest),
                MenuItem::action(crate::i18n::text("Add Header"), rp::AddHeader),
                MenuItem::action(crate::i18n::text("Change Method"), rp::ChangeMethod),
                MenuItem::action(crate::i18n::text("Edit Target"), rp::EditTarget),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Copy as curl"), rp::CopyAsCurl),
                MenuItem::action(crate::i18n::text("Paste from curl"), rp::PasteFromCurl),
                MenuItem::action(
                    crate::i18n::text("Copy Response Body"),
                    rp::CopyResponseBody,
                ),
                MenuItem::action(crate::i18n::text("Save Response"), rp::SaveResponse),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Previous in History"), rp::HistoryBack),
                MenuItem::action(crate::i18n::text("Next in History"), rp::HistoryForward),
                MenuItem::action(
                    crate::i18n::text("Save evidence"),
                    rp::CaptureRepeaterEvidence,
                ),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Convert").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("URL Encode"), rp::UrlEncodeSelection),
                MenuItem::action(crate::i18n::text("URL Decode"), rp::UrlDecodeSelection),
                MenuItem::separator(),
                MenuItem::action(
                    crate::i18n::text("Base64 Encode"),
                    rp::Base64EncodeSelection,
                ),
                MenuItem::action(
                    crate::i18n::text("Base64 Decode"),
                    rp::Base64DecodeSelection,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("HTML Encode"), rp::HtmlEncodeSelection),
                MenuItem::action(crate::i18n::text("HTML Decode"), rp::HtmlDecodeSelection),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Proxy").into(),
            items: vec![
                MenuItem::action(
                    toggle_title(state.proxy_on, "Turn Proxy Off", "Turn Proxy On"),
                    rp::ToggleProxy,
                ),
                MenuItem::separator(),
                MenuItem::action(
                    toggle_title(
                        state.intercept_enabled,
                        "Turn Intercept Off",
                        "Turn Intercept On",
                    ),
                    rp::ToggleIntercept,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Forward"), rp::ForwardHeld),
                MenuItem::action(crate::i18n::text("Drop"), rp::DropHeld),
                MenuItem::separator(),
                MenuItem::action(
                    crate::i18n::text("Clear Proxy History"),
                    rp::ClearProxyHistory,
                ),
                MenuItem::separator(),
                MenuItem::action(
                    crate::i18n::text("Save Root Certificate"),
                    rp::SaveRootCertificate,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Reset Proxy Settings"), rp::ResetProxy),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("View").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("Command Palette"), rp::TogglePalette),
                MenuItem::separator(),
                MenuItem::action(
                    toggle_title(state.sidebar_open, "Hide Sidebar", "Show Sidebar"),
                    rp::ToggleSidebar,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Side by Side"), rp::LayoutSideBySide)
                    .checked(state.layout == crate::settings::Layout::Columns),
                MenuItem::action(crate::i18n::text("Stacked"), rp::LayoutStacked)
                    .checked(state.layout == crate::settings::Layout::Rows),
                MenuItem::action(crate::i18n::text("Tabs"), rp::LayoutTabs)
                    .checked(state.layout == crate::settings::Layout::Tabs),
                MenuItem::separator(),
                MenuItem::action(
                    toggle_title(
                        state.translucent,
                        "Use Opaque Background",
                        "Use Translucent Background",
                    ),
                    rp::ToggleTranslucent,
                ),
                MenuItem::action(crate::i18n::text("Even Split"), rp::ResetSplit),
                MenuItem::separator(),
                MenuItem::action(
                    toggle_title(state.request_wrapped, "Unwrap Request", "Wrap Request"),
                    rp::ToggleRequestWrap,
                ),
                MenuItem::action(
                    toggle_title(state.response_wrapped, "Unwrap Response", "Wrap Response"),
                    rp::ToggleResponseWrap,
                ),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Send to Repeater"), rp::SendToRepeater),
                MenuItem::separator(),
                MenuItem::action(
                    crate::i18n::text("Previous difference"),
                    rp::ComparePreviousDifference,
                ),
                MenuItem::action(
                    crate::i18n::text("Next difference"),
                    rp::CompareNextDifference,
                ),
                MenuItem::action(
                    crate::i18n::text("Only differences"),
                    rp::CompareToggleDifferences,
                ),
                MenuItem::action(crate::i18n::text("Pin baseline"), rp::CompareToggleBaseline),
                MenuItem::action(crate::i18n::text("Ignore rules"), rp::CompareToggleRules),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Next Tab"), rp::NextTab),
                MenuItem::action(crate::i18n::text("Previous Tab"), rp::PreviousTab),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Go").into(),
            items: rp::tool_slots()
                .into_iter()
                .map(|tool| MenuItem::action(crate::i18n::text(tool.label()), rp::SelectTool(tool)))
                .chain([
                    MenuItem::separator(),
                    MenuItem::action(crate::i18n::text("MCP"), rp::OpenMcp),
                    MenuItem::action(crate::i18n::text("Projects"), rp::OpenProjects),
                ])
                .collect(),
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Window").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("Minimize"), rp::Minimize),
                MenuItem::action(crate::i18n::text("Zoom"), rp::Zoom),
            ],
        },
        Menu {
            disabled: false,
            name: crate::i18n::text("Help").into(),
            items: vec![
                MenuItem::action(crate::i18n::text("Check for Updates…"), rp::CheckForUpdates),
                MenuItem::action(crate::i18n::text("Release Notes"), rp::ReleaseNotes),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("Documentation"), rp::OpenDocumentation),
                MenuItem::action(crate::i18n::text("Keyboard Shortcuts"), rp::ShowShortcuts),
                MenuItem::action(crate::i18n::text("Report an Issue…"), rp::SendFeedback),
                MenuItem::separator(),
                MenuItem::action(crate::i18n::text("About Recon"), rp::About),
            ],
        },
    ];
    #[cfg(windows)]
    let menus = {
        let mut menus = menus;
        menus[0].items.retain(|item| match item {
            MenuItem::SystemMenu(_) => false,
            MenuItem::Action { action, .. } => {
                !action.as_any().is::<Hide>() && !action.as_any().is::<HideOthers>()
            }
            _ => true,
        });
        // Removing macOS-only commands must not leave empty sections.
        menus[0].items.dedup_by(|right, left| {
            matches!(right, MenuItem::Separator) && matches!(left, MenuItem::Separator)
        });
        menus
    };
    menus
}
fn bind_focus_traversal(cx: &mut App) {
    cx.on_action(|_: &FocusNext, cx: &mut App| move_focus(cx, true));
    cx.on_action(|_: &FocusPrev, cx: &mut App| move_focus(cx, false));
}
fn move_focus(cx: &mut App, forward: bool) {
    let Some(window) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    else {
        return;
    };
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                if let Some(panel) = gpui_kit::base::active_focus_trap(window, cx) {
                    crate::ui::cycle_focus_within(&panel, forward, window, cx);
                } else if forward {
                    window.focus_next(cx);
                } else {
                    window.focus_prev(cx);
                }
            })
            .ok();
    });
}
fn key_binding(
    key: &str,
    action: impl gpui_kit::Action,
    context: Option<&str>,
    cx: &App,
) -> KeyBinding {
    KeyBinding::load(
        &crate::platform::binding(key),
        Box::new(action),
        context.map(|context| {
            gpui_kit::KeyBindingContextPredicate::parse(context)
                .unwrap()
                .into()
        }),
        false,
        None,
        cx,
    )
    .expect("valid application key binding")
}
fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("enter", rp::FindNext, Some("Field > Input"), cx),
        key_binding("shift-enter", rp::FindPrevious, Some("Field > Input"), cx),
        key_binding("enter", rp::CommitRename, Some("TabName > Input"), cx),
        key_binding(
            "enter",
            rp::CommitEvidenceName,
            Some("EvidenceName > Input"),
            cx,
        ),
        key_binding(
            "escape",
            rp::CancelEvidenceName,
            Some("EvidenceName > Input"),
            cx,
        ),
        key_binding("escape", rp::CancelRename, Some("TabName > Input"), cx),
        KeyBinding::new(
            "enter",
            rp::CommitProjectRename,
            Some("ProjectName > Input"),
        ),
        KeyBinding::new(
            "escape",
            rp::CancelProjectRename,
            Some("ProjectName > Input"),
        ),
        key_binding("enter", rp::AddHost, Some("HostField > Input"), cx),
        key_binding("enter", rp::CommitTarget, Some("TargetField > Input"), cx),
        key_binding("escape", rp::CancelTarget, Some("TargetField > Input"), cx),
        key_binding(
            "enter",
            rp::CommitProxyPort,
            Some("ProxyPortField > Input"),
            cx,
        ),
        key_binding("enter", rp::CommitMcpPort, Some("McpPortField > Input"), cx),
        key_binding("enter", rp::CommitSize, Some("SizeField > Input"), cx),
        key_binding("up", rp::IncreaseSize, Some("SizeField > Input"), cx),
        key_binding("down", rp::DecreaseSize, Some("SizeField > Input"), cx),
        key_binding("enter", rp::CommitTimeout, Some("TimeoutField > Input"), cx),
        key_binding("up", rp::IncreaseTimeout, Some("TimeoutField > Input"), cx),
        key_binding(
            "down",
            rp::DecreaseTimeout,
            Some("TimeoutField > Input"),
            cx,
        ),
        KeyBinding::new(
            "enter",
            rp::CommitUpstreamProxy,
            Some("UpstreamProxyField > Input"),
        ),
        key_binding("enter", rp::CheckFilter, Some("LogFilter > Input"), cx),
        key_binding("down", rp::NextCompletion, Some("LogFilter > Input"), cx),
        key_binding("up", rp::PreviousCompletion, Some("LogFilter > Input"), cx),
        key_binding("tab", rp::AcceptCompletion, Some("LogFilter > Input"), cx),
        key_binding(
            "down",
            rp::NextFontSuggestion,
            Some("FontField > Input"),
            cx,
        ),
        key_binding(
            "up",
            rp::PreviousFontSuggestion,
            Some("FontField > Input"),
            cx,
        ),
        key_binding(
            "tab",
            rp::AcceptFontSuggestion,
            Some("FontField > Input"),
            cx,
        ),
        key_binding(
            "enter",
            rp::AcceptFontSuggestion,
            Some("FontField > Input"),
            cx,
        ),
    ]);
    cx.bind_keys(
        [
            ("up", -1),
            ("down", 1),
            ("ctrl-p", -1),
            ("ctrl-n", 1),
            ("home", isize::MIN),
            ("end", isize::MAX),
            ("pageup", -8),
            ("pagedown", 8),
        ]
        .map(|(key, delta)| {
            key_binding(
                key,
                rp::MovePalette(delta),
                Some("PaletteField > Input"),
                cx,
            )
        }),
    );
    cx.bind_keys([
        key_binding("up", rp::ListUp, Some("ReconList"), cx),
        key_binding("down", rp::ListDown, Some("ReconList"), cx),
        key_binding("enter", rp::ListOpen, Some("ReconList"), cx),
        key_binding("space", rp::ListToggle, Some("ReconComparer"), cx),
        key_binding(
            "alt-up",
            rp::ComparePreviousDifference,
            Some("ReconComparer"),
            cx,
        ),
        key_binding(
            "alt-down",
            rp::CompareNextDifference,
            Some("ReconComparer"),
            cx,
        ),
        key_binding(
            "cmd-shift-d",
            rp::CompareToggleDifferences,
            Some("ReconComparer"),
            cx,
        ),
        key_binding(
            "cmd-shift-b",
            rp::CompareToggleBaseline,
            Some("ReconComparer"),
            cx,
        ),
        key_binding(
            "cmd-shift-i",
            rp::CompareToggleRules,
            Some("ReconComparer"),
            cx,
        ),
        key_binding("shift-f10", rp::ListMenu, Some("ReconList"), cx),
        key_binding("shift-f10", rp::MessageMenu, Some("ReconMessage"), cx),
        key_binding("backspace", rp::ListDelete, Some("ReconList"), cx),
        key_binding("delete", rp::ListDelete, Some("ReconList"), cx),
        key_binding("cmd-z", rp::ListUndoDelete, Some("ReconList"), cx),
        key_binding("cmd-n", rp::NewResource, Some("Resources"), cx),
        key_binding("cmd-n", rp::NewFinding, Some("ReconFindings"), cx),
        key_binding("cmd-z", rp::ListUndoDelete, Some("ReconFindings"), cx),
        key_binding("home", rp::ListFirst, Some("ReconTable"), cx),
        key_binding("end", rp::ListLast, Some("ReconTable"), cx),
        key_binding("pageup", rp::ListPageUp, Some("ReconTable"), cx),
        key_binding("pagedown", rp::ListPageDown, Some("ReconTable"), cx),
        key_binding("cmd-k", rp::TogglePalette, None, cx),
        key_binding("cmd-/", rp::ShowShortcuts, None, cx),
        key_binding("cmd-a", rp::SelectAllRows, Some("DataTable"), cx),
        key_binding("shift-up", rp::ExtendSelectionUp, Some("DataTable"), cx),
        key_binding("shift-down", rp::ExtendSelectionDown, Some("DataTable"), cx),
        // Keep editor-level precedence; handlers reject commands outside Repeater.
        key_binding("cmd-enter", rp::Send, None, cx),
        key_binding("ctrl-enter", rp::Send, None, cx),
        key_binding("escape", rp::Dismiss, None, cx),
        KeyBinding::new(
            "escape",
            gpui_kit::base::actions::Cancel,
            Some("Select || List || PopupMenu"),
        ),
        KeyBinding::new(
            "space",
            gpui_kit::base::actions::Confirm { secondary: false },
            Some("Select"),
        ),
        key_binding("enter", rp::ConfirmDialog, None, cx),
        // Markdown fields continue lists on Enter; Shift+Enter stays a plain line break.
        KeyBinding::new(
            "enter",
            crate::editor::ContinueList,
            Some("MarkdownField > Input"),
        ),
        key_binding("cmd-.", rp::Cancel, None, cx),
        key_binding("cmd-t", rp::NewTab, None, cx),
        key_binding("cmd-w", rp::CloseTab, None, cx),
        key_binding("ctrl-tab", rp::NextTab, None, cx),
        key_binding("ctrl-shift-tab", rp::PreviousTab, None, cx),
        key_binding("ctrl-cmd-s", rp::ToggleSidebar, None, cx),
        key_binding("cmd-f", rp::Find, None, cx),
        key_binding("cmd-g", rp::FindNext, None, cx),
        key_binding("cmd-shift-g", rp::FindPrevious, None, cx),
        key_binding("cmd-[", rp::HistoryBack, None, cx),
        key_binding("cmd-]", rp::HistoryForward, None, cx),
        key_binding("cmd-shift-c", rp::CopyAsCurl, None, cx),
        key_binding("cmd-s", rp::SaveCurrent, None, cx),
        key_binding("cmd-s", rp::SaveResponse, Some("Repeater"), cx),
        key_binding("ctrl-cmd-m", rp::ChangeMethod, None, cx),
        key_binding("ctrl-cmd-r", rp::FollowRedirect, None, cx),
        key_binding("cmd-r", rp::SendToRepeater, None, cx),
        key_binding("r", rp::SendToRepeater, Some("HistoryTable"), cx),
        key_binding("a", rp::HistoryCompareA, Some("HistoryTable"), cx),
        key_binding("b", rp::HistoryCompareB, Some("HistoryTable"), cx),
        key_binding("cmd-shift-l", rp::OpenLogger, None, cx),
        key_binding("cmd-shift-p", rp::OpenProxy, None, cx),
        key_binding("ctrl-cmd-p", rp::ToggleProxy, None, cx),
        key_binding("ctrl-cmd-i", rp::ToggleIntercept, None, cx),
        key_binding("cmd-shift-enter", rp::ForwardHeld, Some("Proxy"), cx),
        key_binding("cmd-shift-backspace", rp::DropHeld, Some("Proxy"), cx),
        key_binding("cmd-shift-s", rp::SaveRootCertificate, None, cx),
        key_binding("cmd-shift-r", rp::RenameTab, None, cx),
        key_binding("cmd-shift-f", rp::FormatRequest, None, cx),
        key_binding("alt-cmd-f", rp::ToggleFindCase, None, cx),
        key_binding("alt-cmd-w", rp::ToggleFindWord, None, cx),
        key_binding("ctrl-cmd-shift-r", rp::ToggleFollowRedirects, None, cx),
        key_binding("cmd-l", rp::EditTarget, None, cx),
        key_binding("alt-cmd-r", rp::ToggleRequestWrap, None, cx),
        key_binding("alt-cmd-shift-r", rp::ToggleResponseWrap, None, cx),
        key_binding("ctrl-cmd-u", rp::UrlEncodeSelection, None, cx),
        key_binding("ctrl-cmd-shift-u", rp::UrlDecodeSelection, None, cx),
        key_binding("ctrl-cmd-b", rp::Base64EncodeSelection, None, cx),
        key_binding("ctrl-cmd-shift-b", rp::Base64DecodeSelection, None, cx),
        key_binding("ctrl-cmd-l", rp::ToggleLayout, None, cx),
        key_binding("ctrl-cmd-0", rp::ResetSplit, None, cx),
        key_binding("ctrl-cmd-t", rp::ToggleTranslucent, None, cx),
        key_binding("cmd-q", Quit, None, cx),
        #[cfg(target_os = "macos")]
        key_binding("cmd-h", Hide, None, cx),
        #[cfg(target_os = "macos")]
        key_binding("alt-cmd-h", HideOthers, None, cx),
        key_binding("cmd-m", rp::Minimize, None, cx),
        key_binding("cmd-shift-t", rp::ReopenTab, None, cx),
        key_binding("cmd-,", rp::OpenSettings, None, cx),
        key_binding("cmd-shift-,", rp::CloseSettings, None, cx),
        key_binding("tab", FocusNext, Some("ReconWorkspace"), cx),
        key_binding("shift-tab", FocusPrev, Some("ReconWorkspace"), cx),
        key_binding("tab", FocusNext, Some("Settings"), cx),
        key_binding("shift-tab", FocusPrev, Some("Settings"), cx),
        key_binding("shift-tab", FocusPrev, Some("Repeater"), cx),
    ]);
    // ⌘1–⌘9 switch tools in sidebar order; Repeater tabs move to ⌃1–⌃9 (Alt on Windows/Linux,
    // where Ctrl already stands in for ⌘) and ⌘⌥←/→.
    let tool_bindings = rp::tool_slots()
        .into_iter()
        .enumerate()
        .map(|(slot, tool)| {
            key_binding(&format!("cmd-{}", slot + 1), rp::SelectTool(tool), None, cx)
        })
        .collect::<Vec<_>>();
    cx.bind_keys(tool_bindings);
    let tab_modifier = if cfg!(target_os = "macos") {
        "ctrl"
    } else {
        "alt"
    };
    let tab_bindings = (1..=9)
        .map(|slot| {
            key_binding(
                &format!("{tab_modifier}-{slot}"),
                rp::SelectTab(slot - 1),
                None,
                cx,
            )
        })
        .collect::<Vec<_>>();
    cx.bind_keys(tab_bindings);
    cx.bind_keys([
        key_binding("alt-cmd-right", rp::NextTab, None, cx),
        key_binding("alt-cmd-left", rp::PreviousTab, None, cx),
    ]);
}
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    bind_keys(cx);
    bind_focus_traversal(cx);
    cx.set_global(FontCatalog::detect(cx));
    cx.set_global(Typography::detect(cx));
    cx.set_global(Theme::light());
    let theme = *cx.global::<Theme>();
    let typography = cx.global::<Typography>().clone();
    crate::theme::apply_to_components(&theme, &typography, cx);
}
fn confirm_startup_after_render(window: &mut gpui_kit::Window) {
    window.on_next_frame(|window, _| {
        window.on_next_frame(|_, _| crate::updater::confirm_startup());
        window.refresh();
    });
    window.refresh();
}

fn main() {
    crate::platform::install_crash_log();
    if let Some(code) = crate::updater::run_helper() {
        std::process::exit(code);
    }
    if let Some(code) = crate::updater::recover_interrupted() {
        std::process::exit(code);
    }
    if let Some(code) = crate::cli::run() {
        std::process::exit(code);
    }
    let http_client = crate::wire::Client::new().expect("failed to initialize HTTP client");
    gpui_kit::application()
        .with_assets(Assets)
        .with_http_client(Arc::new(http_client))
        .run(|cx: &mut App| {
            init(cx);
            cx.set_menus(app_menus(MenuState::default()));
            #[cfg(target_os = "macos")]
            cx.on_action(|_: &Hide, cx| cx.hide());
            #[cfg(target_os = "macos")]
            cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
            #[cfg(feature = "snapshot")]
            let snapshot = std::env::var("RECON_SNAPSHOT").ok();
            #[cfg(feature = "snapshot")]
            if snapshot.is_some() {
                let scratch =
                    std::env::temp_dir().join(format!("recon-snapshot-{}", std::process::id()));
                unsafe {
                    std::env::set_var("XDG_CONFIG_HOME", scratch.join("config"));
                    std::env::set_var("XDG_STATE_HOME", scratch.join("state"));
                    std::env::set_var("RECON_PROJECTS_HOME", scratch.join("projects"));
                }
            }
            let (mut settings, legacy_session) = match session::migrate_legacy() {
                Some((settings, session)) => (settings, Some(session)),
                None => (settings::load(), None),
            };
            let active_project = project::boot(&settings);
            let mut restore_errors = Vec::new();
            if let Err(error) = project::load_index_checked() {
                restore_errors.push(error.to_string());
            }
            let saved = match active_project.dir() {
                Some(dir) => {
                    settings.apply_project(settings::ProjectFile::load(&dir));
                    session::load_from_checked(&dir)
                }
                None => match legacy_session {
                    Some(saved) => Ok(Some(saved)),
                    None => session::load_checked(),
                },
            };
            let saved = match saved {
                Ok(saved) => saved,
                Err(error) => {
                    restore_errors.push(format!("Could not restore Repeater tabs: {error}. Saving a new session will preserve the original as session.json.recovery-N beside it."));
                    None
                }
            };
            if settings::path().is_some_and(|path| !path.exists()) {
                let _ = settings::save(&settings);
            }
            let translucent = settings.appearance.translucent;
            let background = crate::platform::window_background(translucent);
            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            let (window, view) = gpui_kit::open_window(
                WindowOptions {
                    show: rp::show_native_windows(),
                    focus: rp::show_native_windows(),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(580.0), px(520.0))),
                    // The toolbar owns its buttons and drag regions; AppKit must not
                    // reinterpret consecutive button clicks as native titlebar double-clicks.
                    app_owns_titlebar_drag: true,
                    titlebar: Some(TitlebarOptions {
                        title: Some("Recon".into()),
                        appears_transparent: !cfg!(windows),
                        traffic_light_position: Some(point(
                            px(ui::MACOS_WINDOW_CONTROL_X),
                            px(ui::MACOS_WINDOW_CONTROL_Y),
                        )),
                    }),
                    window_background: background,
                    ..Default::default()
                },
                cx,
                |window, cx: &mut App| {
                    cx.new(|cx| {
                        let mut view = match saved {
                            Some(saved) => Workspace::restored(saved, window, cx),
                            None => Workspace::new(window, cx),
                        };
                        view.adopt(settings, cx);
                        view.set_current_project(active_project);
                        view.restore_log(cx);
                        view.restore_project_files(cx);
                        view.apply_mcp(cx);
                        if !restore_errors.is_empty() {
                            view.report_restore_failure(restore_errors.join("\n"), cx);
                        }
                        view
                    })
                },
            )
            .unwrap();
            let app_view = view.clone();
            let quitting = view.downgrade();
            cx.on_action(move |_: &Quit, cx| {
                if let Some(view) = quitting.upgrade()
                    && !view.update(cx, |view, cx| view.prepare_to_close(cx))
                {
                    return;
                }
                cx.quit();
            });
            let saving = view.downgrade();
            cx.on_action(move |_: &SaveWorkspace, cx| {
                if let Some(view) = saving.upgrade() {
                    view.update(cx, |view, cx| view.save_workspace(cx));
                }
            });
            window
                .update(cx, |_, window, cx| {
                    crate::platform::set_liquid_glass(window, translucent);
                    let root = view.downgrade();
                    let appearance = window.appearance();
                    window
                        .observe_window_appearance(move |window, cx| {
                            let appearance = window.appearance();
                            if let Some(view) = root.upgrade() {
                                view.update(cx, |view, cx| {
                                    view.note_system_appearance(appearance, cx)
                                });
                            }
                        })
                        .detach();
                    let focus = view.read(cx).startup_focus(cx);
                    window.focus(&focus, cx);
                    view.update(cx, |view, cx| {
                        view.sync_menus(cx);
                        view.note_system_appearance(appearance, cx);
                        view.apply_typography(cx);
                    });
                    #[cfg(feature = "snapshot")]
                    if let Some(steps) = snapshot.clone() {
                        let main = window.window_handle();
                        let app = view.downgrade();
                        cx.defer(move |cx| rp::snapshot::start(main, app, steps, cx));
                    }
                    let background = view.read(cx).window_background();
                    window.set_background_appearance(background);
                    confirm_startup_after_render(window);
                    let closing = view.downgrade();
                    window.on_window_should_close(cx, move |_, cx| {
                        if let Some(view) = closing.upgrade()
                            && !view.update(cx, |view, cx| view.prepare_to_close(cx)) {
                                return false;
                            }
                        cx.quit();
                        true
                    });
                })
                .unwrap();
            cx.on_app_quit(move |cx| {
                app_view.update(cx, |view, cx| view.prepare_to_close(cx));
                async {}
            })
            .detach();
            if rp::show_native_windows() { cx.activate(true); }
        });
}
