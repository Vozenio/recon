use super::*;

/// The editors and transient input state for the Settings page's forms,
/// grouped off the Workspace so the god-struct stays legible. The editors'
/// subscriptions still live on the Workspace, since they observe into it.
pub(super) struct SettingsForm {
    pub(super) _input_subscriptions: Vec<Subscription>,
    pub(super) font_field: Entity<Editor>,
    pub(super) font_typed: String,
    pub(super) font_pick: usize,
    pub(super) capture_host_field: Entity<Editor>,
    pub(super) intercept_host_field: Entity<Editor>,
    pub(super) passthrough_host_field: Entity<Editor>,
    pub(super) scope_host_field: Entity<Editor>,
    pub(super) rule_rows: Vec<RuleRow>,
    pub(super) capture_query_field: Entity<Editor>,
    pub(super) capture_query_error: Option<crate::query::ParseError>,
    pub(super) proxy_port_field: Entity<Editor>,
    pub(super) mcp_port_field: Entity<Editor>,
    pub(super) timeout_field: Entity<Editor>,
    pub(super) upstream_proxy_field: Entity<Editor>,
    pub(super) text_size_field: Entity<Editor>,
    pub(super) message_size_field: Entity<Editor>,
    pub(super) search_field: Entity<Editor>,
}

impl Workspace {
    pub(super) fn subscribe_settings_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::input::{InputEvent, NumberInputEvent, StepAction};
        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.observe(&self.settings_form.search_field, |this, field, cx| {
                let query = field.read(cx).text().to_string();
                // Keep the page on a section that matches, so the list and the page agree.
                if !this.settings_section.matches(&query)
                    && let Some((first, _, _)) = SettingsSection::ALL
                        .iter()
                        .find(|(section, _, _)| section.matches(&query))
                {
                    this.choose_settings_section(*first, cx);
                }
                cx.notify();
            }),
        );
        for which in [
            HostList::Capture,
            HostList::Intercept,
            HostList::Passthrough,
            HostList::Scope,
        ] {
            subscriptions.push(cx.observe(&self.host_field(which), |_, _, cx| cx.notify()));
        }
        for which in [SizeField::Text, SizeField::Message] {
            let field = self.size_field(which).clone();
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        this.commit_size_field(which, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this, _, event: &NumberInputEvent, _, cx| {
                    let NumberInputEvent::Step(direction) = event;
                    let delta = match direction {
                        StepAction::Increment => 1.0,
                        StepAction::Decrement => -1.0,
                    };
                    this.step_size(which, delta, cx);
                },
            ));
        }
        let timeout = self.settings_form.timeout_field.clone();
        subscriptions.push(cx.subscribe_in(
            &timeout,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.commit_timeout_field(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &timeout,
            window,
            |this, _, event: &NumberInputEvent, _, cx| {
                let NumberInputEvent::Step(direction) = event;
                this.step_timeout(
                    match direction {
                        StepAction::Increment => 1,
                        StepAction::Decrement => -1,
                    },
                    cx,
                );
            },
        ));
        let upstream = self.settings_form.upstream_proxy_field.clone();
        subscriptions.push(cx.subscribe_in(
            &upstream,
            window,
            |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Blur) {
                    this.commit_upstream_proxy_field(cx);
                }
            },
        ));
        let proxy_port = self.settings_form.proxy_port_field.clone();
        subscriptions.push(cx.subscribe_in(
            &proxy_port,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Blur) {
                    this.commit_proxy_port_field(&CommitProxyPort, window, cx);
                }
            },
        ));
        self.settings_form._input_subscriptions = subscriptions;
    }
}
