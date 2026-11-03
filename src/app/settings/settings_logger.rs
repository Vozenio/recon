//! Settings for what the Logger captures and how the capture filter is written.
use super::view::{CONTROL_LANE, setting_row, settings_group};
use super::*;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Named as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::{Context, IntoElement, SharedString, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_logger_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let mut classes = div().flex().items_center().gap(ui::space().xs);
        for class in 1u8..=5 {
            let on = self.settings.mcp.capture_classes.is_empty()
                || self.settings.mcp.capture_classes.contains(&class);
            classes = classes.child(
                ui::toggle_chip(
                    ("capture-class", class as usize),
                    match class {
                        1 => "1xx",
                        2 => "2xx",
                        3 => "3xx",
                        4 => "4xx",
                        _ => "5xx",
                    },
                    on,
                    &theme,
                    typography,
                    cx,
                )
                .named("Record this status class", None)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_capture_class(class, cx))),
            );
        }
        let query_detail = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(ui::space().xs)
            .child(crate::i18n::text("Must also match, in HTTPQL."))
            .child(self.render_capture_syntax(&theme, typography, cx));
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group(
                    "What is recorded",
                    Some(
                        "Applies to everything the Logger records — Proxy, Repeater and \
                         agents. Anything left out is never written.",
                    ),
                )
                .child(self.render_host_list(
                    "Hosts",
                    "Empty records every host; example.com also covers its subdomains.",
                    &self.settings.mcp.capture_hosts,
                    HostList::Capture,
                    &theme,
                    typography,
                    window,
                    cx,
                ))
                .child(setting_row(
                    "Statuses",
                    crate::i18n::text("Empty records every class. Failures have no status."),
                    None,
                    classes.into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "Query",
                    query_detail,
                    self.settings_form
                        .capture_query_error
                        .as_ref()
                        .map(|error| {
                            SharedString::from(
                                rust_i18n::t!(
                                    "ui.feedback.query_error",
                                    p0 = (error.message).to_string(),
                                    p1 = (error.at).to_string()
                                )
                                .to_string(),
                            )
                        }),
                    ui::card_field(
                        self.settings_form
                            .capture_query_field
                            .read(cx)
                            .focus_handle
                            .is_focused(window),
                        &theme,
                    )
                    .w(px(CONTROL_LANE))
                    .font_family(typography.mono.clone())
                    .when(self.settings_form.capture_query_error.is_some(), |field| {
                        field.border_color(theme.warning)
                    })
                    .child(self.settings_form.capture_query_field.clone())
                    .into_any_element(),
                    cx,
                )),
            )
            .into_any_element()
    }
    pub(super) fn render_capture_syntax(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let typography = typography.clone();
        let trigger = ui::link_button("capture-syntax", "Syntax", &theme, &typography, cx)
            .hinted("HTTPQL fields and operators", None)
            .debug_selector(|| "capture-syntax".into());
        Popover::new("capture-syntax-popover")
            .rounded(theme.radius_surface)
            .anchor(gpui_kit::Anchor::TopLeft)
            .w(px(460.0))
            .offset(px(4.0))
            .trigger(trigger)
            .content(move |_, window, cx| {
                super::logger_view::httpql_help_scroll(&theme, &typography, window, cx)
                    .debug_selector(|| "capture-syntax-content".into())
            })
    }
}
