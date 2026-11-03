use super::Workspace;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle};
use gpui_kit::base::Dialog;
use gpui_kit::component::dialog::{
    DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    App, Context, Entity, FocusHandle, IntoElement, ParentElement, RenderOnce, ScrollHandle,
    SharedString, Styled, TestSupportExt as _, Window, div, prelude::*,
};
#[derive(IntoElement)]
struct ConfirmationBody {
    key: &'static str,
    content: DialogContent,
}
impl RenderOnce for ConfirmationBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window
            .use_keyed_state(
                SharedString::from(format!("confirmation-scroll-{}", self.key)),
                cx,
                |_, _| ScrollHandle::default(),
            )
            .read(cx)
            .clone();
        div()
            .id(SharedString::from(format!(
                "confirmation-body-{}",
                self.key
            )))
            .debug_selector(|| "confirmation-body".into())
            .min_h_0()
            .flex_shrink(1.0)
            .max_h(gpui_kit::rems(14.0))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .vertical_scrollbar(&scroll)
            .child(self.content)
    }
}
pub(super) struct ConfirmFocus {
    panel: FocusHandle,
    trigger: FocusHandle,
    inside: bool,
    previous: Option<FocusHandle>,
}
pub(super) struct ConfirmSpec {
    pub key_context: &'static str,
    pub title: SharedString,
    pub detail: SharedString,
    pub subject: Option<SharedString>,
    pub cancel_id: &'static str,
    pub cancel_label: SharedString,
    pub confirm_id: &'static str,
    pub confirm_label: SharedString,
    pub confirm_icon: Option<crate::assets::Icon>,
    pub destructive: bool,
    pub extra_action: Option<gpui_kit::AnyElement>,
}
impl Workspace {
    pub(super) fn confirmation_focus_state(
        key: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ConfirmFocus> {
        window.use_keyed_state(key.into(), cx, |_, cx| ConfirmFocus {
            panel: cx.focus_handle(),
            trigger: cx.focus_handle(),
            inside: false,
            previous: None,
        })
    }
    pub(super) fn confirmation_handles(
        state: &Entity<ConfirmFocus>,
        cx: &Context<Self>,
    ) -> (FocusHandle, FocusHandle) {
        let state = state.read(cx);
        (state.panel.clone(), state.trigger.clone())
    }
    pub(super) fn step_confirmation_focus(
        &self,
        open: bool,
        state: &Entity<ConfirmFocus>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (inside, panel, trigger) = {
            let focus = state.read(cx);
            (focus.inside, focus.panel.clone(), focus.trigger.clone())
        };
        if open == inside {
            return;
        }
        if !open && !panel.contains_focused(window, cx) {
            state.update(cx, |focus, _| focus.inside = false);
            return;
        }
        let previous = if open {
            window.focused(cx)
        } else {
            state.read(cx).previous.clone()
        };
        let destination = if open {
            panel
        } else {
            previous.clone().unwrap_or(trigger)
        };
        cx.defer_in(window, move |_, window, cx| {
            window.focus(&destination, cx);
            if open {
                window.focus_next(cx);
            }
        });
        state.update(cx, |focus, _| {
            focus.inside = open;
            if open {
                focus.previous = previous;
            }
        });
    }
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub(super) fn render_confirmation(
        &self,
        open: bool,
        spec: ConfirmSpec,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        on_cancel: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
        on_confirm: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !open {
            return None;
        }
        let theme = *theme;
        let panel = panel.clone();
        let confirm_style = if spec.destructive {
            ButtonStyle::Destructive
        } else {
            ButtonStyle::Filled
        };
        let cancel = on_cancel.clone();
        let confirm = on_confirm.clone();
        let cancel_listener = cx.listener(move |this, _, window, cx| cancel(this, window, cx));
        let confirm_listener = cx.listener(move |this, _, window, cx| confirm(this, window, cx));
        Some(
            Dialog::new(cx)
                .focus_handle(panel.clone())
                .p(ui::space().lg)
                .items_center()
                // Keep a centered decision slightly above the optical midpoint.
                .pb(ui::space().lg + ui::space().xxl + ui::space().xxl)
                .backdrop(div().absolute().size_full())
                .on_cancel(move |event, window, cx| {
                    cancel_listener(event, window, cx);
                    true
                })
                .on_ok(move |event, window, cx| {
                    confirm_listener(event, window, cx);
                    true
                })
                .popup(
                    ui::card(&theme)
                        .debug_selector(|| "confirmation-panel".into())
                        .rounded(theme.radius_surface)
                        .w(gpui_kit::rems(26.0))
                        .max_w_full()
                        .max_h_full()
                        .p(ui::space().lg)
                        .gap(ui::space().md)
                        .shadow_md()
                        .key_context(spec.key_context)
                        // Bridge Recon's existing traversal actions into the modal.
                        .on_action({
                            let panel = panel.clone();
                            cx.listener(move |_, _: &crate::FocusNext, window, cx| {
                                ui::cycle_focus_within(&panel, true, window, cx)
                            })
                        })
                        .on_action({
                            let panel = panel.clone();
                            cx.listener(move |_, _: &crate::FocusPrev, window, cx| {
                                ui::cycle_focus_within(&panel, false, window, cx)
                            })
                        })
                        .on_action({
                            let on_cancel = on_cancel.clone();
                            cx.listener(move |this, _: &super::Dismiss, window, cx| {
                                on_cancel(this, window, cx)
                            })
                        })
                        .on_action({
                            let on_confirm = on_confirm.clone();
                            cx.listener(move |this, _: &super::ConfirmDialog, window, cx| {
                                on_confirm(this, window, cx)
                            })
                        })
                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation()
                        })
                        .child(
                            DialogHeader::new().flex_none().child(
                                DialogTitle::new()
                                    .text_size(typography.ui_size)
                                    .text_color(theme.label)
                                    .child(crate::i18n::text(spec.title)),
                            ),
                        )
                        .child(ConfirmationBody {
                            key: spec.confirm_id,
                            content: DialogContent::new()
                                .flex_none()
                                .gap(ui::space().xs)
                                .when_some(spec.subject, |body, subject| {
                                    body.child(
                                        div()
                                            .id("confirmation-subject")
                                            .test_support()
                                            .debug_selector(|| "confirmation-subject".into())
                                            .aria_label(subject.clone())
                                            .text_color(theme.label)
                                            .text_size(typography.ui_size)
                                            .whitespace_normal()
                                            .child(subject),
                                    )
                                })
                                .child(
                                    DialogDescription::new()
                                        .text_size(typography.small)
                                        .text_color(theme.secondary)
                                        .child(crate::i18n::text(spec.detail)),
                                ),
                        })
                        .child(
                            DialogFooter::new()
                                .flex_none()
                                .flex_wrap()
                                .gap(ui::space().sm)
                                .child(
                                    ButtonStyle::Bordered
                                        .button(spec.cancel_id, spec.cancel_label, None, true, cx)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            on_cancel(this, window, cx)
                                        })),
                                )
                                .children(spec.extra_action)
                                .child(
                                    confirm_style
                                        .button(
                                            spec.confirm_id,
                                            spec.confirm_label,
                                            spec.confirm_icon,
                                            true,
                                            cx,
                                        )
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            on_confirm(this, window, cx)
                                        })),
                                ),
                        ),
                ),
        )
    }
}
impl Workspace {
    fn bulk_words(&self, action: &super::BulkAction) -> (String, &'static str, &'static str) {
        use super::BulkAction;
        match action {
            BulkAction::DeleteRows(_, ids) => (
                rust_i18n::t!("ui.dialog.bulk.delete_rows", count = ids.len().to_string())
                    .to_string(),
                "The rows are removed from the log on disk. This cannot be undone.",
                "Delete",
            ),
            BulkAction::DropAllHeld => (
                rust_i18n::t!(
                    "ui.dialog.bulk.drop_held",
                    count = self.proxy.held.len().to_string()
                )
                .to_string(),
                "Their connections are closed. This cannot be undone.",
                "Drop all",
            ),
            BulkAction::ClearSockets => (
                rust_i18n::t!(
                    "ui.dialog.bulk.clear_sockets",
                    count = self.proxy.sockets.len().to_string()
                )
                .to_string(),
                "Every recorded frame is forgotten. This cannot be undone.",
                "Clear",
            ),
            BulkAction::ClearComparer => (
                rust_i18n::t!(
                    "ui.dialog.bulk.clear_comparer",
                    count = self.comparer.items.len().to_string()
                )
                .to_string(),
                "The captured messages stay in their own tools. This cannot be undone.",
                "Clear",
            ),
        }
    }
    pub(super) fn run_bulk_action(&mut self, cx: &mut Context<Self>) {
        use super::BulkAction;
        let Some(action) = self.bulk_confirm.take() else {
            return;
        };
        match action {
            BulkAction::DeleteRows(which, ids) => self.delete_rows(which, ids, cx),
            BulkAction::DropAllHeld => self.drop_every_held(cx),
            BulkAction::ClearSockets => self.forget_sockets(cx),
            BulkAction::ClearComparer => self.forget_comparer_items(cx),
        }
        cx.notify();
    }
    /// The one modal for bulk, irreversible actions, drawn above whichever tool is open.
    pub(super) fn render_bulk_confirmation(
        &self,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let action = self.bulk_confirm.as_ref()?;
        let (title, detail, confirm) = self.bulk_words(action);
        self.render_confirmation(
            true,
            ConfirmSpec {
                key_context: "BulkConfirm",
                title: title.into(),
                detail: detail.into(),
                subject: None,
                cancel_id: "bulk-confirm-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "bulk-confirm-accept",
                confirm_label: confirm.into(),
                confirm_icon: Some(crate::assets::Icon::Trash),
                destructive: true,
                extra_action: None,
            },
            theme,
            typography,
            panel,
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.bulk_confirm = None;
                cx.notify();
            }),
            std::rc::Rc::new(|this: &mut Self, _, cx| this.run_bulk_action(cx)),
            cx,
        )
    }
}
