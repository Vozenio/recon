use super::*;

impl Workspace {
    pub(in crate::app) fn render_resources(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(position) = self.resources.restored_position.take() {
            for (state, value, choices) in [
                (
                    &self.resources.type_filter,
                    position.type_filter,
                    ResourceChoice::TYPES,
                ),
                (
                    &self.resources.state_filter,
                    position.state_filter,
                    ResourceChoice::STATES,
                ),
            ] {
                let choice: Option<ResourceChoice> = serde_json::from_str(&value).ok();
                let index = choice
                    .and_then(|choice| choices.iter().position(|v| *v == choice))
                    .unwrap_or(0);
                state.update(cx, |state, cx| {
                    state.set_selected_index(Some(IndexPath::new(index)), window, cx)
                });
            }
            self.resources.list_scroll = gpui_kit::component::VirtualListScrollHandle::new();
            crate::app::work_position::restore_offset(
                self.resources.list_scroll.base_handle(),
                position.scroll,
            );
        }
        self.reconcile_resource_selection(cx);
        let content_width = self.page_width(window);
        let compact = ui::master_detail_compact(content_width, typography);
        let preferred_list_width = Workspace::split_size(
            &self.resources.split,
            0,
            self.settings.window.resources_list_width,
            300.0,
            cx,
        );
        let (minimum_list_width, maximum_list_width) =
            ui::master_list_bounds(content_width, typography);
        // An empty project has nothing to select, so the page is one list with a single empty
        // state, as Findings is, instead of a list beside a "Select a resource" placeholder.
        let empty = self.resources.store.entries.is_empty()
            && !self.resources.editing
            && self.resources.load_error.is_none();
        let detail = self.resources.editing || self.resources.detail_open;
        // Searching or filtering can close the open resource; the layout then stays as it was.
        let filtering = !self.resources.search.read(cx).text().is_empty()
            || self.resource_type_filter_index(cx) != 0
            || self.resource_state_filter_index(cx) != 0;
        if !filtering {
            self.resources.split_layout.set(detail);
        }
        let split = if filtering {
            self.resources.split_layout.get() || detail
        } else {
            detail
        };
        let ids = self.visible_resource_ids(cx);
        let count = ids.len();
        let sizes = std::rc::Rc::new(vec![
            gpui_kit::size(
                gpui_kit::px(0.0),
                px(ui::name_row_height(typography))
            );
            ids.len()
        ]);
        let row_theme = *theme;
        let wide = !split && !compact;
        let row_typography = typography.clone();
        let rows = gpui_kit::component::v_virtual_list(
            cx.entity(),
            "resource-rows",
            sizes,
            move |this, range, window, cx| {
                range
                    .filter_map(|index| {
                        let id = *ids.get(index)?;
                        let resource = this.resources.store.entries.iter().find(|r| r.id == id)?;
                        let title = resource.name.clone();
                        let (symbol, tile) = resource_symbol(resource.kind);
                        let state = resource.status(crate::project::now());
                        let status = match state {
                            "expired" => Some(("Expired", row_theme.warning)),
                            "needs_input" => Some(("Needs input", row_theme.secondary)),
                            _ => None,
                        };
                        Some(
                            // The row's highlight starts where the search field above it does.
                            div().px(px(ui::BAND_INSET)).child(
                                ui::collection_table_row_button(
                                    ("resource-row", id),
                                    div()
                                        .flex()
                                        .items_center()
                                        .w_full()
                                        .min_w_0()
                                        .gap(ui::space().sm)
                                        .font_family(row_typography.ui.clone())
                                        .text_size(row_typography.ui_size)
                                        .line_height(row_typography.ui_size * 1.5)
                                        .child(ui::icon_tile(symbol, tile))
                                        .child(div().flex_1().min_w_0().child(
                                            ui::TruncatedLabel::new(
                                                ("resource-name", id),
                                                title.clone(),
                                            ),
                                        ))
                                        .when(wide, |row| {
                                            row.child(
                                                div()
                                                    .flex_none()
                                                    .w(px(120.0))
                                                    .text_size(row_typography.small)
                                                    .text_color(row_theme.secondary)
                                                    .child(crate::i18n::text(
                                                        resource.kind.label(),
                                                    )),
                                            )
                                        })
                                        .when(wide, |row| {
                                            row.child(
                                                div()
                                                    .flex_none()
                                                    .w(px(100.0))
                                                    .text_size(row_typography.small)
                                                    .text_color(status.map_or(
                                                        row_theme.secondary,
                                                        |(_, color)| color,
                                                    ))
                                                    .child(
                                                        status
                                                            .map_or(String::new(), |(label, _)| {
                                                                crate::i18n::text(label)
                                                            }),
                                                    ),
                                            )
                                        })
                                        .when(!wide, |row| {
                                            row.when_some(status, |row, (label, color)| {
                                                row.child(
                                                    div()
                                                        .flex_none()
                                                        .text_size(row_typography.small)
                                                        .text_color(color)
                                                        .child(crate::i18n::text(label)),
                                                )
                                            })
                                        }),
                                    this.resources.selected == Some(id),
                                    &this.resources.list_focus,
                                    window,
                                    cx,
                                    &row_theme,
                                )
                                .justify_start()
                                .h(px(ui::name_row_height(&row_typography)))
                                .px(ui::space().md)
                                .accessibility_label(format!(
                                    "{} · {}",
                                    title,
                                    crate::i18n::text(resource.kind.label())
                                ))
                                .debug_selector(move || format!("resource-row-{id}"))
                                .on_mouse_down(
                                    gpui_kit::MouseButton::Right,
                                    cx.listener(
                                        move |this,
                                              event: &gpui_kit::MouseDownEvent,
                                              window,
                                              cx| {
                                            cx.stop_propagation();
                                            this.navigate_resource(
                                                ResourceNavigation::Menu(id, event.position),
                                                window,
                                                cx,
                                            );
                                        },
                                    ),
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.navigate_resource(
                                            ResourceNavigation::Select(id),
                                            window,
                                            cx,
                                        )
                                    },
                                )),
                            ),
                        )
                    })
                    .collect::<Vec<_>>()
            },
        )
        .track_scroll(&self.resources.list_scroll)
        .size_full();
        let list = div()
            .id("resource-list-scroll")
            .track_focus(&self.resources.list_focus)
            .key_context("ReconList")
            .on_action(cx.listener(|this, _: &ListUndoDelete, _, cx| {
                this.undo_resource_delete(cx);
            }))
            .on_action(cx.listener(|this, _: &gpui_kit::base::input::Undo, _, cx| {
                this.undo_resource_delete(cx);
            }))
            .on_action(cx.listener(|this, _: &ListUp, window, cx| {
                this.move_resource_selection(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDown, window, cx| {
                this.move_resource_selection(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListOpen, window, cx| {
                if let Some(id) = this.resources.selected {
                    this.navigate_resource(ResourceNavigation::Select(id), window, cx);
                }
            }))
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            // The list keeps its focus target when empty so ⌘F and list keys still reach the page.
            .when(!empty, |el| {
                el.child(rows)
                    .vertical_scrollbar(&self.resources.list_scroll)
            })
            .when(empty, |el| {
                el.child(
                    ui::empty_state(
                        "No resources yet",
                        "Add guides, variables or credentials for all projects.",
                        Icon::Book,
                        theme,
                        typography,
                    )
                    .debug_selector(|| "resources-empty".into()),
                )
            });
        let search = ui::collection_search(
            self.resources
                .search
                .read(cx)
                .focus_handle
                .is_focused(window),
            self.resources.search.clone(),
            theme,
        )
        .debug_selector(|| "resource-search".into())
        .hint(ui::Tooltip::text("Search names or usage"));
        let header = ui::collection_header(
            search,
            self.anchored_menu_button(
                ui::collection_new_button(
                    "resource-new",
                    "resource-new",
                    self.resources.load_error.is_none(),
                    cx,
                ),
                MenuTarget::ResourceNew,
                cx,
            ),
        );
        let count_label = crate::app::result_count(count, self.resources.store.entries.len());
        let left = ui::work_panel(theme)
            .debug_selector(|| "resources-master".into())
            .min_h_0()
            .when(!compact, |el| el.size_full().min_w_0())
            .when(compact, |el| el.flex_1())
            .child(header)
            .child({
                let type_index = self.resource_type_filter_index(cx);
                let type_labels =
                    ["All", "Guides", "Variables", "Credentials"].map(crate::i18n::text);
                let state_index = self.resource_state_filter_index(cx);
                let state_label = crate::i18n::text(ResourceChoice::STATES[state_index].label());
                let target = MenuTarget::ResourceTypes;
                let categories = self
                    .anchored_menu_button(
                        ui::filter_button(
                            "resource-type-menu",
                            type_labels[type_index].clone(),
                            self.menu_is_open(target),
                            theme,
                            typography,
                            cx,
                        )
                        .debug_selector(|| "resource-type-menu".into()),
                        target,
                        cx,
                    )
                    .flex_none()
                    .into_any_element();
                let target = MenuTarget::ResourceFilters;
                ui::collection_filters(theme)
                    .debug_selector(|| "resource-filters".into())
                    .child(categories)
                    .child(
                        self.anchored_menu_button(
                            ui::filter_button(
                                "resource-state-filter",
                                state_label,
                                self.menu_is_open(target),
                                theme,
                                typography,
                                cx,
                            )
                            .debug_selector(|| "resource-state-filter".into()),
                            target,
                            cx,
                        )
                        .flex_none(),
                    )
                    .child(div().flex_1().min_w(ui::space().xs))
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(|| "resource-count".into())
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(count_label.clone()),
                    )
            })
            .when(
                count == 0 && !self.resources.store.entries.is_empty(),
                |el| {
                    el.child(
                        ui::empty_state(
                            "No matching resources",
                            "Clear the search and filters to see every resource.",
                            Icon::Search,
                            theme,
                            typography,
                        )
                        .flex_1()
                        .debug_selector(|| "resource-no-match".into())
                        .child(
                            ButtonStyle::Bordered
                                .button("resource-clear-filters", "Clear filters", None, true, cx)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.clear_resource_filters(window, cx)
                                })),
                        ),
                    )
                },
            )
            .child(list)
            .when_some(self.resources.load_error.clone(), |el, error| {
                el.child(
                    div()
                        .p(ui::space().md)
                        .text_color(theme.danger)
                        .child(error),
                )
            });
        let right = self.render_resource_detail(compact, detail, theme, typography, window, cx);
        let mut page = div()
            .id("resources")
            .debug_selector(|| "resources".into())
            .flex()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .min_w_0();
        let (left, right) = (ui::page_card(theme, left), ui::page_card(theme, right));
        if empty {
            return page.child(left).into_any_element();
        }
        // Like Findings: the list takes the page until a resource is opened beside it.
        if !compact && split {
            let preferred = preferred_list_width;
            let (minimum, maximum) = (minimum_list_width, maximum_list_width);
            return page
                .gap_0()
                .child(ui::master_detail_split(
                    "resources-split",
                    &self.resources.split,
                    preferred,
                    (minimum, maximum),
                    left,
                    right,
                    theme,
                ))
                .into_any_element();
        }
        if !detail {
            page = page.child(left);
        }
        if detail {
            page = page.child(right);
        }
        page.into_any_element()
    }
}
