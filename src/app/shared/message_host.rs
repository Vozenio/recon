//! What history, Findings evidence and MCP HTTP details share: one
//! request/response card pair, its view picker, wrap and find tools. A [`Host`] says
//! whose editors, view choice and find state a card reads and writes.
use super::logger_view::Which;
use super::message_area::{MessageCard, Place, view_tabs};
use super::panes::FindBar;
use super::search::FindState;
use super::{Pane, ResponseView, Workspace};
use crate::assets::Icon;
use crate::editor::Editor;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, IntoElement, SharedString, Window, div};

pub(super) fn empty_body(
    view: ResponseView,
    raw: &str,
    theme: &Theme,
    typography: &Typography,
) -> Option<Div> {
    (view == ResponseView::Body
        && crate::inspect::is_http_message(raw)
        && crate::format::split_message(raw).1.is_empty())
    .then(|| {
        let ring = theme.focus_ring();
        ui::empty_state(
            "No body",
            "This message does not contain a body.",
            Icon::Braces,
            theme,
            typography,
        )
        .border_1()
        .border_color(ring.opacity(0.0))
        .focus_visible(move |style| style.border_color(ring))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Host {
    History(Which),
    Evidence,
    Mcp,
    Target,
}
impl Host {
    pub(super) fn render_view(self, view: ResponseView, _pane: Pane, raw: &str) -> String {
        // Pending calls and tool errors are status text, not an HTTP message.
        if matches!(self, Host::Mcp | Host::Evidence) && !crate::inspect::is_http_message(raw) {
            raw.to_string()
        } else {
            view.render(raw)
        }
    }
    pub(super) fn place(self) -> Place {
        match self {
            Host::History(which) => Place::History(which),
            Host::Evidence => Place::Evidence,
            Host::Mcp => Place::Mcp,
            Host::Target => Place::Target,
        }
    }
    pub(super) fn id(self, name: &str) -> SharedString {
        self.place().id(name)
    }
}
impl Workspace {
    /// The captured-message surface receiving shared find and wrap commands.
    pub(super) fn visible_message_host(&self) -> Option<Host> {
        if self.tool == super::Tool::Target
            && !self.target_scope_open
            && self.target_tables.detail.selected.is_some()
        {
            Some(Host::Target)
        } else if self.mcp_http_on_screen() {
            Some(Host::Mcp)
        } else if let Some(which) = self.history_on_screen() {
            Some(Host::History(which))
        } else {
            self.evidence_on_screen().then_some(Host::Evidence)
        }
    }
    pub(super) fn message_menu_button(
        &self,
        id: SharedString,
        target: super::MenuTarget,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        ui::icon_button(id.clone(), Icon::Ellipsis, self.menu_is_open(target), theme)
            .debug_selector(move || id.to_string())
            .named("More actions", Some("⇧F10"))
            .child(ui::anchor_probe(self.menu_anchor(target)))
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    this.open_anchored_menu(event.position(), target, cx);
                }),
            )
            .into_any_element()
    }
    pub(super) fn host_find(&self, host: Host) -> &FindState {
        match host {
            Host::History(which) => &self.history(which).find,
            Host::Evidence => &self.findings.ui.pane.find,
            Host::Mcp => &self.mcp.http_find,
            Host::Target => &self.target_tables.detail.find,
        }
    }
    fn host_find_mut(&mut self, host: Host) -> &mut FindState {
        match host {
            Host::History(which) => &mut self.history_mut(which).find,
            Host::Evidence => &mut self.findings.ui.pane.find,
            Host::Mcp => &mut self.mcp.http_find,
            Host::Target => &mut self.target_tables.detail.find,
        }
    }
    pub(super) fn host_editor(&self, host: Host, pane: Pane) -> Entity<Editor> {
        match (host, pane) {
            (Host::History(which), pane) => self.history_editor(which, pane),
            (Host::Evidence, Pane::Request) => self.findings.ui.pane.request.clone(),
            (Host::Evidence, Pane::Response) => self.findings.ui.pane.response.clone(),
            (Host::Mcp, Pane::Request) => self.mcp.detail_left.clone(),
            (Host::Mcp, Pane::Response) => self.mcp.detail_right.clone(),
            (Host::Target, Pane::Request) => self.target_tables.detail.request.clone(),
            (Host::Target, Pane::Response) => self.target_tables.detail.response.clone(),
        }
    }
    fn host_view(&self, host: Host, pane: Pane) -> ResponseView {
        match (host, pane) {
            (Host::History(which), Pane::Request) => self.history(which).request_view,
            (Host::History(which), Pane::Response) => self.history(which).response_view,
            (Host::Evidence, Pane::Request) => self.findings.ui.pane.request_view,
            (Host::Evidence, Pane::Response) => self.findings.ui.pane.response_view,
            (Host::Mcp, Pane::Request) => self.mcp.request_view,
            (Host::Mcp, Pane::Response) => self.mcp.response_view,
            (Host::Target, Pane::Request) => self.target_tables.detail.request_view,
            (Host::Target, Pane::Response) => self.target_tables.detail.response_view,
        }
    }
    fn host_view_slot(&mut self, host: Host, pane: Pane) -> &mut ResponseView {
        match (host, pane) {
            (Host::History(which), Pane::Request) => &mut self.history_mut(which).request_view,
            (Host::History(which), Pane::Response) => &mut self.history_mut(which).response_view,
            (Host::Evidence, Pane::Request) => &mut self.findings.ui.pane.request_view,
            (Host::Evidence, Pane::Response) => &mut self.findings.ui.pane.response_view,
            (Host::Mcp, Pane::Request) => &mut self.mcp.request_view,
            (Host::Mcp, Pane::Response) => &mut self.mcp.response_view,
            (Host::Target, Pane::Request) => &mut self.target_tables.detail.request_view,
            (Host::Target, Pane::Response) => &mut self.target_tables.detail.response_view,
        }
    }
    /// The message as it was captured, before any view reshapes it.
    pub(super) fn host_raw(&self, host: Host, pane: Pane) -> Option<String> {
        match host {
            Host::History(which) => {
                let entry = self
                    .history(which)
                    .selected
                    .and_then(|id| self.log.get(id))?;
                Some(match pane {
                    Pane::Request => entry.request.clone(),
                    Pane::Response => entry.response.clone(),
                })
            }
            Host::Mcp => Some(match pane {
                Pane::Request => self.mcp.raw_request.clone(),
                Pane::Response => self.mcp.raw_response.clone(),
            }),
            Host::Target => {
                let entry = self.log.get(self.target_tables.detail.selected?)?;
                Some(match pane {
                    Pane::Request => entry.request.clone(),
                    Pane::Response => entry.response.clone(),
                })
            }
            Host::Evidence => {
                let item = self.shown_evidence()?;
                Some(match pane {
                    Pane::Request => item.request.clone(),
                    Pane::Response => item.response.clone(),
                })
            }
        }
    }
    pub(super) fn set_host_view(
        &mut self,
        host: Host,
        pane: Pane,
        view: ResponseView,
        cx: &mut Context<Self>,
    ) {
        let slot = self.host_view_slot(host, pane);
        if *slot == view {
            return;
        }
        let previous = *slot;
        *slot = view;
        let Some(raw) = self.host_raw(host, pane) else {
            cx.notify();
            return;
        };
        let editor = self.host_editor(host, pane);
        editor.update(cx, |editor, cx| {
            editor.set_view_text(
                Some(previous.name()),
                view.name(),
                host.render_view(view, pane, &raw),
                cx,
            )
        });
        self.refresh_host_matches(host, cx);
        cx.notify();
    }
    pub(super) fn toggle_host_wrap(&mut self, host: Host, pane: Pane, cx: &mut Context<Self>) {
        let editor = self.host_editor(host, pane);
        editor.update(cx, |editor, cx| editor.set_wrap(!editor.wrap, cx));
        cx.notify();
    }
    pub(super) fn open_host_find(
        &mut self,
        host: Host,
        pane: Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.retarget_host_find(host, pane, cx);
        self.host_find_mut(host).open(window, cx);
        self.refresh_host_matches(host, cx);
        cx.notify();
    }
    pub(super) fn retarget_host_find(&mut self, host: Host, pane: Pane, cx: &mut Context<Self>) {
        let previous = self.host_editor(host, self.host_find(host).pane);
        if self.host_find_mut(host).retarget(pane, &previous, cx) {
            self.refresh_host_matches(host, cx);
        }
    }
    pub(super) fn close_host_find(
        &mut self,
        host: Host,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let target = self.host_editor(host, self.host_find(host).pane);
        if !self.host_find_mut(host).close(&target, window, cx) {
            return false;
        }
        cx.notify();
        true
    }
    pub(super) fn refresh_host_matches(&mut self, host: Host, cx: &mut Context<Self>) {
        let target = self.host_editor(host, self.host_find(host).pane);
        if self.host_find_mut(host).refresh(&target, cx) {
            cx.notify();
        }
    }
    pub(super) fn step_host_match(&mut self, host: Host, delta: isize, cx: &mut Context<Self>) {
        let find = self.host_find(host);
        let target = self.host_editor(host, find.pane);
        find.step(&target, delta, cx);
        cx.notify();
    }
    pub(super) fn toggle_host_find_option(
        &mut self,
        host: Host,
        whole_word: bool,
        cx: &mut Context<Self>,
    ) {
        self.host_find_mut(host).toggle_option(whole_word);
        self.refresh_host_matches(host, cx);
        cx.notify();
    }
    fn host_view_switch(
        &self,
        host: Host,
        pane: Pane,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = match pane {
            Pane::Request => "request-view",
            Pane::Response => "response-view",
        };
        view_tabs(
            host.id(name),
            self.host_view(host, pane),
            |part| host.id(&format!("{name}-{part}")),
            theme,
            cx,
            cx.listener(move |this, index: &usize, window, cx| {
                this.set_host_view(host, pane, ResponseView::ALL[*index].0, cx);
                let editor = this.host_editor(host, pane);
                cx.focus_view(&editor, window);
            }),
        )
    }
    fn host_find_bar(
        &self,
        host: Host,
        pane: Pane,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let find = self.host_find(host);
        if !find.open || find.pane != pane {
            return None;
        }
        let bar = FindBar {
            query: find.query.clone(),
            current: self.host_editor(host, pane).read(cx).active_match,
            total: find.count,
            case_sensitive: find.case_sensitive,
            whole_word: find.whole_word,
        };
        Some(self.find_bar(bar, theme, typography, window, cx))
    }
    /// The card a Request or Response pane is drawn in: view tabs, wrap and find
    /// tools, the find bar. The caller adds what only its page offers.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn message_pane_card(
        &self,
        host: Host,
        pane: Pane,
        body: AnyElement,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageCard {
        let theme = *theme;
        let wrapped = self.host_editor(host, pane).read(cx).wrap;
        let finding = {
            let find = self.host_find(host);
            find.open && find.pane == pane
        };
        let (wrap_id, find_id, wrap_key, find_label) = match pane {
            Pane::Request => ("wrap-request", "find-request", "⌥⌘R", "Find in request"),
            Pane::Response => ("wrap-response", "find-response", "⌥⇧⌘R", "Find in response"),
        };
        let wrap_selector = host.id(wrap_id);
        let find_selector = host.id(find_id);
        let raw = self.host_raw(host, pane).unwrap_or_default();
        let body =
            if let Some(empty) = empty_body(self.host_view(host, pane), &raw, &theme, typography) {
                empty
                    .id(host.id(match pane {
                        Pane::Request => "request-empty-body",
                        Pane::Response => "response-empty-body",
                    }))
                    .test_support()
                    .track_focus(&self.host_editor(host, pane).read(cx).focus_handle)
                    .debug_selector(move || {
                        host.id(match pane {
                            Pane::Request => "request-empty-body",
                            Pane::Response => "response-empty-body",
                        })
                        .to_string()
                    })
                    .into_any_element()
            } else {
                body
            };
        let views = if matches!(host, Host::Evidence | Host::Mcp)
            && !crate::inspect::is_http_message(&raw)
        {
            div()
                .debug_selector(move || {
                    host.id(if pane == Pane::Request {
                        "request-text-view"
                    } else {
                        "response-text-view"
                    })
                    .to_string()
                })
                .text_color(theme.secondary)
                // An empty part says so in its body; the header names a text part only.
                .children((!raw.is_empty()).then(|| rust_i18n::t!("ui.evidence.text").to_string()))
                .into_any_element()
        } else {
            self.host_view_switch(host, pane, &theme, cx)
        };
        let tools = vec![
            ui::toggle_button(host.id(wrap_id), Icon::Wrap, wrapped, &theme)
                .debug_selector(move || wrap_selector.to_string())
                .named(
                    if wrapped {
                        "Stop wrapping long lines"
                    } else {
                        "Wrap long lines"
                    },
                    Some(wrap_key),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_host_wrap(host, pane, cx)))
                .into_any_element(),
            ui::toggle_button(host.id(find_id), Icon::Search, finding, &theme)
                .debug_selector(move || find_selector.to_string())
                .named(if finding { "Close find" } else { find_label }, Some("⌘F"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if finding {
                        this.close_host_find(host, window, cx);
                    } else {
                        this.open_host_find(host, pane, window, cx);
                    }
                }))
                .into_any_element(),
        ];
        let mut card = MessageCard::new(views, tools, body);
        card.find = self
            .host_find_bar(host, pane, &theme, typography, window, cx)
            .map(IntoElement::into_any_element);
        card
    }
}
