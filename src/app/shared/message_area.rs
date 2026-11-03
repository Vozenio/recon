use super::logger_view::Which;
use super::message_host::Host;
use super::{MenuTarget, MessageMenu, Pane, Workspace};
use crate::assets::Icon;
use crate::editor::Editor;
use crate::settings::Layout;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::{
    AnyElement, Context, Div, Entity, IntoElement, SharedString, Window, div, prelude::*, px,
};
pub(super) const CARD_MIN_WIDTH: f32 = 300.0;
pub(super) const REQUEST_MIN_WIDTH: f32 = CARD_MIN_WIDTH + 20.0;
pub(super) const RESPONSE_MIN_WIDTH: f32 = CARD_MIN_WIDTH + 20.0;
pub(super) const MIN_CARD_HEIGHT: f32 = 120.0;
pub(super) const SIDE_BY_SIDE_MIN_WIDTH: f32 = 720.0;
pub(super) const STACKED_MIN_HEIGHT: f32 = 310.0;
pub(super) fn drawn_layout(preferred: Layout, width: f32, height: f32) -> Layout {
    match preferred {
        Layout::Columns if width < SIDE_BY_SIDE_MIN_WIDTH => Layout::Tabs,
        Layout::Rows if height < STACKED_MIN_HEIGHT => Layout::Tabs,
        layout => layout,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Repeater,
    History(Which),
    Evidence,
    Mcp,
    Target,
}
impl Place {
    pub(super) fn id(self, name: &str) -> SharedString {
        match self {
            Place::Repeater => SharedString::from(name.to_string()),
            Place::History(which) => which.id(name),
            Place::Evidence => SharedString::from(format!("evidence-{name}")),
            Place::Mcp => SharedString::from(format!("mcp-http-{name}")),
            Place::Target => SharedString::from(format!("target-{name}")),
        }
    }
    fn card_selector(self, pane: Pane) -> SharedString {
        match (self, pane) {
            (Place::Repeater, Pane::Request) => "request-pane".into(),
            (Place::Repeater, Pane::Response) => "response-pane".into(),
            (Place::History(which), Pane::Request) => which.id("request-card"),
            (Place::History(which), Pane::Response) => which.id("response-card"),
            (Place::Evidence, Pane::Request) => "evidence-request-card".into(),
            (Place::Evidence, Pane::Response) => "evidence-response-card".into(),
            (Place::Mcp, Pane::Request) => "mcp-http-request-card".into(),
            (Place::Mcp, Pane::Response) => "mcp-http-response-card".into(),
            (Place::Target, Pane::Request) => "target-request-card".into(),
            (Place::Target, Pane::Response) => "target-response-card".into(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MessageState {
    pub(super) side: Pane,
    pub(super) drawn: Layout,
}
impl Default for MessageState {
    fn default() -> Self {
        Self {
            side: Pane::Request,
            drawn: Layout::Columns,
        }
    }
}
pub(super) struct MessageCard {
    pub(super) status: Option<AnyElement>,
    pub(super) views: AnyElement,
    pub(super) tools: Vec<AnyElement>,
    pub(super) actions: Vec<AnyElement>,
    pub(super) close: Option<AnyElement>,
    pub(super) find: Option<AnyElement>,
    pub(super) body: AnyElement,
}
impl MessageCard {
    pub(super) fn new(
        views: impl IntoElement,
        tools: Vec<AnyElement>,
        body: impl IntoElement,
    ) -> Self {
        Self {
            status: None,
            views: views.into_any_element(),
            tools,
            actions: Vec::new(),
            close: None,
            find: None,
            body: body.into_any_element(),
        }
    }
}
/// Keeps an even split even while the window changes size. A divider is a pixel size, so
/// after the window grows the extra width would all land on the last panel and leave the
/// divider left of centre. Until the user drags it, the divider is put back in the middle.
#[derive(Default)]
pub(super) struct SplitHold {
    /// The size this code last set (or saw) for the first panel, and the room it was set for.
    last: std::cell::Cell<Option<(f32, f32)>>,
    dragged: std::cell::Cell<bool>,
    /// Set when this hold moved the divider and cleared by the next `keep` or `follow`: the resize
    /// events that arrive in between are ours, not the user's.
    programmatic: std::cell::Cell<bool>,
    /// Set when the last `settle` moved the divider: the panel group then rescales itself
    /// to its container, which can land a few pixels off. That is not a drag either.
    just_moved: std::cell::Cell<bool>,
}
impl SplitHold {
    /// The size this hold last set for the first panel.
    pub(super) fn last_set(&self) -> Option<f32> {
        self.last.get().map(|(size, _)| size)
    }
    /// Starts over: the next `keep` centres the divider whatever happened before.
    pub(super) fn reset(&self) {
        self.dragged.set(false);
        self.last.set(None);
        self.programmatic.set(false);
        self.just_moved.set(false);
    }
    /// Whether a resize event that has just arrived is the echo of this hold's own move.
    pub(super) fn is_echo(&self, size: f32) -> bool {
        self.last.get().is_none()
            || self.programmatic.get()
            || self.last_set().is_some_and(|set| (size - set).abs() <= 2.0)
    }
    pub(super) fn keep(
        &self,
        state: &Entity<ResizableState>,
        desired: f32,
        room: f32,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> bool {
        self.programmatic.set(false);
        self.settle(state, desired, room, true, window, cx)
    }
    /// Like `keep`, for callers that learn about drags some other way: it never decides
    /// on its own that the user dragged, it only moves the divider to `desired`. Returns
    /// whether it moved: the panel group rescales itself to its container after a move, so
    /// the caller should draw once more to check the result.
    pub(super) fn follow(
        &self,
        state: &Entity<ResizableState>,
        desired: f32,
        room: f32,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> bool {
        self.programmatic.set(false);
        self.settle(state, desired, room, false, window, cx)
    }
    fn settle(
        &self,
        state: &Entity<ResizableState>,
        desired: f32,
        room: f32,
        detect_drag: bool,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> bool {
        if detect_drag && self.dragged.get() {
            return false;
        }
        let Some(current) = state.read(cx).sizes().first().map(|size| f32::from(*size)) else {
            self.last.set(Some((desired, room)));
            return false;
        };
        let settling = self.just_moved.replace(false);
        if detect_drag
            && !settling
            && let Some((set, set_for)) = self.last.get()
            && (set_for - room).abs() < 0.5
            && (current - set).abs() > 2.0
        {
            // Same window as when it was set, but the panel moved: the user dragged it.
            self.dragged.set(true);
            return false;
        }
        let moved = (current - desired).abs() > 1.0;
        if moved {
            self.just_moved.set(true);
            self.programmatic.set(true);
            state.update(cx, |state, cx| {
                state.resize_panel(0, px(desired), window, cx)
            });
        }
        self.last.set(Some((desired, room)));
        moved
    }
}

/// Where the shared divider may sit while both workspace panes keep their minimum.
pub(super) fn divider_limits(room: f32, first_min: f32, rest_min: f32) -> (f32, f32) {
    let floor = first_min;
    (floor, (room - rest_min).max(floor))
}

pub(super) struct Split {
    pub(super) state: Entity<ResizableState>,
    pub(super) size: f32,
    pub(super) range: std::ops::Range<f32>,
    pub(super) rest_min: f32,
}
pub(super) struct MessageArea {
    pub(super) place: Place,
    pub(super) width: f32,
    pub(super) request: MessageCard,
    pub(super) response: MessageCard,
    pub(super) columns: Split,
    pub(super) rows: Split,
}
fn title(pane: Pane) -> &'static str {
    match pane {
        Pane::Request => "Request",
        Pane::Response => "Response",
    }
}
/// Header room, at the default text size, that the title, four view tabs, Wrap, Find and the
/// three layout buttons need on one line; narrower cards drop the layout buttons first.
const MESSAGE_CONTROL_ROOM: f32 = 560.0;
/// Below this the tabs and title alone fill the header.
const MESSAGE_TOOLS_ROOM: f32 = 380.0;
pub(super) fn header_row(title: &'static str) -> Div {
    div()
        .debug_selector(move || format!("card-header-{}", title.to_lowercase()))
        .h(px(ui::CARD_TITLE_HEIGHT))
        .flex_none()
        .px(px(ui::BAND_INSET))
        .flex()
        .items_center()
        .gap(ui::space().xs)
}
pub(super) fn views_row(
    title: &'static str,
    views: impl IntoElement,
    tools: impl IntoIterator<Item = AnyElement>,
    theme: &Theme,
) -> Div {
    div()
        .debug_selector(move || format!("card-views-{}", title.to_lowercase()))
        .h(px(ui::CARD_VIEWS_HEIGHT))
        .flex_none()
        .pl(px(ui::BAND_INSET))
        .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
        .flex()
        .items_center()
        .gap(ui::space().xs)
        .border_b_1()
        .border_color(theme.hairline())
        .child(views)
        .child(div().flex_1().min_w(ui::space().xs))
        .children(tools)
}
pub(super) fn view_tabs(
    id: impl Into<gpui_kit::ElementId>,
    current: super::ResponseView,
    selector: impl Fn(&str) -> SharedString,
    theme: &Theme,
    cx: &gpui_kit::App,
    on_select: impl Fn(&usize, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let selected = super::ResponseView::ALL
        .iter()
        .position(|(view, _)| *view == current)
        .unwrap_or(0);
    let mut tabs = ui::segment_tabs(
        id,
        selected,
        ui::TabScale::View,
        theme,
        cx.global::<Typography>(),
    )
    .selector(selector("tabs"));
    for (view, label) in super::ResponseView::ALL {
        tabs = tabs.tab(label, selector(view.name()));
    }
    tabs.on_select(on_select).into_any_element()
}
pub(super) fn header_title(label: &'static str, theme: &Theme) -> Div {
    div()
        .flex_none()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(theme.label)
        .child(crate::i18n::text(label))
}
impl Workspace {
    pub(super) fn message_state(&self, place: Place) -> MessageState {
        match place {
            Place::Repeater => self.repeater.message,
            Place::History(which) => self.history(which).message,
            Place::Evidence => self.findings.ui.pane.message,
            Place::Mcp => self.mcp.message,
            Place::Target => self.target_tables.detail.message,
        }
    }
    fn message_state_mut(&mut self, place: Place) -> &mut MessageState {
        match place {
            Place::Repeater => &mut self.repeater.message,
            Place::History(which) => &mut self.history_mut(which).message,
            Place::Evidence => &mut self.findings.ui.pane.message,
            Place::Mcp => &mut self.mcp.message,
            Place::Target => &mut self.target_tables.detail.message,
        }
    }
    pub(super) fn message_editor(&self, place: Place, pane: Pane) -> Entity<Editor> {
        match place {
            Place::Repeater => {
                let tab = self.active_tab();
                match pane {
                    Pane::Request => tab.request_surface(),
                    Pane::Response => tab.response.clone(),
                }
            }
            Place::History(which) => self.history_editor(which, pane),
            Place::Evidence => self.host_editor(Host::Evidence, pane),
            Place::Mcp => self.host_editor(Host::Mcp, pane),
            Place::Target => self.host_editor(Host::Target, pane),
        }
    }
    fn message_find(&self, place: Place) -> Option<Pane> {
        match place {
            Place::Repeater => {
                let tab = self.active_tab();
                tab.find.open.then_some(tab.find.pane)
            }
            Place::History(which) => {
                let find = &self.history(which).find;
                find.open.then_some(find.pane)
            }
            Place::Mcp => self.mcp.http_find.open.then_some(self.mcp.http_find.pane),
            Place::Target => self
                .target_tables
                .detail
                .find
                .open
                .then_some(self.target_tables.detail.find.pane),
            Place::Evidence => {
                let find = &self.findings.ui.pane.find;
                find.open.then_some(find.pane)
            }
        }
    }
    fn retarget_message_find(&mut self, place: Place, pane: Pane, cx: &mut Context<Self>) {
        match place {
            Place::Repeater => self.retarget_find(pane, cx),
            Place::History(which) => self.retarget_host_find(Host::History(which), pane, cx),
            Place::Evidence => self.retarget_host_find(Host::Evidence, pane, cx),
            Place::Mcp => self.retarget_host_find(Host::Mcp, pane, cx),
            Place::Target => self.retarget_host_find(Host::Target, pane, cx),
        }
    }
    pub(super) fn focused_message_pane(
        &self,
        place: Place,
        window: &Window,
        cx: &gpui_kit::App,
    ) -> Option<Pane> {
        [Pane::Request, Pane::Response].into_iter().find(|pane| {
            self.message_editor(place, *pane)
                .read(cx)
                .focus_handle
                .is_focused(window)
        })
    }
    pub(super) fn settle_message_area(
        &mut self,
        place: Place,
        drawn: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drawn = if self.sidebar_is_compact(window) {
            Layout::Tabs
        } else {
            drawn
        };
        let before = self.message_state(place);
        let mut side = before.side;
        if drawn == Layout::Tabs {
            let focused = self.focused_message_pane(place, window, cx);
            if before.drawn != Layout::Tabs {
                if let Some(pane) = focused.or(self.message_find(place)) {
                    side = pane;
                }
            } else if let Some(pane) = focused
                && pane != side
            {
                cx.focus_view(&self.message_editor(place, side), window);
            }
            if self.message_find(place).is_some_and(|pane| pane != side) {
                self.retarget_message_find(place, side, cx);
            }
        }
        *self.message_state_mut(place) = MessageState { side, drawn };
    }
    pub(super) fn show_message_side(
        &mut self,
        place: Place,
        side: Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.message_state(place).side;
        if before == side {
            return;
        }
        let focused = self
            .message_editor(place, before)
            .read(cx)
            .focus_handle
            .is_focused(window);
        self.message_state_mut(place).side = side;
        if self.message_find(place).is_some() {
            self.retarget_message_find(place, side, cx);
        }
        if focused {
            cx.focus_view(&self.message_editor(place, side), window);
        }
        cx.notify();
    }
    fn layout_control(
        &self,
        place: Place,
        drawn: Layout,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut control = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(ui::space().xxs)
            .debug_selector({
                let id = place.id("layout-control");
                move || id.to_string()
            });
        for (layout, label) in Layout::ALL {
            let (glyph, name) = match layout {
                Layout::Columns => (Icon::Columns, "layout-columns"),
                Layout::Rows => (Icon::Rows, "layout-rows"),
                Layout::Tabs => (Icon::Tabs, "layout-tabs"),
            };
            let id = place.id(name);
            control = control.child(
                ui::toggle_button(id.clone(), glyph, layout == drawn, theme)
                    .debug_selector(move || id.to_string())
                    .named(label, None)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let pane = this
                            .message_find(place)
                            .unwrap_or(this.message_state(place).side);
                        this.set_layout(layout, cx);
                        cx.focus_view(&this.message_editor(place, pane), window);
                    })),
            );
        }
        control.into_any_element()
    }
    fn side_switch(
        &self,
        place: Place,
        side: Pane,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const SIDES: [Pane; 2] = [Pane::Request, Pane::Response];
        let index = SIDES.iter().position(|pane| *pane == side).unwrap_or(0);
        ui::segment_tabs(
            place.id("message-side"),
            index,
            ui::TabScale::Title,
            theme,
            typography,
        )
        .selector(place.id("message-side"))
        .tab(title(Pane::Request), place.id("message-side-request"))
        .tab(title(Pane::Response), place.id("message-side-response"))
        .on_select(cx.listener(move |this, index: &usize, window, cx| {
            this.show_message_side(place, SIDES[*index], window, cx)
        }))
        .into_any_element()
    }
    #[allow(clippy::too_many_arguments)]
    fn message_card(
        &self,
        place: Place,
        pane: Pane,
        lead: AnyElement,
        card: MessageCard,
        trailing: Vec<AnyElement>,
        width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let MessageCard {
            status,
            views,
            tools,
            find,
            body,
            ..
        } = card;
        // A card this narrow has no room for its tools beside the tabs; Wrap and Find stay in
        // the pane's menu and on their shortcuts.
        let tools = if width < MESSAGE_TOOLS_ROOM {
            Vec::new()
        } else {
            tools
        };
        let target = match place {
            Place::Repeater => MenuTarget::Pane(pane),
            Place::History(which) => MenuTarget::HistoryPane(which, pane),
            Place::Evidence => MenuTarget::Evidence(pane),
            Place::Mcp => MenuTarget::McpMessage(pane),
            Place::Target => MenuTarget::TargetMessage(pane),
        };
        let header = header_row(title(pane))
            .h_auto()
            .min_h(px(ui::MESSAGE_HEADER_HEIGHT))
            .content_center()
            .child(ui::anchor_probe(self.menu_anchor(target)))
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .child(lead)
            .child(views)
            .children(status)
            .child(div().flex_1().min_w(ui::space().xs))
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(ui::space().xs)
                    .children(tools)
                    .children(trailing),
            )
            .border_b_1()
            .border_color(theme.hairline());
        let selector = place.card_selector(pane);
        ui::work_panel(theme)
            .rounded(theme.radius_surface)
            .border_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(header)
                    .children(find)
                    .child(div().flex_1().min_h_0().child(body)),
            )
            .id(selector.clone())
            .key_context("ReconMessage")
            .on_action(cx.listener(move |this, _: &MessageMenu, window, cx| {
                cx.stop_propagation();
                this.open_anchored_menu(window.mouse_position(), target, cx);
            }))
            .test_support()
            .debug_selector(move || selector.to_string())
            .flex_1()
            .min_w_0()
            .h_full()
    }
    pub(super) fn render_message_area(
        &self,
        area: MessageArea,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let MessageArea {
            place,
            width,
            mut request,
            mut response,
            columns,
            rows,
        } = area;
        let MessageState { side, drawn } = self.message_state(place);
        let control = self.layout_control(place, drawn, theme, cx);
        // The header needs about this much room for its tabs and every tool; a narrower card
        // drops the layout buttons (the View menu and palette still change the layout).
        let scale = f32::from(typography.ui_size) / 13.0;
        let roomy = |room: f32| room >= MESSAGE_CONTROL_ROOM * scale;
        let gap = px(ui::BAND_INSET);
        // The history detail's cards sit exactly under the table card above them.
        let outer = if matches!(place, Place::History(_)) {
            px(0.0)
        } else {
            // The same inset as the toolbar rows above, so cards and controls share a left edge.
            px(ui::BAND_INSET)
        };
        let lead = |pane: Pane| header_title(title(pane), theme).into_any_element();
        // Keep spacing inside the panel children: Kit measures the panel's
        // content bounds as the origin for pointer resizing.
        let inner = match drawn {
            Layout::Tabs => {
                let mut trailing = std::mem::take(&mut request.actions);
                trailing.append(&mut response.actions);
                if roomy(width) {
                    trailing.push(control);
                }
                trailing.extend(request.close.take());
                trailing.extend(response.close.take());
                let switch = self.side_switch(place, side, theme, typography, cx);
                let shown = match side {
                    Pane::Request => request,
                    Pane::Response => response,
                };
                div()
                    .size_full()
                    .p(outer)
                    .child(
                        self.message_card(place, side, switch, shown, trailing, width, theme, cx),
                    )
                    .into_any_element()
            }
            Layout::Columns => {
                let request_trailing = request
                    .actions
                    .drain(..)
                    .chain(request.close.take())
                    .collect();
                let mut response_trailing = std::mem::take(&mut response.actions);
                if roomy(width - columns.size) {
                    response_trailing.push(control);
                }
                response_trailing.extend(response.close.take());
                h_resizable(place.id("message"))
                    .with_state(&columns.state)
                    .with_handle_appearance(ui::message_split_handle(theme))
                    .child(
                        resizable_panel()
                            .size(px(columns.size))
                            .size_range(px(columns.range.start)..px(columns.range.end))
                            .child(div().size_full().pl(outer).pr(gap / 2.0).py(outer).child(
                                self.message_card(
                                    place,
                                    Pane::Request,
                                    lead(Pane::Request),
                                    request,
                                    request_trailing,
                                    columns.size,
                                    theme,
                                    cx,
                                ),
                            )),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(columns.rest_min)..px(f32::MAX))
                            .child(div().size_full().pl(gap / 2.0).pr(outer).py(outer).child(
                                self.message_card(
                                    place,
                                    Pane::Response,
                                    lead(Pane::Response),
                                    response,
                                    response_trailing,
                                    width - columns.size,
                                    theme,
                                    cx,
                                ),
                            )),
                    )
                    .into_any_element()
            }
            Layout::Rows => {
                let mut request_trailing = std::mem::take(&mut request.actions);
                if roomy(width) {
                    request_trailing.push(control);
                }
                request_trailing.extend(request.close.take());
                let response_trailing = response
                    .actions
                    .drain(..)
                    .chain(response.close.take())
                    .collect();
                v_resizable(place.id("message-rows"))
                    .with_state(&rows.state)
                    .with_handle_appearance(ui::message_split_handle(theme))
                    .child(
                        resizable_panel()
                            .size(px(rows.size))
                            .size_range(px(rows.range.start)..px(rows.range.end))
                            .child(div().size_full().px(outer).pt(outer).pb(gap / 2.0).child(
                                self.message_card(
                                    place,
                                    Pane::Request,
                                    lead(Pane::Request),
                                    request,
                                    request_trailing,
                                    width,
                                    theme,
                                    cx,
                                ),
                            )),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(rows.rest_min)..px(f32::MAX))
                            .child(div().size_full().px(outer).pt(gap / 2.0).pb(outer).child(
                                self.message_card(
                                    place,
                                    Pane::Response,
                                    lead(Pane::Response),
                                    response,
                                    response_trailing,
                                    width,
                                    theme,
                                    cx,
                                ),
                            )),
                    )
                    .into_any_element()
            }
        };
        div()
            .debug_selector(move || place.id("message-area").to_string())
            .size_full()
            .flex()
            // The cards sit on the page's own white, so only their outlines separate them.
            .bg(theme.elevated)
            .rounded(theme.radius_surface)
            .child(inner)
            .into_any_element()
    }
}
