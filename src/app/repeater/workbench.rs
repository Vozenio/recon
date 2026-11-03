use super::*;
#[path = "workbench_surface.rs"]
mod surface;
use crate::ui::{self, ButtonStyle, Named as _};
use gpui_kit::{IntoElement, div, prelude::*};

pub(super) struct Workbench {
    room: std::rc::Rc<std::cell::Cell<Option<(f32, f32)>>>,
    groups_open: bool,
    profiles_open: bool,
    group_name: Entity<Editor>,
    profile_name: Entity<Editor>,
    profile_cookie: Entity<Editor>,
    profile_token: Entity<Editor>,
    profile_expiry: Entity<Editor>,
    editing_profile: Option<u64>,
    loaded_profile_fields: Option<[String; 4]>,
    profile_origin: Option<String>,
}
impl Workbench {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        Self {
            room: Default::default(),
            groups_open: false,
            profiles_open: false,
            group_name: cx.new(|cx| {
                Editor::single_line(cx)
                    .ui_font(true)
                    .placeholder("Request group name")
            }),
            profile_name: cx.new(|cx| {
                Editor::single_line(cx)
                    .ui_font(true)
                    .placeholder("Session profile name")
            }),
            profile_cookie: cx
                .new(|cx| Editor::single_line(cx).placeholder("name=value; other=value")),
            profile_token: cx.new(|cx| {
                Editor::single_line(cx).placeholder("Bearer token or another Authorization value")
            }),
            profile_expiry: cx
                .new(|cx| Editor::single_line(cx).placeholder("Expiry: ISO 8601 or empty")),
            editing_profile: None,
            loaded_profile_fields: None,
            profile_origin: None,
        }
    }
}

/// Retain at most 32 sends without evicting a parked draft.
pub(super) fn bound_history(tab: &mut Tab) {
    while tab.history.len() >= 32 {
        let Some(ix) =
            (0..tab.history.len()).find(|ix| tab.draft.as_ref().is_none_or(|(at, _)| at != ix))
        else {
            break;
        };
        tab.history.remove(ix);
        tab.cursor = tab.cursor.saturating_sub(usize::from(ix < tab.cursor));
        if let Some((at, _)) = &mut tab.draft {
            *at -= usize::from(ix < *at);
        }
    }
}

