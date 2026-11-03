use super::*;
use gpui_kit::AnimationExt as _;

const PAYLOAD_WIDTH: f32 = 280.0;
const PAYLOAD_INPUT_HEIGHT: f32 = 56.0;
const RESPONSE_HEIGHT: f32 = 180.0;
const NUM_WIDTH: f32 = 44.0;
const STATUS_WIDTH: f32 = 80.0;
const MATCH_WIDTH: f32 = 56.0;
const EXTRACT_WIDTH: f32 = 140.0;
const DURATION_WIDTH: f32 = 88.0;
const LENGTH_WIDTH: f32 = 88.0;
const NOTE_WIDTH: f32 = 120.0;

impl Attack {
    fn name(self) -> &'static str {
        match self {
            Self::Sniper => "Sniper",
            Self::Pitchfork => "Pitchfork",
            Self::ClusterBomb => "Cluster bomb",
            Self::BatteringRam => "Battering Ram",
        }
    }
    fn slug(self) -> &'static str {
        match self {
            Self::Sniper => "intruder-sniper",
            Self::Pitchfork => "intruder-pitchfork",
            Self::ClusterBomb => "intruder-cluster",
            Self::BatteringRam => "intruder-battering-ram",
        }
    }
}

/// How long a new result's row flashes.
const FLASH: std::time::Duration = std::time::Duration::from_millis(600);
impl Workspace {
    pub(in crate::app) fn render_intruder_attack(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let attack = self.intruder.attack;
        let mut track = ui::segmented_track(theme).debug_selector(|| "intruder-attack".into());
        for option in Attack::ALL {
            let id = option.slug();
            track = track.child(
                ui::segment(
                    SharedString::new_static(id),
                    option.name(),
                    attack == option,
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(move || format!("intruder-attack-{id}"))
                .on_click(cx.listener(move |this, _, _, cx| this.set_intruder_attack(option, cx))),
            );
        }
        div()
            .flex()
            .items_center()
            .gap(ui::space().xs)
            .child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(crate::i18n::text("Attack")),
            )
            .child(track)
    }
    pub(in crate::app) fn render_intruder_pause(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.intruder.running {
            return None;
        }
        let paused = self.intruder.paused;
        Some(
            ButtonStyle::Bordered
                .button(
                    "intruder-pause",
                    if paused { "Resume" } else { "Pause" },
                    None,
                    true,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_intruder_pause(cx))),
        )
    }
    pub(in crate::app) fn render_intruder_start(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.intruder.running;
        let ready = !markers(self.intruder.request.read(cx).text()).is_empty()
            && self.intruder.sets.iter().any(|set| !set.is_empty());
        let (label, glyph, style) = if running {
            ("Stop", Icon::Stop, ButtonStyle::Bordered)
        } else {
            ("Start", Icon::Send, ButtonStyle::Filled)
        };
        style
            .button("intruder-start", label, Some(glyph), running || ready, cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_intruder_run(cx)))
    }
    fn render_intruder_analysis_controls(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.intruder;
        let mut controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(ui::space().xs)
            .child(
                ui::toggle_chip(
                    "intruder-configuration",
                    "Configuration",
                    state.configuration_open,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.intruder.configuration_open = !this.intruder.configuration_open;
                    cx.notify();
                })),
            )
            .child(
                ui::toggle_chip(
                    "intruder-snapshot",
                    "Run inputs",
                    state.snapshot_open,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.intruder.snapshot_open = !this.intruder.snapshot_open;
                    cx.notify();
                })),
            );
        if let Some(snapshot) = &state.snapshot {
            controls = controls.child(format!(
                "{} · {}",
                snapshot.attack.name(),
                snapshot.payloads.iter().map(Vec::len).sum::<usize>()
            ));
        }
        let mut track = ui::segmented_track(theme).debug_selector(|| "intruder-filters".into());
        for (ix, filter) in ResultFilter::ALL.into_iter().enumerate() {
            track = track.child(
                ui::segment(
                    format!(
                        "intruder-filter-{}",
                        ["all", "anomalies", "matched", "extracted", "failed"][ix]
                    ),
                    filter.label(),
                    state.filter == filter,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.set_intruder_filter(filter, cx))),
            );
        }
        controls.child(track)
    }
    pub(in crate::app) fn render_intruder(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let compact =
            self.workspace_width(window) < 720.0 * self.settings.appearance.text_size / 13.0;
        let body = div()
            .id("intruder-body")
            .debug_selector(|| "intruder".into())
            .flex_1()
            .min_h_0()
            .p(px(PANE_PAD))
            .flex()
            .flex_col()
            .gap(px(PANE_PAD))
            .when(compact, |body| body.overflow_y_scroll());
        let middle = div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap(px(PANE_PAD))
            .when(compact, |middle| middle.flex_col().flex_none().h(px(612.0)))
            .child(
                self.render_intruder_request(&theme, typography, cx)
                    .when(compact, |request| request.flex_none().w_full().h(px(240.0))),
            )
            .child(
                self.render_intruder_payloads(&theme, typography, window, cx)
                    .when(compact, |payloads| payloads.w_full().h(px(360.0))),
            );
        let controls = ui::action_bar(&theme)
            .debug_selector(|| "intruder-actions".into())
            .child(self.render_intruder_attack(&theme, typography, cx))
            .child(ui::toolbar_spacer())
            .children(self.render_intruder_pause(cx))
            .child(self.render_intruder_start(cx));
        let mut page = body;
        if self.intruder.configuration_open {
            page = page.child(middle);
        }
        page = page
            .child(self.render_intruder_analysis_controls(&theme, typography, cx))
            .child(self.render_intruder_results(&theme, typography, cx));
        if self.intruder.snapshot_open {
            page = page.child(
                div()
                    .h_48()
                    .flex()
                    .items_stretch()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.intruder.snapshot_request.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.intruder.snapshot_payloads.clone()),
                    ),
            );
        }
        if self.intruder.selected.is_some() {
            page = page.child(self.render_intruder_response(&theme, typography));
        }
        self.hoist_top_bar(controls);
        ui::page().child(page).into_any_element()
    }
    fn render_intruder_request(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &Context<Self>,
    ) -> Div {
        let theme = *theme;
        let count = markers(self.intruder.request.read(cx).text()).len();
        let header = header_row("Request")
            .border_b_1()
            .border_color(theme.hairline())
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(crate::i18n::text("Request")),
            )
            // The target follows the loaded request, so it is named in the request's own
            // header — shown, not edited, so plain text rather than a field.
            .child(
                div()
                    .debug_selector(|| "intruder-target".into())
                    .min_w_0()
                    .truncate()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .font_family(typography.ui.clone())
                    .child(SharedString::from(self.intruder_effective_target(cx))),
            )
            .child(div().flex_1().min_w(ui::space().sm))
            .child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(
                        rust_i18n::t!(
                            "ui.label.point_count",
                            count = (count).to_string(),
                            p0 = (if count == 1 { "" } else { "s" }).to_string()
                        )
                        .to_string(),
                    ),
            )
            .child(
                ButtonStyle::Ghost
                    .small_button(
                        "intruder-add-marker",
                        "Add §marker§",
                        Some(Icon::Plus),
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.add_marker(cx))),
            );
        ui::card(&theme)
            .debug_selector(|| "intruder-request".into())
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.intruder.request.clone()),
            )
    }
    fn render_intruder_payloads(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *theme;
        let payload_focused = self
            .intruder
            .payload_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let grep_focused = self
            .intruder
            .grep_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let extract_focused = self
            .intruder
            .extract_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let payloads: Vec<String> = self.active_payloads().to_vec();
        let count = payloads.len();
        let points = markers(self.intruder.request.read(cx).text()).len();
        let active = self.intruder.active_set.min(points.saturating_sub(1));
        let numbers = self.intruder.numbers;
        let mut header = header_row("Payloads")
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(crate::i18n::text("Payloads")),
            );
        if points > 1 {
            let mut track = ui::segmented_track(&theme).debug_selector(|| "intruder-set".into());
            for point in 0..points {
                let id = format!("intruder-set-{point}");
                track = track.child(
                    ui::segment(
                        SharedString::from(id.clone()),
                        format!("§{}", point + 1),
                        point == active,
                        &theme,
                        typography,
                        cx,
                    )
                    .debug_selector(move || format!("intruder-set-{point}"))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_payload_set(point, cx)),
                    ),
                );
            }
            header = header.child(div().flex_none().px(ui::space().sm).child(track));
        }
        let header = header.child(div().flex_1()).child(
            div()
                .flex_none()
                .text_size(typography.small)
                .text_color(theme.tertiary)
                .child(items(count)),
        );
        let header = if self.intruder.payload_limit_reached {
            header.child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text("Numeric range capped at 20,000")),
            )
        } else if self.intruder.attack == Attack::BatteringRam {
            header.child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text("Same payload at every insertion point")),
            )
        } else {
            header
        };
        let mut list = div()
            .id("intruder-payloads")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for (index, payload) in payloads.iter().enumerate() {
            list = list.child(
                div()
                    .id(("intruder-payload", index))
                    .debug_selector(move || format!("intruder-payload-{index}"))
                    .h(px(ui::TABLE_ROW_HEIGHT))
                    .flex_none()
                    .px(px(ui::BAND_INSET))
                    .flex()
                    .items_center()
                    .gap(ui::space().xs)
                    .hover(|style| style.bg(theme.row_hover()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(typography.ui.clone())
                            .text_size(typography.small)
                            .child(SharedString::from(payload.clone())),
                    )
                    .child(
                        ui::micro_button(("intruder-remove", index), Icon::Close, &theme).on_click(
                            cx.listener(move |this, _, _, cx| this.remove_payload(index, cx)),
                        ),
                    ),
            );
        }
        // Same inset as the Payloads title and rows above, so the card has one left edge; the
        // chip and + line up with the editor's first line rather than floating at its middle.
        let field = div()
            .flex_none()
            .border_t_1()
            .border_color(theme.hairline())
            .px(px(ui::BAND_INSET))
            .py(ui::space().sm)
            .flex()
            .flex_wrap()
            .items_start()
            .gap(ui::space().xs)
            .child(
                ui::field(payload_focused, &theme)
                    // The multi-line editor paints a white gutter, so its well is white too.
                    .bg(theme.elevated)
                    .border_color(if payload_focused {
                        theme.accent
                    } else {
                        theme.separator
                    })
                    .w_full()
                    .min_w_0()
                    .h(px(PAYLOAD_INPUT_HEIGHT))
                    .items_start()
                    .py(ui::space().xxs)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.intruder.payload_field.clone()),
                    ),
            )
            .child(
                ui::toggle_chip(
                    "intruder-numbers",
                    if numbers { "1-N" } else { "List" },
                    numbers,
                    &theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_payload_numbers(cx))),
            )
            .child(
                ButtonStyle::Bordered
                    .button(
                        "intruder-add-payload",
                        "Add payload",
                        Some(Icon::Plus),
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.add_payload(cx))),
            );
        let grep = div()
            .flex_none()
            .border_t_1()
            .border_color(theme.hairline())
            .px(px(ui::BAND_INSET))
            .py(ui::space().sm)
            .flex()
            .flex_col()
            .gap(ui::space().xxs)
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(crate::i18n::text("Grep responses")),
            )
            .child(
                ui::soft_field(grep_focused, &theme)
                    .flex_none()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.intruder.grep_field.clone()),
                    ),
            )
            .child(
                ui::soft_field(extract_focused, &theme)
                    .flex_none()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.intruder.extract_field.clone()),
                    ),
            );
        ui::card(&theme)
            .debug_selector(|| "intruder-payloads-card".into())
            .flex_none()
            .w(px(PAYLOAD_WIDTH))
            .h_full()
            .child(header)
            .child(list)
            .child(field)
            .child(grep)
    }
    fn render_intruder_results(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *theme;
        let progress = if self.intruder.total == 0 {
            String::new()
        } else {
            let rate = self.intruder.rate();
            let plan = if self.intruder.planned_total > self.intruder.total {
                format!(
                    " of {} planned; capped at {}",
                    self.intruder.planned_total, self.intruder.total
                )
            } else {
                format!(" of {} sent", self.intruder.total)
            };
            format!("{}{plan} · {rate} req/s", self.intruder.sent)
        };
        let header = header_row("Results")
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(crate::i18n::text("Results")),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.tertiary)
                    .child(progress),
            );
        let cell = |width: Option<f32>, numeric: bool, text: SharedString, mono: bool| {
            result_cell(typography, width, numeric, text, mono)
        };
        let head = ui::table_head(&theme, typography)
            .children(
                [
                    ("number", "#", Some(NUM_WIDTH), true, ResultSort::Number),
                    ("payload", "Payload", None, false, ResultSort::Payload),
                    (
                        "status",
                        "Status",
                        Some(STATUS_WIDTH),
                        false,
                        ResultSort::Status,
                    ),
                    (
                        "duration",
                        "Duration",
                        Some(DURATION_WIDTH),
                        true,
                        ResultSort::Duration,
                    ),
                    (
                        "length",
                        "Length",
                        Some(LENGTH_WIDTH),
                        true,
                        ResultSort::Length,
                    ),
                    (
                        "match",
                        "Match",
                        Some(MATCH_WIDTH),
                        false,
                        ResultSort::Match,
                    ),
                    (
                        "extract",
                        "Extract",
                        Some(EXTRACT_WIDTH),
                        false,
                        ResultSort::Extract,
                    ),
                ]
                .into_iter()
                .map(|(id, label, width, numeric, sort)| {
                    // Plain text rather than a button: a button's own padding pushed the
                    // heading right of the cells below it.
                    let label_colour = theme.label;
                    ui::table_cell(width, numeric).child(
                        div()
                            .id(SharedString::from(format!("intruder-sort-{id}")))
                            .min_w_0()
                            .truncate()
                            .cursor(ui::action_cursor(true))
                            .hover(move |style| style.text_color(label_colour))
                            .child(crate::i18n::text(label))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sort_intruder_results(sort, cx)
                            })),
                    )
                }),
            )
            .child(cell(Some(NOTE_WIDTH), false, "Note".into(), false));
        let rows = {
            let sizes = std::rc::Rc::new(vec![
                gpui_kit::size(px(0.0), px(ui::TABLE_ROW_HEIGHT));
                self.intruder.visible.len()
            ]);
            let typography = typography.clone();
            div().flex_1().min_h_0().child(
                gpui_kit::component::v_virtual_list(
                    cx.entity(),
                    "intruder-results",
                    sizes,
                    move |this, range, _window, cx| {
                        range
                            .map(|index| {
                                this.intruder_result_row(
                                    this.intruder.visible[index],
                                    &theme,
                                    &typography,
                                    cx,
                                )
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.intruder.scroll),
            )
        };
        let card = ui::card(&theme)
            .debug_selector(|| "intruder-results-card".into())
            .flex_1()
            .min_h_24()
            .child(header);
        if self.intruder.total == 0 {
            card.child(div().flex_1().min_h_0().child(ui::empty_state(
                "No results yet",
                "Mark insertion points, add payloads, then press Start.",
                Icon::Target,
                &theme,
                typography,
            )))
        } else {
            card.child(
                div()
                    .id("intruder-results-scroll")
                    .debug_selector(|| "intruder-results-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    .child(
                        div()
                            .w_full()
                            .min_w(px(820.0))
                            .h_full()
                            .flex()
                            .flex_col()
                            // Rows and heading sit inside the card like the other lists.
                            .px(px(ui::BAND_INSET))
                            .child(head)
                            .child(rows),
                    ),
            )
        }
    }
    fn intruder_result_row(
        &self,
        index: usize,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let cell = |width: Option<f32>, numeric: bool, text: SharedString, mono: bool| {
            result_cell(typography, width, numeric, text, mono)
        };
        let Some(Some(outcome)) = self.intruder.results.get(index) else {
            return div().h(px(ui::TABLE_ROW_HEIGHT)).into_any_element();
        };
        let selected = self.intruder.selected == Some(index);
        let note = if outcome.outlier {
            "length outlier".into()
        } else {
            outcome.notes.clone()
        };
        let note_colour = if outcome.outlier {
            theme.warning
        } else if outcome.failed {
            theme.danger
        } else {
            theme.secondary
        };

        ui::table_row(
            div()
                .id(("intruder-result", index))
                .test_support()
                .debug_selector(move || format!("intruder-result-{index}")),
            selected,
            &theme,
        )
        .w_full()
        // Table text, a size below a list's, like the other tables.
        .text_size(typography.small)
        .child(cell(
            Some(NUM_WIDTH),
            true,
            (index + 1).to_string().into(),
            false,
        ))
        .child(cell(None, false, outcome.payload.clone(), true))
        .child(cell(
            Some(STATUS_WIDTH),
            false,
            outcome.status.clone(),
            false,
        ))
        .child(cell(
            Some(DURATION_WIDTH),
            true,
            outcome.duration.clone(),
            false,
        ))
        .child(cell(
            Some(LENGTH_WIDTH),
            true,
            outcome.length_label.clone(),
            false,
        ))
        .child(
            ui::table_cell(Some(MATCH_WIDTH), false).child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(if outcome.matched {
                        theme.success
                    } else {
                        theme.tertiary
                    })
                    .child(if outcome.matched { "✓" } else { "" }),
            ),
        )
        .child(cell(
            Some(EXTRACT_WIDTH),
            false,
            outcome.extracted.clone(),
            true,
        ))
        .child(
            ui::table_cell(Some(NOTE_WIDTH), false).child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(note_colour)
                    .child(note),
            ),
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.select_intruder_row(index, cx);
                this.open_context_menu(event.position, crate::app::MenuTarget::IntruderResult, cx);
            }),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.select_intruder_row(index, cx)))
        .map(|row| {
            // A result that has just come in flashes once, so new rows are easy to spot while a
            // run streams in. Rows scrolled into view later are older and do not flash.
            if selected || cx.reduce_motion() || outcome.arrived.elapsed() > FLASH {
                return row.into_any_element();
            }
            let accent = theme.accent;
            row.with_animation(
                ("intruder-new-row", index),
                gpui_kit::Animation::new(FLASH),
                move |row, delta| {
                    row.bg(gpui_kit::Rgba {
                        a: 0.16 * (1.0 - delta),
                        ..accent
                    })
                },
            )
            .into_any_element()
        })
    }
    fn render_intruder_response(&self, theme: &Theme, _typography: &Typography) -> Div {
        let theme = *theme;
        let title = match self.intruder.selected {
            Some(index) => {
                rust_i18n::t!("ui.label.request_label", p0 = (index + 1).to_string()).to_string()
            }
            None => "Response".to_string(),
        };
        let header = header_row("Response")
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .flex_none()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(title),
            );
        ui::card(&theme)
            .debug_selector(|| "intruder-response".into())
            .flex_none()
            .h(px(RESPONSE_HEIGHT))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(if self.intruder.detail_request {
                        self.intruder.sent_request.clone()
                    } else {
                        self.intruder.response.clone()
                    })
                    .when(self.intruder.comparing, |detail| {
                        detail.child(self.intruder.baseline_response.clone())
                    }),
            )
    }
}
fn result_cell(
    typography: &Typography,
    width: Option<f32>,
    numeric: bool,
    text: SharedString,
    mono: bool,
) -> Div {
    ui::table_cell(width, numeric).child(
        div()
            .min_w_0()
            .truncate()
            .when(mono, |el| el.font_family(typography.mono.clone()))
            .child(text),
    )
}
