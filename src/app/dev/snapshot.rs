use super::findings_view::FindingsTab;
use super::*;
use crate::proxy::bridge::Command as ProxyCommand;
use crate::settings::Layout;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, WeakEntity};
use std::path::PathBuf;
use std::time::Duration;
#[path = "snapshot_findings.rs"]
mod findings;
#[path = "snapshot_mcp.rs"]
mod mcp;
#[path = "snapshot_repeater.rs"]
mod repeater;
#[path = "snapshot_resources.rs"]
mod resources;
#[path = "snapshot_traffic.rs"]
mod traffic;
const SETTLE: Duration = Duration::from_millis(700);
pub const ALL: &[&str] = &[
    "projects",
    "about-update",
    "about-downloading",
    "about-update-error",
    "resources",
    "resources-hover",
    "resources-selected-hover",
    "sidebar-hover",
    "resources-link",
    "findings-link",
    "resources-credential",
    "resources-variable",
    "resources-no-match",
    "resources-edit",
    "resources-secret-visible",
    "resources-secret-detail-visible",
    "resources-guide-edit",
    "resources-guide-info",
    "resources-usage",
    "resources-guide-preview",
    "resources-markdown-menu",
    "resources-list",
    "resources-type-menu",
    "resources-new-menu",
    "resources-unsaved",
    "resources-delete",
    "resources-empty",
    "findings-empty",
    "empty-proxy",
    "empty-intercept",
    "empty-target",
    "empty-intruder",
    "empty-comparer",
    "empty-logger",
    "empty-projects",
    "empty-mcp-activity",
    "empty-mcp-tools",
    "empty-mcp-context",
    "empty-decoder",
    "dashboard",
    "dashboard-empty",
    "dashboard-running",
    "dashboard-errors",
    "repeater-workbench",
    "repeater-inspector",
    "repeater-profiles",
    "repeater",
    "repeater-response",
    "repeater-response-tabs",
    "repeater-find",
    "repeater-stale",
    "repeater-menu",
    "repeater-rows",
    "repeater-tabs",
    "repeater-tab-strip",
    "repeater-all-tabs",
    "repeater-tab-rename",
    "repeater-tab-colours",
    "repeater-tab-colours-menu",
    "proxy-history",
    "proxy-websockets",
    "proxy-websocket-connections",
    "findings-compact",
    "findings-compact-open",
    "proxy-multiselect",
    "proxy-intercept",
    "target",
    "target-detail",
    "intruder",
    "intruder-results",
    "decoder-error",
    "mcp-send-approval",
    "comparer",
    "comparer-single",
    "evidence-preview",
    "findings-response-only",
    "decoder",
    "decoder-menu",
    "logger",
    "logger-failed",
    "logger-filter-error",
    "content-stress",
    "content-stress-no-response",
    "content-stress-empty-body",
    "logger-actions",
    "mcp",
    "mcp-client",
    "findings-markdown",
    "findings-markdown-rich",
    "findings-markdown-dense",
    "findings-markdown-dense-edit",
    "findings-markdown-code",
    "findings-markdown-code-expanded",
    "findings-identical-code",
    "findings-report-template",
    "findings-review",
    "findings-list",
    "findings-status-menu",
    "findings-actions",
    "findings-severity-filter",
    "findings-unsaved",
    "findings-menu",
    "findings-dropdown",
    "findings-delete",
    "findings-caret-title",
    "findings-caret-description",
    "findings-description-menu",
    "findings-evidence",
    "findings-submitted-evidence",
    "findings-evidence-info",
    "findings-evidence-code",
    "findings-evidence-text",
    "findings-evidence-form",
    "findings-evidence-form-text",
    "findings-undo",
    "findings-history",
    "shortcuts",
    "palette",
    "palette-search",
    "settings-appearance",
    "settings-editor",
    "settings-network",
    "settings-network-passthrough",
    "settings-proxy",
    "settings-proxy-trust",
    "target-scope",
    "mcp-tools",
    "mcp-tool-inspect",
    "mcp-tool-new",
    "mcp-tools-list",
    "mcp-tools-review",
    "mcp-tool-sets",
    "mcp-tools-hover",
    "mcp-builtin-tool",
    "mcp-tool-parameters",
    "mcp-tool-unsaved",
    "mcp-tool-delete",
    "mcp-tool-test",
    "mcp-tool-test-running",
    "mcp-tool-disabled",
    "mcp-detail-focus",
    "mcp-context-focus",
    "mcp-context",
    "mcp-context-list",
    "mcp-context-undo",
    "mcp-detail",
    "mcp-detail-list",
    "mcp-http-detail",
    "mcp-exchange-content",
    "mcp-controls",
    "mcp-tool-approval",
    "clear-history",
    "repeater-blank",
    "save-error",
    "save-error-details",
    "settings-intercept",
    "settings-logger",
    "settings-logger-syntax",
    "settings-logger-syntax-end",
];
pub fn start(main: AnyWindowHandle, app: WeakEntity<Workspace>, steps: String, cx: &mut App) {
    #[cfg(target_os = "macos")]
    main.update(cx, |_, window, _| {
        assert_custom_titlebar_owns_clicks(window)
    })
    .expect("the main window is open");
    if let Some(width) = std::env::var("RECON_SNAPSHOT_SIDEBAR_WIDTH")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|width| width.is_finite())
    {
        let _ = app.update(cx, |this, cx| {
            this.settings.window.sidebar = true;
            this.settings.window.sidebar_width =
                Some(width.clamp(crate::settings::SIDEBAR_MIN_WIDTH, 360.0));
            this.sidebar_split.update(cx, |state, _| state.clear());
            cx.notify();
        });
    }
    if std::env::var_os("RECON_SNAPSHOT_SIDEBAR_HIDDEN").is_some() {
        let _ = app.update(cx, |this, cx| {
            this.settings.window.sidebar = false;
            cx.notify();
        });
    }
    if let Some(width) = std::env::var("RECON_SNAPSHOT_RESOURCES_WIDTH")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|width| width.is_finite())
    {
        let _ = app.update(cx, |this, _| {
            this.settings.window.resources_list_width = Some(width);
        });
    }
    if let Some(width) = std::env::var("RECON_SNAPSHOT_FINDINGS_WIDTH")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|width| width.is_finite())
    {
        let _ = app.update(cx, |this, _| {
            this.settings.window.findings_list_width = Some(width);
        });
    }
    if let Ok(language) = std::env::var("RECON_SNAPSHOT_LANGUAGE") {
        let language = match language.as_str() {
            "zh-CN" => crate::i18n::Language::Chinese,
            "en" => crate::i18n::Language::English,
            _ => crate::i18n::Language::default(),
        };
        language.apply();
        let _ = app.update(cx, |this, cx| {
            this.settings.appearance.language = language;
            this.refresh_menus(cx);
            cx.refresh_windows();
        });
    }
    let steps: Vec<String> = if steps.trim() == "all" {
        ALL.iter().map(|step| step.to_string()).collect()
    } else {
        steps
            .split(',')
            .map(|step| step.trim().to_string())
            .collect()
    };
    let out = std::env::var_os("RECON_SNAPSHOT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("recon-snapshots"));
    let _ = std::fs::create_dir_all(&out);
    cx.spawn(async move |cx| {
        if let Some((width, height)) = std::env::var("RECON_SNAPSHOT_SIZE")
            .ok()
            .and_then(|value| {
                value
                    .split_once('x')
                    .map(|(w, h)| (w.to_string(), h.to_string()))
            })
            .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
        {
            let _ = main.update(cx, |_, window, _| {
                window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)))
            });
        }
        if let Some(size) = std::env::var("RECON_SNAPSHOT_TEXT_SIZE")
            .ok()
            .and_then(|value| value.parse().ok())
        {
            app.update(cx, |this, cx| this.set_ui_font_size(size, cx))
                .ok();
        }
        let (sender, commands) = tokio::sync::mpsc::unbounded_channel();
        app.update(cx, |this, cx| this.serve_proxy(commands, cx))
            .ok();
        let mut replies = Vec::new();
        seed(&sender, &mut replies);
        settle(cx).await;
        for step in steps {
            use gpui_kit::test::TestWindowExt as _;
            main.update(cx, |_, window, cx| window.press("escape", cx))
                .ok();
            app.update(cx, |this, cx| prepare(this, &step, cx)).ok();
            if let Some(accent) = std::env::var("RECON_SNAPSHOT_ACCENT")
                .ok()
                .and_then(|value| u32::from_str_radix(value.trim_start_matches('#'), 16).ok())
                .filter(|value| *value <= 0xffffff)
            {
                app.update(cx, |_, cx| {
                    let theme = cx.global::<Theme>().with_accent(gpui_kit::rgb(accent));
                    cx.set_global(theme);
                    let typography = cx.global::<Typography>().clone();
                    crate::theme::apply_to_components(&theme, &typography, cx);
                    cx.refresh_windows();
                })
                .ok();
            }
            settle(cx).await;
            let capture_step = step
                .strip_prefix("light-")
                .or_else(|| step.strip_prefix("dark-"))
                .unwrap_or(&step);
            let window = if capture_step.starts_with("about-") {
                app.read_with(cx, |this, _| this.about_window)
                    .ok()
                    .flatten()
                    .unwrap_or(main)
            } else if capture_step.starts_with("settings-") {
                app.read_with(cx, |this, _| this.settings_window)
                    .ok()
                    .flatten()
                    .unwrap_or(main)
            } else {
                main
            };
            #[cfg(target_os = "macos")]
            if capture_step.starts_with("settings-") {
                window
                    .update(cx, |_, window, _| {
                        assert_custom_titlebar_owns_clicks(window)
                    })
                    .expect("the settings window is open");
            }
            if capture_step.starts_with("settings-")
                && let Some((width, height)) = std::env::var("RECON_SNAPSHOT_SETTINGS_SIZE")
                    .ok()
                    .and_then(|value| {
                        let (width, height) = value.split_once('x')?;
                        Some((width.parse::<f32>().ok()?, height.parse::<f32>().ok()?))
                    })
            {
                window
                    .update(cx, |_, window, _| {
                        window.resize(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
                    })
                    .ok();
            }
            // Stateful Kit inputs attach outside rendering; flush their first frame before capture.
            for _ in 0..3 {
                window
                    .update(cx, |_, window, cx| {
                        window.refresh();
                        window.draw(cx).clear(cx);
                    })
                    .ok();
                settle(cx).await;
            }
            // The description menu step opens its menu, with a selection, during setup; clicking
            // into the block here would land on that menu instead.
            if capture_step == "findings-markdown-code-expanded" {
                main.update(cx, |_, window, cx| {
                    use gpui_kit::test::TestQueryExt as _;
                    let label = rust_i18n::t!(
                        "ui.findings.code_summary",
                        language = "python",
                        lines = "32"
                    );
                    let id = window.find_by_label(&label).path().last().cloned().unwrap();
                    window.click(id, cx)
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "findings-identical-code" {
                main.update(cx, |_, window, cx| {
                    use gpui_kit::test::TestQueryExt as _;
                    let label = rust_i18n::t!(
                        "ui.findings.code_summary",
                        language = "python",
                        lines = "25"
                    );
                    let toggles = window.find_all_by_label(&label);
                    if let Some(first) = toggles.first() {
                        let id = first.path().last().cloned().unwrap();
                        window.click(id, cx);
                    }
                })
                .ok();
                settle(cx).await;
            }
            if matches!(
                capture_step,
                "resources-guide-edit"
                    | "findings-caret-description"
                    | "findings-markdown-dense-edit"
            ) {
                main.update(cx, |_, window, cx| window.click("markdown-first-block", cx))
                    .ok();
                // The click mounts a new Kit input. Flush attachment, wrapping and
                // the enclosing block's height before capturing the editing surface.
                for _ in 0..3 {
                    window
                        .update(cx, |_, window, cx| {
                            window.refresh();
                            window.draw(cx).clear(cx);
                        })
                        .ok();
                    settle(cx).await;
                }
            }
            if capture_step == "resources-guide-info" {
                main.update(cx, |_, window, cx| window.click("resource-info", cx))
                    .ok();
                settle(cx).await;
            }
            if capture_step == "mcp-tool-sets" {
                main.update(cx, |_, window, cx| window.click("tools-preset", cx))
                    .ok();
                settle(cx).await;
            }
            if capture_step == "repeater-tab-rename" {
                main.update(cx, |_, window, cx| {
                    app.update(cx, |this, cx| this.begin_rename(4, window, cx))
                        .ok();
                })
                .ok();
                // The first frame attaches the retained single-line input outside rendering.
                for _ in 0..3 {
                    main.update(cx, |_, window, cx| {
                        window.refresh();
                        window.draw(cx).clear(cx);
                    })
                    .ok();
                    settle(cx).await;
                }
            }
            if capture_step == "resources-markdown-menu" {
                main.update(cx, |_, window, cx| {
                    window.right_click("resource-markdown-text", cx)
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "resources-secret-visible" {
                main.update(cx, |_, window, cx| {
                    window.click("resource-secret-visibility", cx)
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "findings-unsaved" {
                // Autosave runs 500 ms after an edit, sooner than a settle; type once more just
                // before the capture so the unsaved state is what gets drawn.
                app.update(cx, |this, cx| {
                    if let Some(editors) = this.findings.editor.as_ref() {
                        editors.description.update(cx, |editor, cx| {
                            let text = format!("{} ", editor.text());
                            editor.set_text(text, cx)
                        });
                    }
                })
                .ok();
                main.update(cx, |_, window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                })
                .ok();
            }
            if capture_step == "resources-secret-detail-visible" {
                // A step left in the editor by an earlier one has no detail button; skip the click
                // rather than abort every step after this one.
                main.update(cx, |_, window, cx| {
                    if window
                        .try_find("resource-secret-detail-visibility")
                        .is_some()
                    {
                        window.click("resource-secret-detail-visibility", cx)
                    }
                })
                .ok();
                settle(cx).await;
            }
            // Settings is its own window: steps there act on it, not on the main window.
            if capture_step == "settings-proxy-trust" {
                window
                    .update(cx, |_, window, cx| window.click("trust-help", cx))
                    .ok();
                settle(cx).await;
            }
            if capture_step.starts_with("settings-logger-syntax")
                || capture_step == "settings-network-passthrough"
            {
                use gpui_kit::InputEvent as _;
                window
                    .update(cx, |_, window, cx| {
                        let viewport = window.viewport_size();
                        window.dispatch_event(
                            gpui_kit::ScrollEvent {
                                position: gpui_kit::point(
                                    viewport.width - gpui_kit::px(80.0),
                                    viewport.height * 0.6,
                                ),
                                delta: gpui_kit::ScrollDelta::Lines(gpui_kit::point(0.0, -30.0)),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                    })
                    .ok();
                settle(cx).await;
                if capture_step.starts_with("settings-logger-syntax") {
                    window
                        .update(cx, |_, window, cx| window.click("capture-syntax", cx))
                        .ok();
                    settle(cx).await;
                }
            }
            if capture_step == "settings-proxy-trust"
                || capture_step.starts_with("settings-logger-syntax")
            {
                use gpui_kit::InputEvent as _;
                window
                    .update(cx, |_, window, cx| {
                        window.dispatch_event(
                            gpui_kit::MouseMoveEvent {
                                position: gpui_kit::point(gpui_kit::px(410.0), gpui_kit::px(18.0)),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                    })
                    .ok();
                settle(cx).await;
            }
            if capture_step == "settings-logger-syntax-end" {
                window
                    .update(cx, |_, window, cx| {
                        window.scroll(
                            "httpql-help-viewport",
                            gpui_kit::ScrollDelta::Lines(gpui_kit::point(0.0, -30.0)),
                            cx,
                        )
                    })
                    .ok();
                settle(cx).await;
            }
            if capture_step == "repeater-find" {
                main.update(cx, |_, window, cx| {
                    let focus = app
                        .read_with(cx, |this, app| {
                            this.active_tab()
                                .request_surface()
                                .read(app)
                                .focus_handle
                                .clone()
                        })
                        .unwrap();
                    window.focus(&focus, cx);
                    window.press(&crate::platform::binding("cmd-f"), cx);
                })
                .ok();
                settle(cx).await;
                main.update(cx, |_, window, cx| window.input("v", cx)).ok();
                settle(cx).await;
                main.update(cx, |_, window, cx| {
                    window.press(&crate::platform::binding("cmd-g"), cx)
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "findings-dropdown" {
                use gpui_kit::test::TestWindowExt as _;
                main.update(cx, |_, window, cx| {
                    let focus = app
                        .read_with(cx, |this, _| this.findings.ui.severity_focus.clone())
                        .unwrap();
                    window.focus(&focus, cx);
                    window.press("enter", cx);
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "save-error-details" {
                main.update(cx, |_, window, cx| {
                    window.click("workspace-save-details", cx)
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "resources-list" || capture_step == "resources-unsaved" {
                main.update(cx, |_, window, cx| window.click("resource-close", cx))
                    .ok();
                settle(cx).await;
            }
            if capture_step == "resources-type-menu"
                || capture_step == "resources-new-menu"
                || capture_step == "findings-status-menu"
                || capture_step == "findings-actions"
            {
                let button = match capture_step {
                    "resources-type-menu" => "resource-type-menu",
                    "resources-new-menu" => "resource-new",
                    "findings-status-menu" => "findings-status-menu",
                    _ => "findings-actions",
                };
                main.update(cx, |_, window, cx| {
                    if window.try_find(button).is_some() {
                        window.click(button, cx);
                    }
                })
                .ok();
                settle(cx).await;
            }
            if capture_step == "resources-no-match" {
                main.update(cx, |_, window, cx| window.click("resource-close", cx))
                    .ok();
                settle(cx).await;
                let open_type_menu = main
                    .update(cx, |_, window, cx| {
                        if window.try_find(("resource-category", 3usize)).is_some() {
                            window.click(("resource-category", 3usize), cx);
                            false
                        } else {
                            window.click("resource-type-menu", cx);
                            true
                        }
                    })
                    .unwrap_or(false);
                settle(cx).await;
                if open_type_menu {
                    main.update(cx, |_, window, cx| window.click(("menu-item", 3usize), cx))
                        .ok();
                    settle(cx).await;
                }
                main.update(cx, |_, window, cx| {
                    window.click("resource-state-filter", cx)
                })
                .ok();
                settle(cx).await;
                main.update(cx, |_, window, cx| window.click(("menu-item", 2usize), cx))
                    .ok();
                settle(cx).await;
            }
            if capture_step == "resources-delete" {
                main.update(cx, |_, window, cx| window.click("resource-more", cx))
                    .ok();
                settle(cx).await;
                main.update(cx, |_, window, cx| window.click(("menu-item", 7usize), cx))
                    .ok();
                settle(cx).await;
            }
            let path = out.join(format!("{step}.png"));
            let saved = window.update(cx, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                if capture_step.starts_with("findings-caret-") {
                    let focus = app
                        .read_with(cx, |this, cx| {
                            let editors = this.findings.editor.as_ref().unwrap();
                            let editor = if capture_step.ends_with("title") {
                                &editors.title
                            } else {
                                &editors.description
                            };
                            editor.read(cx).focus_handle.clone()
                        })
                        .expect("the snapshot workspace exists");
                    window.focus(&focus, cx);
                    window.draw(cx).clear(cx);
                }
                if step.ends_with("-focus") {
                    use gpui_kit::test::TestWindowExt as _;
                    let focus = app
                        .read_with(cx, |this, _| {
                            if step.contains("detail") {
                                this.mcp.activity_focus.clone()
                            } else {
                                this.mcp.context_focus.clone()
                            }
                        })
                        .expect("the snapshot workspace exists");
                    window.press("tab", cx);
                    window.focus(&focus, cx);
                    window.draw(cx).clear(cx);
                }
                match capture_step {
                    "resources-hover" | "resources-selected-hover" => {
                        let row = (
                            "resource-row",
                            if capture_step == "resources-hover" {
                                2u64
                            } else {
                                1u64
                            },
                        );
                        if window.try_find(row).is_none_or(|row| !row.visible()) {
                            window.click("resource-close", cx);
                        }
                        window.hover(row, cx);
                    }
                    "mcp-tools-hover" => {
                        window.hover(SharedString::from("tool-inspect-2fa_sandbox"), cx)
                    }
                    "sidebar-hover" => {
                        let index = Tool::ALL
                            .iter()
                            .position(|tool| *tool == Tool::Decoder)
                            .unwrap();
                        window.hover(("tool", index), cx);
                    }
                    _ => {}
                }
                window.render_to_image().and_then(|image| {
                    if image.width() <= 1 || image.height() <= 1 {
                        return Err(std::io::Error::other(format!(
                            "render target was not sized: {}x{}",
                            image.width(),
                            image.height()
                        ))
                        .into());
                    }
                    image.save(&path).map_err(Into::into)
                })
            });
            match saved {
                Ok(Ok(())) => eprintln!("snapshot: {}", path.display()),
                Ok(Err(error)) => eprintln!("snapshot {step} failed: {error}"),
                Err(error) => eprintln!("snapshot {step} failed: {error}"),
            }
        }
        drop(replies);
        cx.update(|cx| cx.quit());
    })
    .detach();
}
async fn settle(cx: &mut AsyncApp) {
    cx.background_executor().timer(SETTLE).await;
    cx.update(|cx| cx.refresh_windows());
    cx.background_executor().timer(SETTLE).await;
}
fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) {
    this.clear_approvals(cx);
    this.mcp.tools_ui.confirmation = None;
    this.mcp.tools_ui.editing = false;
    this.mcp.tools_ui.running = false;
    this.mcp.tools_ui.test_run = None;
    if let Some(step) = step.strip_prefix("light-") {
        this.set_appearance(Appearance::Light, cx);
        prepare(this, step, cx);
        return;
    }
    // The translucent window: the sidebar over the window material.
    if let Some(step) = step.strip_prefix("translucent-") {
        this.settings.appearance.translucent = true;
        prepare(this, step, cx);
        return;
    }
    if let Some(step) = step.strip_prefix("dark-") {
        this.set_appearance(Appearance::Dark, cx);
        prepare(this, step, cx);
        return;
    }
    this.shortcuts.open = false;
    this.bulk_confirm = None;
    this.findings.ui.severity_filter_open = false;
    this.documents.confirm_link = None;
    this.findings.ui.prepare_restore_error_snapshot(None);
    this.save_error.borrow_mut().take();
    this.close_context_menu(cx);
    this.palette.open = false;
    let settings_pane = |name: &str| match name {
        "appearance" => Some(SettingsSection::Appearance),
        "editor" => Some(SettingsSection::Editor),
        "network" | "network-passthrough" => Some(SettingsSection::Network),
        "proxy" | "proxy-trust" => Some(SettingsSection::Proxy),
        "intercept" => Some(SettingsSection::Intercept),
        "logger" | "logger-syntax" | "logger-syntax-end" => Some(SettingsSection::Logger),
        _ => None,
    };
    if let Some(pane) = step.strip_prefix("settings-").and_then(settings_pane) {
        this.show_settings(pane, cx);
        return;
    }
    if repeater::prepare(this, step, cx)
        || findings::prepare(this, step, cx)
        || mcp::prepare(this, step, cx)
        || resources::prepare(this, step, cx)
        || traffic::prepare(this, step, cx)
    {
        cx.notify();
        return;
    }
    match step {
        "about-update" | "about-downloading" | "about-update-error" => {
            use super::update::UpdateState;
            this.update = match step {
                "about-update" => UpdateState::Available(
                    serde_json::from_value(
                        serde_json::json!({ "tag_name": "v0.3.0", "assets": [] }),
                    )
                    .unwrap(),
                ),
                "about-downloading" => UpdateState::Downloading {
                    received: 8 * 1024 * 1024,
                    total: 13 * 1024 * 1024,
                },
                _ => UpdateState::Failed("The update download is incomplete.".into()),
            };
            this.open_about(cx);
        }
        "debug-listeners" if crate::paths::DEVELOPMENT => {
            this.settings.proxy.enabled = true;
            this.apply_proxy(cx);
            this.set_mcp_enabled(true, cx);
            this.select_tool(MCP, cx);
            this.open_mcp_connection(cx);
        }
        "save-error" => {
            this.select_tool(REPEATER, cx);
            // Keep the simulated disk failure pending through the autosave timer.
            this.findings.ui.prepare_restore_error_snapshot(Some(
                "Could not save Findings: No space left on device",
            ));
            this.report_save_failure(
                "Could not save Findings: No space left on device".into(),
                cx,
            );
        }
        "save-error-details" => prepare(this, "save-error", cx),
        "target-scope" => {
            this.select_tool(Tool::Target, cx);
            this.target_scope_open = true;
            this.settings.scope.hosts = vec![
                "api.example.com".into(),
                "*.example.org".into(),
                "sandbox.example.net".into(),
            ];
        }
        "palette" | "palette-search" => {
            this.select_tool(REPEATER, cx);
            // Two tabs with the same request, and enough commands to scroll.
            let request = this.repeater.tabs[0].request.read(cx).text().to_string();
            while this.repeater.tabs.len() < 3 {
                let mut tab = Tab::new(&request, cx);
                tab.id = this.repeater.next_id;
                this.repeater.next_id += 1;
                this.repeater.tabs.push(tab);
            }
            this.repeater.active = 1;
            let query = if step == "palette" { "" } else { "go t" };
            // Stand in for commands run earlier in the session.
            this.show_palette(query, &["Find", "Show Sidebar"], cx);
        }
        "shortcuts" => {
            this.select_tool(REPEATER, cx);
            this.fill_shortcuts(cx);
        }
        "target" | "target-detail" => {
            this.select_tool(TARGET, cx);
            if step == "target-detail" {
                let endpoint = this
                    .log
                    .entries()
                    .find(|entry| !entry.host.is_empty() && !entry.response.is_empty())
                    .map(|entry| {
                        (
                            entry.host.clone(),
                            entry.method.clone(),
                            crate::sitemap::path_only(&entry.target).to_owned(),
                            entry.tls,
                        )
                    });
                if let Some((host, method, path, tls)) = endpoint {
                    let scheme = if tls { "https" } else { "http" };
                    this.proxy.sitemap_selected = Some(format!("{scheme}://{host}"));
                    this.open_sitemap_endpoint(&host, &method, &path, cx);
                }
            }
        }
        "empty-proxy" | "empty-intercept" => {
            this.clear_log(cx);
            this.select_tool(PROXY, cx);
            this.proxy.proxy_body = if step == "empty-proxy" {
                ProxyBody::History
            } else {
                ProxyBody::Intercept
            };
        }
        "empty-target" => {
            this.clear_log(cx);
            this.select_tool(Tool::Target, cx);
        }
        "empty-intruder" => this.select_tool(Tool::Intruder, cx),
        "empty-comparer" => this.select_tool(Tool::Comparer, cx),
        "empty-logger" => {
            this.clear_log(cx);
            this.select_tool(Tool::Logger, cx);
        }
        "empty-projects" => this.select_tool(Tool::Projects, cx),
        "empty-decoder" => this.select_tool(Tool::Decoder, cx),
        "empty-mcp-activity" | "empty-mcp-tools" | "empty-mcp-context" => {
            this.select_tool(Tool::Mcp, cx);
            this.mcp.page = match step {
                "empty-mcp-tools" => McpPage::Tools,
                "empty-mcp-context" => McpPage::Context,
                _ => McpPage::Activity,
            };
        }
        "dashboard" | "dashboard-empty" | "dashboard-running" | "dashboard-errors" => {
            this.select_tool(DASHBOARD, cx);
            this.dashboard_events_open = false;
            this.findings.store = crate::finding::Findings::default();
            this.mcp.activity.clear();
            this.events = crate::events::EventLog::default();
            this.log.clear();
            let now = crate::logger::now_ms();
            if step != "dashboard-empty" {
                for (title, severity, status, ago) in [
                    (
                        "Session expiry needs review / 会话过期检查",
                        crate::finding::Severity::High,
                        crate::finding::Status::Confirmed,
                        240_000,
                    ),
                    (
                        "Project access check / 项目访问检查",
                        crate::finding::Severity::Critical,
                        crate::finding::Status::Open,
                        480_000,
                    ),
                    (
                        "Response headers / 响应头复核",
                        crate::finding::Severity::Low,
                        crate::finding::Status::Open,
                        600_000,
                    ),
                    (
                        "Review completed / 复核完成",
                        crate::finding::Severity::Medium,
                        crate::finding::Status::Remediated,
                        60_000,
                    ),
                ] {
                    this.findings.store.add(crate::finding::Finding { title: title.into(), severity, status, description: "## Full description stays in Findings\n\nReview notes and evidence.".into(), ..Default::default() }, now - ago);
                }
                this.log.record(crate::logger::Entry {
                    at: now - 120_000,
                    method: "GET".into(),
                    host: "api.example.test".into(),
                    target: "/projects/current".into(),
                    status: Some(200),
                    tool: crate::logger::Tool::Repeater,
                    ..Default::default()
                });
                this.mcp.activity.record(super::mcp_view::McpCall {
                    id: 910,
                    at: now - 30_000,
                    tool: "get_history".into(),
                    result: "3 records".into(),
                    elapsed: Some(8),
                    output: Some("{\"count\":3}".into()),
                    ..Default::default()
                });
                this.events
                    .record(crate::events::Level::Info, "Project opened", now - 600_000);
            }
            if step == "dashboard-running" {
                this.mcp.activity.record(super::mcp_view::McpCall {
                    id: 911,
                    at: now,
                    tool: "get_history".into(),
                    ..Default::default()
                });
            }
            if step == "dashboard-errors" {
                this.events.record(crate::events::Level::Error, "Could not save the project. Check available disk space and try Save workspace.", now);
                this.dashboard_events_open = true;
            }
        }
        "intruder" | "intruder-results" => {
            this.set_layout(Layout::Columns, cx);
            let request = "POST /v1/login HTTP/1.1\nHost: api.example.com\nContent-Type: application/json\n\n{\"user\": §admin§, \"pass\": §pass§}";
            this.load_into_intruder(request.to_string(), "Repeater · tab 1", cx);
            this.intruder_seed_payloads(
                vec![
                    "admin".into(),
                    "root".into(),
                    "administrator".into(),
                    "test".into(),
                    "guest".into(),
                    "' OR 1=1 --".into(),
                ],
                cx,
            );
            if step == "intruder-results" {
                this.seed_intruder_results_snapshot(cx);
            }
            this.select_tool(INTRUDER, cx);
        }
        "decoder-error" => {
            this.select_tool(Tool::Decoder, cx);
            this.decoder
                .input
                .update(cx, |editor, cx| editor.set_text("%%%", cx));
            this.decoder.steps = vec![super::decoder_view::Transform::Base64Decode];
            this.run_decoder_chain(cx);
        }
        "decoder" | "decoder-menu" => {
            this.select_tool(Tool::Decoder, cx);
            if step == "decoder-menu" {
                this.decoder.input.update(cx, |editor, cx| {
                    editor.set_text("eyJ1c2VyX2lkIjoiMTIzNCJ9", cx);
                    editor.select_range(0..16, cx);
                });
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(370.0), gpui_kit::px(250.0)),
                    MenuTarget::Text(TextField::Decoder(Pane::Request)),
                    cx,
                );
            }
        }
        "comparer" => {
            let left = "HTTP/1.1 200 OK\ncontent-type: application/json\ncontent-length: 431\nserver: gunicorn/19.9.0\n\n{ \"json\": { \"query\": \"status:open\" },\n  \"url\": \"https://httpbin.org/post\" }";
            let right = "HTTP/1.1 200 OK\ncontent-type: application/json\ncontent-length: 452\nserver: gunicorn/19.9.0\n\n{ \"json\": { \"query\": \"status:closed\" },\n  \"url\": \"https://httpbin.org/post\" }";
            this.load_into_comparer(left.to_string(), "Repeater · tab 2", cx);
            this.load_into_comparer(right.to_string(), "Proxy · #2204", cx);
            let more = "HTTP/1.1 500 Internal Server Error\ncontent-length: 76\n\n{ \"error\": \"role update failed\" }";
            this.load_into_comparer(more.to_string(), "Logger · #2206", cx);
            this.select_tool(COMPARER, cx);
        }
        "projects" => {
            this.settings.scope.hosts = vec!["api.example.com".into(), "example.com".into()];
            let names = [
                "auth review",
                "api-fuzz · staging",
                "demo.example.com",
                "ssrf-hunt",
                "example.com",
            ];
            let metas: Vec<_> = names
                .iter()
                .map(|name| this.create_project(name, cx).unwrap())
                .collect();
            let now = crate::project::now();
            let day = 86_400;
            let ago = [8 * day, 4 * day, day + 3_600, 2 * 3_600, 0];
            let requests = [640usize, 3_117, 2_193, 8_402];
            let hosts = [
                ("api.custody.example.com", 7usize),
                ("auth.custody.example.com", 2),
                ("static.example.com", 1),
            ];
            let mut index = crate::project::load_index();
            for (meta, ago) in metas.iter().zip(ago) {
                if let Some(entry) = index.get_mut(&meta.id) {
                    entry.last_opened = now - ago;
                    entry.created = now - ago - 30 * day;
                    entry.archived = meta.id == "auth-review";
                }
            }
            let _ = crate::project::save_index(&index);
            for (meta, requests) in metas.iter().zip(requests) {
                let Some(dir) = meta.dir() else { continue };
                let mut text = String::new();
                for n in 0..requests {
                    let mut pick = n % 10;
                    let host = hosts
                        .iter()
                        .find(|(_, share)| {
                            let hit = pick < *share;
                            pick = pick.saturating_sub(*share);
                            hit
                        })
                        .map_or(hosts[0].0, |(host, _)| *host);
                    text.push_str(&format!("{{\"id\":{n},\"host\":\"{host}\"}}\n"));
                }
                let _ = std::fs::write(dir.join(crate::project::HISTORY_FILE), text);
                if meta.id == "ssrf-hunt" {
                    let mut findings = crate::finding::Findings::default();
                    use crate::finding::Severity as Level;
                    for severity in [Level::High, Level::Medium, Level::Medium, Level::Medium] {
                        findings.add(
                            crate::finding::Finding {
                                severity,
                                ..Default::default()
                            },
                            now,
                        );
                    }
                    let _ = findings.save(&dir);
                }
            }
            for n in 0..1_284 {
                this.log.record(crate::logger::Entry {
                    host: hosts[n % 3].0.to_string(),
                    ..Default::default()
                });
            }
            this.refresh_projects();
            this.projects.selected = Some("ssrf-hunt".into());
            this.select_tool(PROJECTS, cx);
        }
        _ => eprintln!("snapshot: unknown step `{step}`"),
    }
    cx.notify();
}
#[cfg(target_os = "macos")]
fn assert_custom_titlebar_owns_clicks(window: &gpui_kit::Window) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).expect("a native snapshot window");
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        panic!("macOS snapshots use AppKit");
    };
    // SAFETY: GPUI's live NSView is queried on the main thread. GPUI implements this
    // AppKit hook to exclude its controls from native titlebar drag/double-click handling.
    let (owned, bounds): (objc2_core_foundation::CGRect, objc2_core_foundation::CGRect) = unsafe {
        let view = handle.ns_view.as_ptr() as *mut AnyObject;
        (
            msg_send![view, _opaqueRectForWindowMoveWhenInTitlebar],
            msg_send![view, bounds],
        )
    };
    assert!(
        owned.size.width >= bounds.size.width && owned.size.height >= bounds.size.height,
        "AppKit must deliver titlebar button clicks to Recon instead of treating them as window zoom gestures"
    );
}

fn seed(
    sender: &tokio::sync::mpsc::UnboundedSender<ProxyCommand>,
    replies: &mut Vec<tokio::sync::oneshot::Receiver<crate::proxy::Decision>>,
) {
    let rows = [
        (
            "GET",
            "api.example.com",
            "/v1/connections/oauth2/guard_login_query/",
            200,
            "application/json",
            "{\"success\": true, \"result\": {}}",
        ),
        (
            "POST",
            "httpbin.org",
            "/post",
            200,
            "application/json",
            "{\"json\": {\"url\": \"https://httpbin.org/status/200\"}, \"ok\": true}",
        ),
        (
            "GET",
            "auth.example.com",
            "/login?next=%2F",
            302,
            "text/html",
            "",
        ),
        (
            "GET",
            "api.example.com",
            "/v1/me",
            401,
            "application/json",
            "{\"error\": \"unauthorized\"}",
        ),
        (
            "GET",
            "static.example.com",
            "/app.css",
            200,
            "text/css",
            "body{margin:0}",
        ),
        (
            "GET",
            "static.example.com",
            "/app.js",
            200,
            "application/javascript",
            "console.log(1)",
        ),
    ];
    for (method, host, path, status, mime, body) in rows {
        let _ = sender.send(ProxyCommand::Record {
            request: format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: gzip, deflate, br\r\n\r\n"),
            response: format!("HTTP/1.1 {status} OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}", body.len()),
            host: host.to_string(),
            status: Some(status),
            bytes: body.len(),
            millis: 84,
            error: String::new(),
            edited: false,
            secure: true,
            notes: vec!["Decoded from br".into()],
        });
    }
    for (method, url, host) in [
        ("POST", "/v1/orders?expand=items", "api.example.com"),
        ("OPTIONS", "/data.php", "collect.example.com"),
        ("GET", "/login?next=%2F", "auth.example.com"),
    ] {
        let (reply, answer) = tokio::sync::oneshot::channel();
        replies.push(answer);
        let raw = format!(
            "{method} {url} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Mozilla/5.0 (Macintosh)\r\nAccept: application/json\r\n\r\n"
        );
        let _ = sender.send(ProxyCommand::Hold {
            direction: crate::proxy::Direction::Request,
            host: host.to_string(),
            raw: raw.clone(),
            request: raw,
            secure: true,
            reply,
        });
    }
}
