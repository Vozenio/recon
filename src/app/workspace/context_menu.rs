use super::*;
use crate::ui::{self};
use gpui_kit::Focusable as _;
use gpui_kit::{div, px};
impl Workspace {
    pub(super) fn build_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::TestSupportExt as _;
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        let Some(current) = self.context_menu.clone() else {
            return;
        };
        if let Some(menu) = self.context_menu.as_mut() {
            menu.return_focus = window.focused(cx);
        }
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let entries = self.menu_entries(current.target, cx);
        let check_column = entries
            .iter()
            .flatten()
            .any(|entry| self.menu_command_is_active(entry.command, cx));
        // The project menu grows up out of its switcher and is exactly as wide as it, inside the
        // navigation row rather than spilling into adjacent controls.
        let switcher = (current.target == MenuTarget::ProjectSwitcher)
            .then(|| {
                self.menu_anchors
                    .borrow()
                    .iter()
                    .find(|(target, _)| *target == MenuTarget::ProjectSwitcher)
                    .map(|(_, bounds)| bounds.size.width)
            })
            .flatten();
        let width = switcher
            .or(menu_width(current.target).map(px))
            .unwrap_or_else(|| {
                context_menu_width(
                    &entries,
                    entries
                        .iter()
                        .flatten()
                        .any(|entry| self.menu_command_is_active(entry.command, cx)),
                    &typography,
                    window,
                    cx,
                )
            });
        let workspace = cx.entity().downgrade();
        // Like a native menu, use the window's height before scrolling (Kit stops at half of it);
        // the anchored layer then slides the menu up to fit. The menu card adds its own padding.
        let tallest = window.viewport_size().height - ui::space().sm * 4.0;
        let popup = PopupMenu::build(window, cx, |menu, _, menu_cx| {
            let mut menu = menu
                .min_w(width)
                .max_w(width)
                .max_h(tallest)
                .scrollable(true);
            if current.target == MenuTarget::FindingPicker
                && let Some((evidence, _)) = &self.findings.pending_evidence
            {
                menu = menu.label(rust_i18n::t!("ui.evidence.save_preview").to_string());
                for item in evidence.iter().take(3) {
                    let scope = match (item.request.is_empty(), item.response.is_empty()) {
                        (false, false) => "ui.evidence.request_response",
                        (true, _) => "ui.evidence.response_only",
                        _ => "ui.evidence.request_only",
                    };
                    menu = menu.label(format!(
                        "{} · {}",
                        rust_i18n::t!(scope),
                        item.source.as_deref().unwrap_or(&item.label)
                    ));
                    let raw = if item.request.is_empty() {
                        &item.response
                    } else {
                        &item.request
                    };
                    menu = menu.label(raw.lines().next().unwrap_or_default().to_owned());
                }
                if evidence.len() > 3 {
                    menu = menu.label(items(evidence.len()));
                }
                menu = menu.separator();
            }
            for (index, entry) in entries.into_iter().enumerate() {
                let Some(entry) = entry else {
                    menu = menu.separator();
                    continue;
                };
                let command = entry.command;
                let enabled = self.menu_command_is_enabled(command, menu_cx);
                let selected = self.menu_command_is_active(command, menu_cx);
                let owner = workspace.clone();
                let input = current.editor.clone();
                let label: SharedString = crate::i18n::text(entry.label).into();
                let shortcut = entry.shortcut.clone();
                let font = if entry.mono {
                    typography.mono.clone()
                } else {
                    typography.ui.clone()
                };
                let swatch = entry
                    .swatch
                    .map(|colour| theme.tab_tint(colour.rgba(theme.dark), true));
                let danger = matches!(
                    command,
                    MenuCommand::ClearHistory(_)
                        | MenuCommand::ProjectDelete(_)
                        | MenuCommand::FindingDelete(_)
                        | MenuCommand::ResourceDelete(_)
                        | MenuCommand::LocalToolDelete(_)
                );
                let size = typography.ui_size;
                menu = menu.item(
                    PopupMenuItem::element(move |window, _| {
                        ui::popup_menu_content(("menu-item", index), enabled, check_column, window)
                            .test_support()
                            .debug_selector(move || format!("menu-item-{index}"))
                            .aria_label(label.clone())
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(ui::space().sm)
                            .font_family(font.clone())
                            .text_size(size)
                            .text_color(if !enabled {
                                theme.disabled
                            } else if danger {
                                theme.danger
                            } else {
                                theme.label
                            })
                            .cursor(crate::ui::action_cursor(enabled))
                            .when_some(swatch, |row, colour| {
                                row.child(
                                    ui::status_dot(colour, &theme)
                                        .debug_selector(|| "menu-lead".into())
                                        .w(px(ui::MENU_LEAD)),
                                )
                            })
                            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                            .when_some(shortcut.clone(), |row, shortcut| {
                                row.child(
                                    div()
                                        .flex_none()
                                        .text_color(theme.secondary)
                                        .child(shortcut),
                                )
                            })
                    })
                    .disabled(!enabled)
                    .checked(selected)
                    .on_click(move |_, window, cx| {
                        if enabled {
                            owner
                                .update(cx, |this, cx| {
                                    if let (MenuCommand::Edit(op, TextField::Input), Some(editor)) =
                                        (command, input.clone())
                                    {
                                        this.run_editor_edit(op, editor, window, cx);
                                    } else {
                                        this.run_menu_command(command, window, cx);
                                    }
                                })
                                .ok();
                        }
                    }),
                );
            }
            menu
        });
        self.menu_subscription = Some(cx.subscribe(
            &popup,
            |this, _, _: &gpui_kit::DismissEvent, cx| {
                this.close_context_menu(cx);
            },
        ));
        self.pending_menu_focus = Some(popup.read(cx).focus_handle(cx));
        if let Some(menu) = self.context_menu.as_mut() {
            menu.popup = Some(popup);
        }
        cx.notify();
    }
    pub(super) fn render_context_menu(
        &self,
        menu: &ContextMenu,
        _: &Theme,
        _: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let menu_element = div()
            .id("context-menu")
            .debug_selector(|| "context-menu".into())
            .flex()
            .flex_col()
            .children(menu.popup.clone());
        // A short fade, so the menu grows out of what opened it.
        let menu_element = ui::fade_in(menu_element, "context-menu-fade", 110, cx.reduce_motion());
        gpui_kit::deferred(
            gpui_kit::anchored()
                .position(menu.position)
                .anchor(menu.anchor)
                .snap_to_window_with_margin(ui::space().sm)
                .child(menu_element),
        )
        .with_priority(1)
    }
}
/// Measure translated labels with their rendered fonts, including shortcut and check columns.
fn context_menu_width(
    entries: &[Option<MenuEntry>],
    checks: bool,
    typography: &Typography,
    window: &Window,
    cx: &App,
) -> gpui_kit::Pixels {
    let measure = |text: SharedString, family: SharedString| {
        let run = gpui_kit::TextRun {
            len: text.len(),
            font: gpui_kit::font(family),
            color: cx.global::<Theme>().label.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text, typography.ui_size, &[run], None)
            .width
    };
    let mut width = px(CONTEXT_MENU_MIN_WIDTH);
    for entry in entries.iter().flatten() {
        let label = crate::i18n::text(entry.label.clone()).into();
        let family = if entry.mono {
            typography.mono.clone()
        } else {
            typography.ui.clone()
        };
        let mut row = measure(label, family) + ui::space().sm * 3.0;
        if let Some(shortcut) = &entry.shortcut {
            row += measure(shortcut.clone(), typography.ui.clone()) + ui::space().md;
        }
        if entry.swatch.is_some() {
            row += px(ui::MENU_LEAD) + ui::space().sm;
        }
        if checks {
            row += px(ui::MENU_LEAD) + ui::space().xs;
        }
        width = width.max(row);
    }
    // Round outward to the spacing grid so glyphs never lose their final pixel.
    px((f32::from(width) / 4.0).ceil() * 4.0).min(px(CONTEXT_MENU_MAX_WIDTH))
}
const CONTEXT_MENU_MIN_WIDTH: f32 = 160.0;
const CONTEXT_MENU_MAX_WIDTH: f32 = 360.0;
pub(super) const TABS_MENU_WIDTH: f32 = 340.0;
pub(super) const BATCH_MENU_WIDTH: f32 = 200.0;
pub(super) fn menu_width(target: MenuTarget) -> Option<f32> {
    match target {
        MenuTarget::AllTabs => Some(TABS_MENU_WIDTH),
        MenuTarget::FindingPicker => Some(CONTEXT_MENU_MAX_WIDTH),
        MenuTarget::ForwardBatch | MenuTarget::DropBatch => Some(BATCH_MENU_WIDTH),
        _ => None,
    }
}
