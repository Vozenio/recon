use super::message_area::{
    MIN_CARD_HEIGHT as MIN_PANE_HEIGHT, MessageArea, Place, REQUEST_MIN_WIDTH as MIN_REQUEST_WIDTH,
    RESPONSE_MIN_WIDTH as MIN_RESPONSE_WIDTH, Split, divider_limits,
};
pub(super) use super::settings_controls::{
    CONTROL_LANE, font_preview, setting_row, setting_row_with, settings_group,
};
use super::*;
use crate::theme::{Theme, Typography, tint};
use crate::ui::{self};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, FocusHandle, Focusable, IntoElement, Window, div, prelude::*, px};
impl Focusable for Workspace {
    fn focus_handle(&self, _: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The system names the window by where it is: Mission Control, the Window menu and the
        // window switcher show it even though the toolbar draws no title.
        let title = self.window_title();
        if self.shown_window_title != title {
            window.set_window_title(&title);
            self.shown_window_title = title;
        }
        let undo_label =
            if self.tool == Tool::Resources && self.resource_list_focus().is_focused(window) {
                self.resource_undo_label()
            } else if self.tool == Tool::Findings
                && (self.findings.ui.list_focus.is_focused(window)
                    || self.findings.ui.detail_focus.is_focused(window))
            {
                self.findings_undo_label()
            } else {
                None
            };
        if self.native_undo_label != undo_label {
            self.native_undo_label = undo_label;
            self.refresh_menus(cx);
        }
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let repeater = self.tool == REPEATER;
        let viewport = window.viewport_size();
        let (panes_width, panes_height) = self.repeater_room(window);
        let drawn = if self.sidebar_is_compact(window) {
            Layout::Tabs
        } else {
            super::message_area::drawn_layout(
                self.settings.window.layout,
                panes_width,
                panes_height,
            )
        };
        let stacked = drawn == Layout::Rows;
        let stacked_split = window.use_keyed_state("stacked-panes", cx, |_, _| {
            gpui_kit::component::ResizableState::default()
        });
        if repeater {
            self.settle_message_area(Place::Repeater, drawn, window, cx);
            if stacked {
                self.remember_stacked_split(&stacked_split, cx);
            }
            self.keep_repeater_centred(drawn, &stacked_split, window, cx);
        }
        if let Some(which) = self.history_on_screen() {
            let (width, height) = self.history_message_room(which, window, cx);
            let drawn =
                super::message_area::drawn_layout(self.settings.window.layout, width, height);
            self.settle_message_area(Place::History(which), drawn, window, cx);
        }
        if self.evidence_on_screen() {
            let drawn = self.evidence_layout(window, cx);
            self.settle_message_area(Place::Evidence, drawn, window, cx);
        }
        if self.mcp_http_on_screen() {
            self.settle_message_area(Place::Mcp, self.mcp_http_layout(window), window, cx);
        }
        let translucent = self.settings.appearance.translucent;
        let solid = |color: gpui_kit::Rgba| gpui_kit::Rgba { a: 1.0, ..color };
        let content_surface = content_surface(&theme, translucent);
        // Keep the light sidebar white even when the window material is visible.
        let sidebar_surface = if translucent && theme.dark {
            crate::theme::tint(theme.navigation_surface(), SIDEBAR_GLASS_ALPHA)
        } else {
            solid(theme.navigation_surface())
        };
        self.apply_focus(window, cx);
        // Paint the shared base once; permanent work regions supply opaque content surfaces.
        let root = div()
            .size_full()
            .relative()
            .bg(content_surface)
            .text_color(theme.label)
            .font_family(typography.ui.clone())
            .text_size(typography.ui_size)
            // UI text owns its line box; never inherit a tight code/editor line height.
            .line_height(gpui_kit::relative(1.5))
            .flex()
            .track_focus(&self.focus_handle)
            .key_context(if self.tool == Tool::Settings {
                "ReconWorkspace Settings"
            } else if self.tool == PROXY {
                "ReconWorkspace Proxy"
            } else if self.tool == REPEATER {
                "ReconWorkspace Repeater"
            } else if self.tool == Tool::Resources {
                "ReconWorkspace Resources"
            } else if self.tool == Tool::Findings {
                "ReconWorkspace ReconFindings"
            } else {
                "ReconWorkspace"
            })
            .on_action(cx.listener(Self::toggle_palette))
            .on_action(cx.listener(Self::show_shortcuts))
            .on_action(cx.listener(Self::open_documentation))
            .on_action(cx.listener(Self::select_tool_action))
            .on_action(cx.listener(Self::open_tab_action))
            .on_action(cx.listener(Self::send))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::new_tab))
            .when(self.tool == Tool::Resources, |view| {
                view.on_action(cx.listener(Self::new_resource))
            })
            .when(self.tool == Tool::Findings, |view| {
                view.on_action(cx.listener(|this, _: &NewFinding, window, cx| {
                    if !(window.root::<gpui_kit::base::Root>().flatten().is_some()
                        && window.has_active_dialog(cx))
                        && this.documents.confirm_link.is_none()
                    {
                        this.new_finding(cx);
                    }
                }))
            })
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::close_other_tabs_action))
            .on_action(cx.listener(Self::set_tab_colour_action))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::select_tab_action))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::toggle_find_case))
            .on_action(cx.listener(Self::toggle_find_word))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::history_back))
            .on_action(cx.listener(Self::history_forward))
            .on_action(cx.listener(Self::capture_repeater_evidence_action))
            .on_action(cx.listener(Self::compare_previous_difference_action))
            .on_action(cx.listener(Self::compare_next_difference_action))
            .on_action(cx.listener(Self::compare_toggle_differences_action))
            .on_action(cx.listener(Self::compare_toggle_baseline_action))
            .on_action(cx.listener(Self::compare_toggle_rules_action))
            .on_action(cx.listener(Self::copy_as_curl))
            .on_action(cx.listener(Self::paste_from_curl))
            .on_action(cx.listener(Self::save_response))
            .on_action(cx.listener(Self::save_current))
            .on_action(
                cx.listener(|this, action: &crate::editor::OpenContextMenu, _, cx| {
                    this.open_context_menu(action.position, MenuTarget::Text(TextField::Input), cx);
                    action
                        .editor
                        .update(cx, |editor, cx| editor.retain_menu_selection(true, cx));
                    if let Some(menu) = this.context_menu.as_mut() {
                        menu.editor = Some(action.editor.clone());
                    }
                }),
            )
            .on_action(cx.listener(Self::copy_response_body))
            .on_action(cx.listener(Self::format_request))
            .on_action(cx.listener(Self::url_encode_selection))
            .on_action(cx.listener(Self::url_decode_selection))
            .on_action(cx.listener(Self::base64_encode_selection))
            .on_action(cx.listener(Self::base64_decode_selection))
            .on_action(cx.listener(Self::toggle_request_wrap))
            .on_action(cx.listener(Self::toggle_response_wrap))
            .on_action(cx.listener(Self::toggle_follow_redirects))
            .on_action(cx.listener(Self::add_request_header))
            .on_action(cx.listener(Self::minify_request))
            .on_action(cx.listener(Self::change_method))
            .on_action(cx.listener(Self::reopen_tab))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::close_settings))
            .on_action(cx.listener(Self::toggle_default_redirects))
            .on_action(cx.listener(Self::toggle_default_wrap))
            .on_action(cx.listener(Self::toggle_translucent))
            .on_action(cx.listener(Self::follow_redirect))
            .on_action(cx.listener(Self::rename_tab))
            .on_action(cx.listener(Self::commit_rename))
            .on_action(cx.listener(Self::cancel_rename))
            .on_action(cx.listener(Self::commit_project_rename_action))
            .on_action(cx.listener(Self::cancel_project_rename_action))
            .on_action(cx.listener(Self::minimize))
            .on_action(cx.listener(Self::zoom))
            .on_action(cx.listener(Self::about))
            .on_action(cx.listener(Self::send_feedback))
            .on_action(cx.listener(Self::release_notes))
            .on_action(cx.listener(Self::check_for_updates))
            .on_action(cx.listener(Self::html_encode_selection))
            .on_action(cx.listener(Self::html_decode_selection))
            .on_action(cx.listener(Self::toggle_layout))
            .on_action(cx.listener(Self::layout_side_by_side))
            .on_action(cx.listener(Self::layout_stacked))
            .on_action(cx.listener(Self::layout_tabs))
            .on_action(cx.listener(Self::send_to_repeater))
            .on_action(cx.listener(Self::select_all_rows))
            .on_action(cx.listener(Self::extend_selection_up))
            .on_action(cx.listener(Self::extend_selection_down))
            .on_action(cx.listener(Self::edit_target))
            .on_action(cx.listener(Self::commit_target))
            .on_action(cx.listener(Self::cancel_target))
            .on_action(cx.listener(Self::open_logger))
            .on_action(cx.listener(Self::commit_evidence_name))
            .on_action(cx.listener(Self::cancel_evidence_name))
            .on_action(cx.listener(|this, _: &OpenFindings, _, cx| this.select_tool(FINDINGS, cx)))
            .on_action(
                cx.listener(|this, _: &OpenProjects, _, cx| this.select_tool(Tool::Projects, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenMcp, _, cx| this.select_tool(MCP, cx)))
            .on_action(cx.listener(|this, _: &ExportHar, _, cx| this.export_har(cx)))
            .on_action(
                cx.listener(|this, _: &ExportFindingsReport, _, cx| {
                    this.export_findings_report(cx)
                }),
            )
            .on_action(cx.listener(Self::clear_log_action))
            .on_action(cx.listener(Self::regenerate_mcp_token_action))
            .on_action(cx.listener(Self::reset_proxy_action))
            .on_action(cx.listener(Self::commit_proxy_port_field))
            .on_action(cx.listener(Self::commit_size))
            .on_action(cx.listener(Self::increase_size))
            .on_action(cx.listener(Self::decrease_size))
            .on_action(cx.listener(Self::commit_mcp_port_field))
            .on_action(cx.listener(Self::add_host))
            .on_action(cx.listener(Self::check_filter))
            .on_action(cx.listener(Self::next_completion))
            .on_action(cx.listener(Self::previous_completion))
            .on_action(cx.listener(Self::accept_completion))
            .on_action(cx.listener(Self::open_proxy))
            .on_action(cx.listener(Self::toggle_proxy))
            .on_action(cx.listener(Self::toggle_intercept))
            .on_action(cx.listener(Self::clear_proxy_history_action))
            .on_action(cx.listener(Self::forward_held))
            .on_action(cx.listener(Self::drop_held))
            .on_action(cx.listener(Self::save_root_certificate))
            .on_action({
                let stacked_split = stacked_split.clone();
                cx.listener(move |this, action: &ResetSplit, window, cx| {
                    this.reset_split(action, &stacked_split, window, cx);
                })
            });
        // The title row now lives in the full-width toolbar that chrome_column puts above the
        // sidebar-and-content row, so the content column starts with its own page.
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col();
        let status = |this: &Self, content: gpui_kit::Div, cx: &mut Context<Self>| {
            content.child(this.render_status_bar(&theme, &typography, cx))
        };
        let bulk_focus = Self::confirmation_focus_state("bulk-confirm-focus", window, cx);
        let (bulk_panel, _) = Self::confirmation_handles(&bulk_focus, cx);
        self.step_confirmation_focus(self.bulk_confirm.is_some(), &bulk_focus, window, cx);
        let approvals =
            std::cell::RefCell::new(self.render_approval_overlay(&theme, &typography, window, cx));
        let document_link = std::cell::RefCell::new(self.render_document_link_confirmation(
            &theme,
            &typography,
            window,
            cx,
        ));
        let menu_window = window.window_handle();
        let menu = |this: &Self, root: gpui_kit::Div, cx: &mut Context<Self>| match this
            .context_menu
            .clone()
        {
            Some(menu) if menu.window == menu_window => {
                root.child(this.render_context_menu(&menu, &theme, &typography, cx))
            }
            Some(_) => root,
            None => root,
        };
        let menu = |this: &Self, root: gpui_kit::Div, cx: &mut Context<Self>| {
            let root = menu(
                this,
                root.children(approvals.borrow_mut().take())
                    .children(document_link.borrow_mut().take()),
                cx,
            );
            let root =
                root.children(this.render_bulk_confirmation(&theme, &typography, &bulk_panel, cx));
            let root = if this.palette.open {
                root.child(this.render_palette(&theme, &typography, viewport, cx))
            } else {
                root
            };
            let root = if this.shortcuts.open {
                root.child(this.render_shortcuts(&theme, &typography, cx))
            } else {
                root
            };
            #[cfg(windows)]
            let root = div()
                .size_full()
                .flex()
                .flex_col()
                .font_family(typography.ui.clone())
                .text_size(typography.ui_size)
                .bg(theme.toolbar())
                .text_color(theme.label)
                .child(
                    div()
                        .h(px(ui::APPLICATION_MENU_HEIGHT))
                        .flex_none()
                        .cursor(crate::ui::action_cursor(true))
                        .border_b_1()
                        .border_color(theme.hairline())
                        .child(this.menu_bar.clone()),
                )
                .child(root.flex_1().min_h_0());
            root
        };
        let mut token_panel = None;
        let page = match self.tool {
            Tool::Settings => Some(self.render_settings(window, cx).into_any_element()),
            Tool::Dashboard => Some(
                self.render_dashboard(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Logger => Some(
                self.render_history(Which::Logger, &theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Proxy => Some(
                self.render_proxy(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Target => Some(
                self.render_target(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Comparer => {
                self.ensure_comparer_panes(window, cx);
                Some(
                    self.render_comparer(&theme, &typography, window, cx)
                        .into_any_element(),
                )
            }
            Tool::Intruder => Some(
                self.render_intruder(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Decoder => Some(
                self.render_decoder(&theme, &typography, cx)
                    .into_any_element(),
            ),
            Tool::Findings => Some(
                self.render_findings(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Mcp => {
                let focus = Self::confirmation_focus_state("regenerate-token-focus", window, cx);
                let (panel, trigger) = Self::confirmation_handles(&focus, cx);
                self.step_confirmation_focus(self.mcp.confirm_regenerate_token, &focus, window, cx);
                token_panel = Some(panel);
                Some(
                    self.render_mcp(&theme, &typography, &trigger, window, cx)
                        .into_any_element(),
                )
            }
            Tool::Resources => Some(
                self.render_resources(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Projects => Some(
                self.render_projects(&theme, &typography, window, cx)
                    .into_any_element(),
            ),
            Tool::Repeater => None,
        };
        // A page fades in when the tool changes, so switching reads as a change of page and not a
        // flash of different content; it keeps its own state while it is shown.
        let page = page.map(|page| {
            if self.tool == Tool::Settings {
                return page;
            }
            ui::fade_in(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(page),
                ("page-fade", self.tool as usize),
                120,
                cx.reduce_motion(),
            )
        });
        if let Some(page) = page {
            let mut root = root.child(self.render_workspace_content(
                status(self, content.child(page), cx),
                sidebar_surface,
                &theme,
                window,
                cx,
            ));
            if let Some(panel) = token_panel {
                root = root
                    .children(self.render_regenerate_confirmation(&theme, &typography, &panel, cx))
                    .children(self.render_tool_confirmation(&theme, &typography, window, cx));
            }
            return menu(self, root, cx);
        }
        // One card holds Repeater's top level: the tabs, and below them the current tab's
        // own history, target and Send, so the target reads as belonging to the tab above it.
        self.hoist_top_bar(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(ui::TAB_HEIGHT))
                        .px(px(ui::BAND_INSET))
                        .flex()
                        .items_center()
                        .child(self.render_request_tabs(&theme, &typography, window, cx)),
                )
                .child(
                    div()
                        .debug_selector(|| "repeater-target-bar".into())
                        .h(px(ui::REPEATER_ROW_HEIGHT))
                        .px(px(ui::BAND_INSET))
                        .flex()
                        .items_center()
                        .child(self.render_toolbar(&theme, &typography, window, cx)),
                ),
        );
        let content = content
            .child({
                let (request_floor, request_ceiling) =
                    divider_limits(panes_width, MIN_REQUEST_WIDTH, MIN_RESPONSE_WIDTH);
                let (height_floor, request_height_ceiling) =
                    divider_limits(panes_height, MIN_PANE_HEIGHT, MIN_PANE_HEIGHT);
                let even_width = panes_width / 2.0;
                let even_height = panes_height / 2.0;
                let area = MessageArea {
                    width: panes_width,
                    place: Place::Repeater,
                    request: self.request_card(&theme, &typography, window, cx),
                    response: self.response_card(&theme, &typography, window, cx),
                    columns: Split {
                        state: self.resize_state.clone(),
                        size: self
                            .settings
                            .window
                            .request_size
                            .unwrap_or(even_width)
                            .clamp(request_floor, request_ceiling),
                        range: request_floor..request_ceiling,
                        rest_min: MIN_RESPONSE_WIDTH,
                    },
                    rows: Split {
                        state: stacked_split.clone(),
                        size: self
                            .settings
                            .window
                            .request_height
                            .unwrap_or(even_height)
                            .clamp(height_floor, request_height_ceiling),
                        range: height_floor..request_height_ceiling,
                        rest_min: MIN_PANE_HEIGHT,
                    },
                };
                div().flex_1().min_h_0().flex().child({
                    let message = self.render_message_area(area, &theme, &typography, cx);
                    self.render_repeater_workbench(message, &theme, &typography, window, cx)
                })
            })
            .child(self.render_status_bar(&theme, &typography, cx));
        let root =
            root.child(self.render_workspace_content(content, sidebar_surface, &theme, window, cx));
        menu(self, root, cx)
    }
}
impl Workspace {
    /// "Tool — Project", the window's name outside the app.
    pub(super) fn window_title(&self) -> String {
        format!(
            "{} — {}",
            crate::i18n::text(self.tool.label()),
            self.current_project.name()
        )
    }
    /// The message area fills the Repeater workspace between its target card and status bar.
    pub(super) fn repeater_room(&self, window: &Window) -> (f32, f32) {
        if let Some(room) = self.measured_repeater_room() {
            return room;
        }
        let viewport = window.viewport_size();
        let content_width = f32::from(viewport.width) - self.sidebar_width(window);
        (
            content_width,
            f32::from(viewport.height)
                - ui::APPLICATION_MENU_HEIGHT
                - ui::REPEATER_TOP_HEIGHT
                - self.status_bar_height(),
        )
    }
    /// The even split of the Repeater's room, held inside the same limits the panels use.
    pub(super) fn repeater_even(&self, window: &Window) -> (f32, f32) {
        let (width, height) = self.repeater_room(window);
        let (width_floor, width_ceiling) =
            divider_limits(width, MIN_REQUEST_WIDTH, MIN_RESPONSE_WIDTH);
        let (height_floor, height_ceiling) =
            divider_limits(height, MIN_PANE_HEIGHT, MIN_PANE_HEIGHT);
        (
            (width / 2.0).clamp(width_floor, width_ceiling),
            (height / 2.0).clamp(height_floor, height_ceiling),
        )
    }
    /// Until a divider is dragged it follows the window and stays in the middle.
    fn keep_repeater_centred(
        &self,
        drawn: Layout,
        stacked_split: &Entity<gpui_kit::component::ResizableState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (width, height) = self.repeater_room(window);
        let (even_width, even_height) = self.repeater_even(window);
        let mut moved = false;
        // Kit emits Resized on release; detect live drags before centring can undo them.
        if drawn == Layout::Columns && self.settings.window.request_size.is_none() {
            moved |= self
                .columns_hold
                .keep(&self.resize_state, even_width, width, window, cx);
        }
        if drawn == Layout::Rows && self.settings.window.request_height.is_none() {
            moved |= self
                .rows_hold
                .keep(stacked_split, even_height, height, window, cx);
        }
        if moved {
            // The panel group rescales to its container after a move; look again afterwards.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
    }
    fn remember_stacked_split(
        &mut self,
        state: &Entity<gpui_kit::component::ResizableState>,
        cx: &mut Context<Self>,
    ) {
        if self.settings.window.request_height.is_none()
            && self.measured_repeater_room().is_some_and(|(_, height)| {
                let actual: f32 = state
                    .read(cx)
                    .sizes()
                    .iter()
                    .map(|size| f32::from(*size))
                    .sum();
                (actual - height).abs() > 3.0
            })
        {
            return;
        }
        let Some(first) = state.read(cx).sizes().first().copied() else {
            return;
        };
        let size = f32::from(first);
        if size < MIN_PANE_HEIGHT {
            return;
        }
        match self.settings.window.request_height {
            Some(stored) if (size - stored).abs() < 0.5 => return,
            // Our own centring moved the divider; that is not the user's choice.
            None if self.rows_hold.is_echo(size) => return,
            _ => {}
        }
        self.settings.window.request_height = Some(size);
        self.hold_wrap_while_dragging(cx);
        self.schedule_save(cx);
    }
    pub(super) fn remember_history_size(
        &mut self,
        state: &Entity<gpui_kit::component::ResizableState>,
        which: HistorySplit,
        cx: &mut Context<Self>,
    ) {
        let panel = match which {
            HistorySplit::Detail => 1,
            _ => 0,
        };
        let Some(size) = state.read(cx).sizes().get(panel).copied() else {
            return;
        };
        let size = f32::from(size);
        let window = &mut self.settings.window;
        let (floor, slot) = match which {
            HistorySplit::Width => (MIN_REQUEST_WIDTH, &mut window.history_request_size),
            HistorySplit::Stack => (MIN_PANE_HEIGHT, &mut window.history_request_height),
            HistorySplit::Detail => (MIN_PANE_HEIGHT, &mut window.history_detail_height),
        };
        if size < floor || slot.is_some_and(|held| (size - held).abs() < 0.5) {
            return;
        }
        *slot = Some(size);
        self.schedule_save(cx);
    }
    pub(super) fn log_request_width(&self, window: &Window) -> f32 {
        let sidebar = self.sidebar_width(window);
        let room = f32::from(window.viewport_size().width) - sidebar;
        let (floor, ceiling) = divider_limits(room, MIN_REQUEST_WIDTH, MIN_RESPONSE_WIDTH);
        (room / 2.0).clamp(floor, ceiling)
    }
}
/// How much of the dark sidebar's chrome colour stays over the window material.
pub(super) const SIDEBAR_GLASS_ALPHA: f32 = 0.45;
pub(super) fn content_surface(theme: &Theme, translucent: bool) -> gpui_kit::Rgba {
    if translucent {
        tint(theme.grouped(), 0.88)
    } else {
        gpui_kit::Rgba {
            a: 1.0,
            ..theme.grouped()
        }
    }
}
pub(super) const DRAG_REGION_MIN: f32 = 72.0;
pub(super) struct TabStrip {
    pub(super) scroll: gpui_kit::ScrollHandle,
    pub(super) shown: usize,
    /// The track fills the bar once the tabs outgrow it, and stays filled until a tab closes.
    pub(super) filled: bool,
    pub(super) tabs: usize,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HistorySplit {
    /// Request against response, side by side.
    Width,
    /// Request above response, stacked.
    Stack,
    /// The request and response area under the table.
    Detail,
}
