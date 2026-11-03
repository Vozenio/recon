use super::{ReleaseNotes, Workspace, update::UpdateState};
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle};
use gpui_kit::component::{progress::Progress, spinner::Spinner};
use gpui_kit::{
    Context, Entity, FocusHandle, IntoElement, Render, Subscription, Window, div, prelude::*,
};

pub(super) struct AboutWindow {
    app: Entity<Workspace>,
    focus_handle: FocusHandle,
    _subscription: Subscription,
}

impl AboutWindow {
    pub(super) fn new(app: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let subscription = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            focus_handle,
            _subscription: subscription,
        }
    }
}

impl Render for AboutWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let update = &self.app.read(cx).update;
        let busy = update.busy();
        let label = update.label();
        let message = update.message();
        let progress = if let UpdateState::Downloading { received, total } = update {
            Some(if *total == 0 {
                0.
            } else {
                *received as f32 / *total as f32 * 100.
            })
        } else {
            None
        };
        let primary = matches!(update, UpdateState::Available(_) | UpdateState::Ready(_));
        let failed = matches!(update, UpdateState::Failed(_));
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(ui::space().lg)
            .p(ui::space().xl)
            .bg(theme.window)
            .text_color(theme.label)
            .font_family(typography.ui.clone())
            .text_size(typography.ui_size)
            .track_focus(&self.focus_handle)
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        window.remove_window();
                        cx.stop_propagation();
                    } else if event.keystroke.key == "enter" && this.focus_handle.is_focused(window)
                    {
                        this.app.update(cx, |app, cx| app.update_action(cx));
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(ui::space().xs)
                    .child(
                        div()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_2xl()
                            .child("Recon"),
                    )
                    .child(
                        div()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(
                                rust_i18n::t!(
                                    "ui.update.version",
                                    version = env!("CARGO_PKG_VERSION")
                                )
                                .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .mt(ui::space().sm)
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("HTTP interception and traffic analysis")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .gap(ui::space().sm)
                            .when(busy && progress.is_none(), |row| row.child(Spinner::new()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_center()
                                    .text_size(typography.small)
                                    .text_color(if failed {
                                        theme.danger
                                    } else {
                                        theme.secondary
                                    })
                                    .child(message),
                            ),
                    )
                    .when_some(progress, |column, value| {
                        column.child(
                            Progress::new("about-download-progress")
                                .color(theme.accent)
                                .value(value)
                                .accessibility_label(
                                    rust_i18n::t!("ui.update.downloading").to_string(),
                                ),
                        )
                    }),
            )
            .when(matches!(update, UpdateState::Ready(_)), |column| {
                column.child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(rust_i18n::t!("ui.update.restart_note").to_string()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(ui::space().sm)
                    .child(
                        ButtonStyle::Bordered
                            .small_button(
                                "about-release-notes",
                                "Release notes",
                                Some(Icon::Clock),
                                true,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.app.update(cx, |app, cx| {
                                    app.release_notes(&ReleaseNotes, window, cx)
                                })
                            })),
                    )
                    .child(
                        (if primary {
                            ButtonStyle::Filled
                        } else {
                            ButtonStyle::Bordered
                        })
                        .small_button(
                            "about-check-updates",
                            label,
                            if matches!(update, UpdateState::Available(_)) {
                                Some(Icon::ArrowDown)
                            } else {
                                None
                            },
                            !busy,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.app.update(cx, |app, cx| app.update_action(cx))
                        })),
                    ),
            )
            .child(
                ButtonStyle::Bordered
                    .small_button("about-done", "Done", None, true, cx)
                    .on_click(cx.listener(|_, _, window, _| window.remove_window())),
            )
    }
}
