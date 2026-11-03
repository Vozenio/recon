use super::*;
use crate::ui;
use gpui_kit::{IntoElement, Render, div, px};

pub(super) const WIDTH: f32 = 880.0;
pub(super) const HEIGHT: f32 = 640.0;

/// The settings surface observes the workspace without joining its command or focus tree.
pub(super) struct SettingsWindow {
    app: Entity<Workspace>,
    focus: FocusHandle,
    _subscription: Subscription,
}

impl SettingsWindow {
    pub(super) fn new(app: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        app.update(cx, |app, cx| app.subscribe_settings_inputs(window, cx));
        let closing = app.clone();
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |app, cx| app.finish_settings(cx));
            true
        });
        let subscription = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            focus,
            _subscription: subscription,
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| app.finish_settings(cx));
        window.remove_window();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
            return;
        }
        let inner = self.app.update(cx, |app, cx| {
            if app
                .context_menu
                .as_ref()
                .is_some_and(|menu| menu.window == window.window_handle())
            {
                app.close_context_menu(cx);
                return true;
            }
            if app.proxy.confirm_reset_proxy || app.proxy.confirm_regenerate_root {
                app.proxy.confirm_reset_proxy = false;
                app.proxy.confirm_regenerate_root = false;
                cx.notify();
                return true;
            }
            false
        });
        if !inner {
            self.close(window, cx);
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let label = crate::i18n::text(self.app.read(cx).settings_section_label());
        window.set_window_title(&label);
        let content = self.app.update(cx, |app, cx| {
            app.claim_menu_focus(window, cx);
            let page = app.render_settings(window, cx);
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .flex()
                .flex_col()
                .child(page)
                .when_some(
                    app.context_menu
                        .clone()
                        .filter(|menu| menu.window == window.window_handle()),
                    |root, menu| {
                        root.child(app.render_context_menu(&menu, &theme, &typography, cx))
                    },
                )
        });
        div()
            .id("settings-window")
            .debug_selector(|| "settings-window".into())
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.elevated)
            .text_color(theme.label)
            .font_family(typography.ui.clone())
            .text_size(typography.ui_size)
            .line_height(gpui_kit::relative(1.5))
            .track_focus(&self.focus)
            .key_context("Settings")
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|_, _: &OpenSettings, _, _| {}))
            .on_action(cx.listener(
                |this, action: &crate::editor::OpenContextMenu, window, cx| {
                    this.app.update(cx, |app, cx| {
                        app.open_context_menu(
                            action.position,
                            MenuTarget::Text(TextField::Input),
                            cx,
                        );
                        action
                            .editor
                            .update(cx, |editor, cx| editor.retain_menu_selection(true, cx));
                        if let Some(menu) = app.context_menu.as_mut() {
                            menu.editor = Some(action.editor.clone());
                            menu.window = window.window_handle();
                        }
                    });
                },
            ))
            .child(
                ui::window_titlebar(&theme)
                    .bg(theme.elevated)
                    .debug_selector(|| "settings-titlebar".into())
                    .relative()
                    // The page names itself at the top of its content; the bar only drags.
                    .border_b_0()
                    .child(div().absolute().size_full().map(ui::window_drag)),
            )
            .child(content)
    }
}

impl Workspace {
    pub(super) fn finish_settings(&mut self, cx: &mut Context<Self>) {
        self.commit_size_field(SizeField::Text, cx);
        self.commit_size_field(SizeField::Message, cx);
        self.commit_timeout_field(cx);
        self.commit_upstream_proxy_field(cx);
        self.settings_window = None;
        self.proxy.confirm_reset_proxy = false;
        self.proxy.confirm_regenerate_root = false;
        if self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.window != self.main_window)
        {
            self.take_context_menu(cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub(super) fn show_settings_window(&mut self, cx: &mut Context<Self>) {
        let app = cx.entity();
        cx.defer(move |cx| {
            if let Some(handle) = app.read(cx).settings_window
                && handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            {
                return;
            }
            // Open over the main window, on its display; without one, fall back to the primary.
            let size = gpui_kit::size(px(WIDTH), px(HEIGHT));
            let main = app.read(cx).main_window;
            let placement = main
                .update(cx, |_, window, cx| {
                    let display = window.display(cx);
                    (
                        window.bounds(),
                        display.as_ref().map(|display| display.id()),
                        display.map(|display| display.visible_bounds()),
                    )
                })
                .ok();
            let (bounds, display_id) = match placement {
                Some((main, display_id, visible)) => {
                    (settings_bounds(main, visible, size), display_id)
                }
                None => (gpui_kit::Bounds::centered(None, size, cx), None),
            };
            let opened = gpui_kit::open_window(
                gpui_kit::WindowOptions {
                    display_id,
                    show: super::show_native_windows(),
                    focus: super::show_native_windows(),
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
                    window_min_size: Some(gpui_kit::size(px(580.0), px(360.0))),
                    app_owns_titlebar_drag: true,
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(crate::i18n::text("Settings").into()),
                        appears_transparent: !cfg!(windows),
                        traffic_light_position: Some(gpui_kit::point(
                            px(ui::MACOS_WINDOW_CONTROL_X),
                            px(ui::MACOS_WINDOW_CONTROL_Y),
                        )),
                    }),
                    is_minimizable: false,
                    ..Default::default()
                },
                cx,
                {
                    let app = app.clone();
                    move |window, cx: &mut App| cx.new(|cx| SettingsWindow::new(app, window, cx))
                },
            );
            app.update(cx, |app, cx| match opened {
                Ok((handle, _)) => {
                    app.settings_window = Some(handle);
                    cx.notify();
                }
                Err(error) => app.report_failure(
                    rust_i18n::t!("ui.feedback.settings_open_error", error = error.to_string())
                        .to_string(),
                    cx,
                ),
            });
        });
    }
}

/// Settings centred on the main window, shrunk to and kept inside that display's usable area.
fn settings_bounds(
    main: gpui_kit::Bounds<gpui_kit::Pixels>,
    visible: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    size: gpui_kit::Size<gpui_kit::Pixels>,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let Some(visible) = visible else {
        return gpui_kit::Bounds::centered_at(main.center(), size);
    };
    let size = size.min(&visible.size);
    let mut bounds = gpui_kit::Bounds::centered_at(main.center(), size);
    bounds.origin.x = bounds
        .origin
        .x
        .clamp(visible.left(), visible.right() - size.width);
    bounds.origin.y = bounds
        .origin
        .y
        .clamp(visible.top(), visible.bottom() - size.height);
    bounds
}