impl Workspace {
    #[cfg(feature = "snapshot")]
    pub(super) fn seed_repeater_workbench_snapshot(&mut self, step: &str, cx: &mut Context<Self>) {
        let raw = "GET /v1/orders?id=123&tenant=demo HTTP/1.1\r\nHost: api.example.test\r\nAccept: application/json\r\n\r\n";
        self.active_tab()
            .request
            .update(cx, |field, cx| field.set_text(raw, cx));
        let tab = self.active_tab_mut();
        tab.history = [200, 403, 200].into_iter().enumerate().map(|(ix, code)| Exchange {
            target: None,
            request: raw.replace("id=123", &format!("id={}", 123 + ix)), response: format!("HTTP/1.1 {code}\r\nContent-Type: application/json\r\n\r\n{{\"id\":{},\"role\":\"viewer\"}}", 123 + ix), status: Some(code), meta: format!("{} ms", 20 + ix), notes: "Fictional snapshot data".into(), context: None,
        }).collect();
        tab.cursor = 1;
        tab.history_open = true;
        self.load_exchange(1, cx);
        if step == "repeater-inspector" {
            self.seed_request_inspector_snapshot(cx);
        }
        if step == "repeater-profiles" {
            let id = self
                .repeater
                .profiles
                .create("Viewer", "https://api.example.test")
                .unwrap();
            self.repeater
                .profiles
                .get_mut(id)
                .unwrap()
                .set_credentials("sid=fictional", "Bearer fictional", None)
                .unwrap();
            self.active_tab_mut().identity = crate::identity::Selection::Profile(id);
            self.repeater.workbench.profiles_open = true;
            self.edit_session_profile(Some(id), cx);
        }
    }
    pub(super) fn measured_repeater_room(&self) -> Option<(f32, f32)> {
        self.repeater.workbench.room.get()
    }
    pub(super) fn repeater_position(&self) -> crate::session::RepeaterPosition {
        crate::session::RepeaterPosition {
            groups: self.repeater.groups.clone(),
            profiles: self.repeater.profiles.clone(),
        }
    }
    pub(super) fn restore_repeater_tab_state(
        &self,
        tab: &mut Tab,
        saved: &SavedTab,
        _: &mut Context<Self>,
    ) {
        tab.group = saved
            .group
            .filter(|id| self.repeater.groups.iter().any(|group| group.id == *id));
        tab.identity = saved.identity.clone();
        if !saved.history.is_empty() {
            tab.history = saved
                .history
                .iter()
                .map(|entry| Exchange {
                    target: entry.target.clone(),
                    request: entry.request.clone(),
                    response: entry.response.clone(),
                    status: entry.status,
                    meta: entry.meta.clone(),
                    notes: entry.notes.clone(),
                    context: entry.context.clone(),
                })
                .collect();
            tab.cursor = saved.cursor.min(tab.history.len().saturating_sub(1));
            tab.draft = saved
                .draft
                .clone()
                .filter(|(ix, _)| *ix < tab.history.len());
            tab.draft_target = tab.draft.as_ref().and(saved.draft_target.clone());
        }
        tab.history_open = saved.history_open;
    }
    pub(super) fn identity_description(&self, selection: &crate::identity::Selection) -> String {
        use crate::identity::Selection;
        match selection {
            Selection::Manual => crate::i18n::text("Manual · original headers"),
            Selection::Anonymous => crate::i18n::text("Anonymous · credentials removed"),
            Selection::Profile(id) => match self.repeater.profiles.get(*id) {
                Some(profile) => format!(
                    "{} · {} · {}",
                    profile.name(),
                    crate::i18n::text(if profile.is_expired(crate::project::now()) {
                        "Expired"
                    } else {
                        "Unverified"
                    }),
                    profile.origin()
                ),
                None => crate::i18n::text("Missing session profile · sending blocked"),
            },
        }
    }
    pub(super) fn select_repeater_exchange(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix == self.active_tab().cursor || ix >= self.active_tab().history.len() {
            return;
        }
        self.flush_request_part(cx);
        self.park_draft(cx);
        self.load_exchange(ix, cx);
        self.schedule_save(cx);
    }
    pub fn capture_repeater_evidence_action(
        &mut self,
        _: &CaptureRepeaterEvidence,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool != REPEATER {
            return;
        }
        let tab = self.active_tab();
        let Some(current) = tab
            .history
            .get(tab.cursor)
            .filter(|entry| !entry.response.is_empty())
        else {
            return;
        };
        let host = parse_request(&current.request)
            .map(|request| labels::split_url(&request.url).0)
            .unwrap_or_default();
        let mut item = crate::finding::Evidence::capture(
            format!(
                "{} · {}",
                crate::i18n::text("Current response"),
                derive_tab_label(&current.request)
            ),
            host.clone(),
            current.request.clone(),
            current.response.clone(),
            crate::logger::now_ms(),
        );
        item.source = Some(format!("Repeater · {}", current.notes));
        let evidence = vec![item];
        self.offer_finding_picker(evidence, host, cx);
    }
    fn create_request_group(&mut self, cx: &mut Context<Self>) {
        let name = self
            .repeater
            .workbench
            .group_name
            .read(cx)
            .text()
            .trim()
            .to_string();
        if name.is_empty() || name.chars().count() > 100 {
            self.report_failure("Enter a group name of 1–100 characters", cx);
            return;
        }
        let id = self
            .repeater
            .groups
            .iter()
            .map(|group| group.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.repeater
            .groups
            .push(crate::session::RequestGroup { id, name });
        self.active_tab_mut().group = Some(id);
        self.repeater
            .workbench
            .group_name
            .update(cx, |field, cx| field.set_text("", cx));
        self.schedule_save(cx);
        cx.notify();
    }
    fn rename_request_group(&mut self, id: u64, cx: &mut Context<Self>) {
        let name = self
            .repeater
            .workbench
            .group_name
            .read(cx)
            .text()
            .trim()
            .to_string();
        if name.is_empty() || name.chars().count() > 100 {
            self.report_failure("Enter a group name of 1–100 characters", cx);
            return;
        }
        if let Some(group) = self.repeater.groups.iter_mut().find(|group| group.id == id) {
            group.name = name;
        }
        self.repeater
            .workbench
            .group_name
            .update(cx, |field, cx| field.set_text("", cx));
        self.schedule_save(cx);
        cx.notify();
    }
    fn remove_request_group(&mut self, id: u64, cx: &mut Context<Self>) {
        self.repeater.groups.retain(|group| group.id != id);
        for tab in &mut self.repeater.tabs {
            if tab.group == Some(id) {
                tab.group = None;
            }
        }
        self.schedule_save(cx);
        cx.notify();
    }
    fn edit_session_profile(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        if self.profile_configuration_dirty(cx) {
            self.report_failure("Save or discard session profile changes first", cx);
            return;
        }
        let profile = id.and_then(|id| self.repeater.profiles.get(id));
        let name = profile.map(|p| p.name()).unwrap_or("").to_string();
        let cookie = profile
            .map(|p| p.cookie_header(crate::project::now()))
            .unwrap_or_default();
        let token = profile.map(|p| p.token()).unwrap_or("").to_string();
        let expiry = profile
            .and_then(|p| p.expires_at())
            .and_then(|at| jiff::Timestamp::from_second(at as i64).ok())
            .map(|stamp| stamp.to_string())
            .unwrap_or_default();
        let profile_origin = profile.map(|p| p.origin().to_string()).or_else(|| {
            crate::net::prepare_request(
                self.active_tab().request.read(cx).text().into(),
                &self.active_tab().target,
                false,
            )
            .ok()
            .and_then(|prepared| crate::identity::origin(&prepared.parsed.url).ok())
        });
        self.repeater.workbench.profile_origin = profile_origin;
        self.repeater.workbench.loaded_profile_fields =
            Some([name.clone(), cookie.clone(), token.clone(), expiry.clone()]);
        self.repeater.workbench.editing_profile = id;
        for (field, text) in [
            (&self.repeater.workbench.profile_name, name),
            (&self.repeater.workbench.profile_cookie, cookie),
            (&self.repeater.workbench.profile_token, token),
            (&self.repeater.workbench.profile_expiry, expiry),
        ] {
            field.update(cx, |editor, cx| editor.set_text(text, cx));
        }
    }
    fn save_session_profile(&mut self, cx: &mut Context<Self>) {
        let fields = &self.repeater.workbench;
        let name = fields.profile_name.read(cx).text().to_string();
        let cookie = fields.profile_cookie.read(cx).text().to_string();
        let token = fields.profile_token.read(cx).text().to_string();
        let expiry = fields.profile_expiry.read(cx).text().trim().to_string();
        let expires_at = if expiry.is_empty() {
            None
        } else {
            match expiry.parse::<jiff::Timestamp>() {
                Ok(stamp) if stamp.as_second() >= 0 => Some(stamp.as_second() as u64),
                _ => {
                    self.report_failure("Enter an ISO 8601 expiry or leave it empty", cx);
                    return;
                }
            }
        };
        let result = if let Some(id) = fields.editing_profile {
            let Some(profile) = self.repeater.profiles.get_mut(id) else {
                self.report_failure("Session profile no longer exists", cx);
                return;
            };
            let mut edited = profile.clone();
            edited
                .rename(&name)
                .and_then(|_| edited.set_credentials(&cookie, &token, expires_at))
                .map(|_| {
                    *profile = edited;
                    id
                })
        } else {
            let url = match &fields.profile_origin {
                Some(origin) => origin.clone(),
                None => {
                    self.report_failure(
                        "Enter an HTTP target before creating a session profile",
                        cx,
                    );
                    return;
                }
            };
            let mut updated = self.repeater.profiles.clone();
            updated
                .create(&name, &url)
                .and_then(|id| {
                    updated
                        .get_mut(id)
                        .unwrap()
                        .set_credentials(&cookie, &token, expires_at)
                        .map(|_| id)
                })
                .inspect(|_| self.repeater.profiles = updated)
        };
        match result {
            Ok(id) => {
                self.repeater.workbench.loaded_profile_fields = None;
                self.edit_session_profile(Some(id), cx);
                self.active_tab_mut().identity = crate::identity::Selection::Profile(id);
                self.schedule_save(cx);
                cx.notify();
            }
            Err(error) => self.report_failure(error, cx),
        }
    }
    fn profile_configuration_dirty(&self, cx: &App) -> bool {
        let fields = &self.repeater.workbench;
        let Some(loaded) = &fields.loaded_profile_fields else {
            return false;
        };
        [
            &fields.profile_name,
            &fields.profile_cookie,
            &fields.profile_token,
            &fields.profile_expiry,
        ]
        .iter()
        .zip(loaded)
        .any(|(field, original)| field.read(cx).text() != original)
    }
    pub(super) fn repeater_configuration_dirty(&self, cx: &App) -> bool {
        self.profile_configuration_dirty(cx)
            || !self
                .repeater
                .workbench
                .group_name
                .read(cx)
                .text()
                .trim()
                .is_empty()
    }
    pub(super) fn repeater_configuration_has_focus(&self, window: &Window, cx: &App) -> bool {
        let fields = &self.repeater.workbench;
        [
            &fields.group_name,
            &fields.profile_name,
            &fields.profile_cookie,
            &fields.profile_token,
            &fields.profile_expiry,
        ]
        .iter()
        .any(|field| field.read(cx).focus_handle.is_focused(window))
    }
    pub(super) fn dismiss_repeater_auxiliary(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.repeater.workbench.profiles_open {
            self.repeater.workbench.profiles_open = false;
        } else if self.repeater.workbench.groups_open {
            self.repeater.workbench.groups_open = false;
        } else if self.request_inspector_is_open() {
            self.toggle_request_inspector(window, cx);
        } else {
            return false;
        }
        cx.focus_view(&self.active_tab().request_surface(), window);
        cx.notify();
        true
    }
}
