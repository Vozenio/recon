//! Kit owns input, selection, IME and history; Recon supplies HTTP annotations and domain snapshots.
use super::*;
use crate::theme::{Theme, Typography};
use gpui_kit::Entity;
use gpui_kit::component::input::{
    Editor as KitEditor, EditorState, Input, InputEvent, InputState, NumberInput, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle, TextDecorationCollection, Textarea,
    TextareaState,
};
use gpui_kit::component::{Sizable as _, Size};

pub(super) enum State {
    Input(Entity<InputState>),
    Prose(Entity<TextareaState>),
    Code {
        state: Entity<EditorState>,
        text: TextDecorationCollection,
        ranges: RangeDecorationCollection,
    },
}

macro_rules! with_state {
    ($state:expr, |$entity:ident| $body:expr) => {
        match $state {
            State::Input($entity) => $body,
            State::Prose($entity) => $body,
            State::Code { state: $entity, .. } => $body,
        }
    };
}

/// Upper bound on coloured spans per editor; see where it is checked.
const MAX_HIGHLIGHT_SPANS: usize = 150_000;
impl State {
    fn new(editor: &Editor, window: &mut Window, cx: &mut Context<Editor>) -> Self {
        let value = editor.text.clone();
        match editor.mode {
            EditorMode::SingleLine => State::Input(cx.new(|cx| {
                let mut state = InputState::new(window, cx).default_value(value);
                if editor.number_range.is_some() {
                    state.set_step(None, window, cx);
                }
                state
            })),
            EditorMode::Prose => State::Prose(cx.new(|cx| {
                let state = TextareaState::new(window, cx)
                    .default_value(value)
                    .soft_wrap(editor.wrap);
                if editor.auto_grow {
                    state.auto_grow(1, usize::MAX)
                } else {
                    state
                }
            })),
            EditorMode::Code => {
                let state = cx.new(|cx| {
                    EditorState::new(window, cx)
                        .default_value(value)
                        .soft_wrap(editor.wrap)
                        .line_number(true)
                        .folding(false)
                        .indent_guides(false)
                        .searchable(false)
                        .auto_close(false)
                        .smart_indent(false)
                        .scroll_beyond_last_line(Some(1))
                        .cursor_surrounding_lines(Some(1))
                });
                let (text, ranges) = state.update(cx, |state, cx| {
                    (
                        state.create_decorations_collection(Vec::new(), cx),
                        state.create_range_decorations_collection(Vec::new(), cx),
                    )
                });
                State::Code {
                    state,
                    text,
                    ranges,
                }
            }
        }
    }

    fn subscribe(&self, cx: &mut Context<Editor>) -> Vec<gpui_kit::Subscription> {
        let mut subscriptions = with_state!(self, |entity| vec![
            cx.subscribe(entity, |this, entity, event: &InputEvent, cx| {
                match event {
                    InputEvent::Change => {
                        let value = entity.read(cx).value().to_string();
                        if value != this.text {
                            this.text = value;
                            this.version += 1;
                            this.kit_version = this.version;
                        }
                        this.selection = entity.read(cx).selected_range();
                        this.selection_reversed = entity.read(cx).cursor() == this.selection.start;
                        cx.emit(InputEvent::Change);
                        cx.notify();
                    }
                    InputEvent::Blur => cx.emit(InputEvent::Blur),
                    InputEvent::Focus => cx.emit(InputEvent::Focus),
                    InputEvent::PressEnter { secondary, shift } => {
                        cx.emit(InputEvent::PressEnter {
                            secondary: *secondary,
                            shift: *shift,
                        })
                    }
                }
            }),
            cx.observe(entity, |this, entity, cx| {
                if this.kit_version == this.version && entity.read(cx).text() != this.text.as_str()
                {
                    this.text = entity.read(cx).value().to_string();
                    this.version += 1;
                    this.kit_version = this.version;
                    cx.notify();
                }
                let selected = entity.read(cx).selected_range();
                let reversed = entity.read(cx).cursor() == selected.start;
                if this.selection != selected || this.selection_reversed != reversed {
                    this.selection = selected;
                    this.selection_reversed = reversed;
                    cx.notify();
                }
            }),
        ]);
        if let Self::Input(entity) = self {
            subscriptions.push(cx.subscribe(
                entity,
                |_, _, event: &gpui_kit::component::input::NumberInputEvent, cx| {
                    cx.emit(event.clone())
                },
            ));
        }
        subscriptions
    }

    pub(super) fn sync(&self, editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
        if editor.kit_version != editor.version {
            let value = editor.text.clone();
            with_state!(self, |entity| entity.update(cx, |state, cx| {
                if editor.kit_reset {
                    state.set_value(value, window, cx);
                } else {
                    state.replace_all(value, window, cx);
                }
                state.set_selected_range(editor.selection.clone(), cx);
            }));
            editor.kit_version = editor.version;
            editor.kit_reset = false;
        } else {
            with_state!(self, |entity| {
                if entity.read(cx).selected_range() != editor.selection {
                    entity.update(cx, |state, cx| {
                        state.set_selected_range(editor.selection.clone(), cx)
                    });
                }
            });
        }
        let placeholder: SharedString =
            crate::i18n::text(editor.placeholder.clone().unwrap_or_default()).into();
        with_state!(self, |entity| entity.update(cx, |state, cx| {
            state.set_context_menu_enabled(false);
            state.set_readonly(!editor.editable, cx);
            if state.presentation().placeholder() != &placeholder {
                state.set_placeholder(placeholder, window, cx);
            }
        }));
        let wanted_wrap = editor.wrap && !editor.hold_wrap;
        if editor.kit_wrap != wanted_wrap {
            match self {
                State::Prose(entity) => {
                    entity.update(cx, |state, cx| state.set_soft_wrap(wanted_wrap, window, cx))
                }
                State::Code { state, .. } => {
                    state.update(cx, |state, cx| state.set_soft_wrap(wanted_wrap, window, cx))
                }
                State::Input(_) => {}
            }
            editor.kit_wrap = wanted_wrap;
        }
        if editor.kit_line_numbers != editor.line_numbers {
            if let State::Code { state, .. } = self {
                let shown = editor.line_numbers;
                state.update(cx, |state, cx| state.set_line_number(shown, window, cx));
            }
            editor.kit_line_numbers = editor.line_numbers;
        }
        if let Some(offset) = editor.pending_scroll.take() {
            with_state!(self, |entity| entity
                .update(cx, |state, cx| state.set_scroll_offset(-offset, cx)));
        }
        if let Some(offset) = editor.pending_reveal {
            use gpui_kit::component::input::RopeExt as _;
            with_state!(self, |entity| {
                if let Some(height) = entity.read(cx).line_height() {
                    let row = entity
                        .read(cx)
                        .text()
                        .offset_to_point(offset.min(entity.read(cx).text().len()))
                        .row;
                    entity.update(cx, |state, cx| {
                        state.set_scroll_offset(point(px(0.0), -(height * row as f32)), cx)
                    });
                    editor.pending_reveal = None;
                }
            });
        }
        if let State::Code { state, .. } = self {
            // Only an HTTP message marks the cursor's line; other text reads as plain content.
            let http = crate::inspect::is_http_message(&editor.text);
            state.update(cx, |state, _| state.set_active_line(http));
        }
        if let State::Code { text, ranges, .. } = self {
            use std::hash::{Hash as _, Hasher as _};
            let theme = *cx.global::<Theme>();
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            editor.version.hash(&mut hash);
            editor.matches.hash(&mut hash);
            editor.active_match.hash(&mut hash);
            let menu_selection = editor.menu_selection && !editor.focus_handle.is_focused(window);
            menu_selection.hash(&mut hash);
            if menu_selection {
                editor.selection.hash(&mut hash);
            }
            for (range, _) in &editor.highlights {
                range.hash(&mut hash);
            }
            let key = (
                hash.finish(),
                [
                    theme.label,
                    theme.syntax_key,
                    theme.syntax_string,
                    theme.syntax_number,
                    theme.syntax_keyword,
                    theme.syntax_literal,
                    theme.find_match,
                    theme.find_active,
                    theme.selection_fill(),
                ],
            );
            if editor.kit_annotations != Some(key) {
                let mut spans = Vec::new();
                let marked_ranges = crate::app::message_pane::merged_mark_ranges(
                    editor
                        .matches
                        .iter()
                        .cloned()
                        .chain(editor.highlights.iter().map(|(range, _)| range.clone())),
                );
                let kinds = crate::format::classify_lines(&editor.text);
                let mut start = 0;
                for (index, line) in editor.text.split_inclusive('\n').enumerate() {
                    // A multi-megabyte message is re-coloured on every edit; past this many spans the
                    // rest stays in the base colour so typing remains responsive.
                    if spans.len() > MAX_HIGHLIGHT_SPANS {
                        break;
                    }
                    for (range, token) in crate::format::highlight_line(line, kinds[index]) {
                        crate::app::message_pane::append_marked_token_decorations(
                            start + range.start..start + range.end,
                            token,
                            &marked_ranges,
                            &theme,
                            &mut spans,
                        );
                    }
                    start += line.len();
                }
                text.set(spans, cx);
                let marks: Vec<_> = editor
                    .matches
                    .iter()
                    .enumerate()
                    .map(|(index, range)| {
                        RangeDecoration::new(range.clone())
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(
                                if editor.active_match == Some(index) {
                                    theme.find_active
                                } else {
                                    theme.find_match
                                }
                                .into(),
                            )
                    })
                    .chain(editor.highlights.iter().map(|(range, _)| {
                        RangeDecoration::new(range.clone())
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(theme.marker_fill().into())
                    }))
                    .chain(
                        editor
                            .active_match
                            .and_then(|index| editor.matches.get(index))
                            .map(|range| {
                                RangeDecoration::new(range.clone())
                                    .with_style(RangeDecorationStyle::Frame)
                                    .with_color(theme.find_active_border.into())
                            }),
                    )
                    .collect();
                let marks = marks
                    .into_iter()
                    .chain((menu_selection && !editor.selection.is_empty()).then(|| {
                        RangeDecoration::new(editor.selection.clone())
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(theme.selection_fill().into())
                    }))
                    .collect();
                ranges.set(marks, cx);
                editor.kit_annotations = Some(key);
            }
        }
    }

    pub(super) fn select_range(&self, range: Range<usize>, cx: &mut Context<Editor>) {
        with_state!(self, |entity| entity
            .update(cx, |state, cx| state.set_selected_range(range, cx)));
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        with_state!(self, |entity| entity.read(cx).focus_handle(cx))
    }

    fn element(&self, editor: &Editor, cx: &App) -> gpui_kit::AnyElement {
        let theme = cx.global::<Theme>();
        let typography = cx.global::<Typography>();
        let family = if editor.ui_font || (editor.placeholder_ui_font && editor.text().is_empty()) {
            typography.ui.clone()
        } else {
            typography.mono.clone()
        };
        let size = if editor.mode == EditorMode::Code {
            typography.mono_size
        } else {
            typography.ui_size
        };
        match self {
            State::Input(entity) if editor.number_range.is_some() => NumberInput::new(entity)
                .with_size(Size::Small)
                .appearance(false)
                .size_full()
                .cursor(crate::ui::action_cursor(editor.editable))
                .font_family(family)
                .text_size(size)
                .into_any_element(),
            State::Input(entity) => Input::new(entity)
                .small()
                .size_full()
                .readonly(!editor.editable)
                .appearance(false)
                .font_family(family)
                .text_size(size)
                .into_any_element(),
            State::Prose(entity) => Textarea::new(entity)
                .with_size(if editor.auto_grow {
                    Size::XSmall
                } else {
                    Size::Medium
                })
                .w_full()
                .h_full()
                .when(editor.auto_grow, |input| input.p_0())
                .readonly(!editor.editable)
                .appearance(false)
                .bordered(false)
                .font_family(family)
                .text_size(size)
                .line_height(size * if editor.auto_grow { 1.7 } else { 1.5 })
                .into_any_element(),
            State::Code { state, .. } => KitEditor::new(state)
                .size_full()
                .readonly(!editor.editable)
                .appearance(false)
                .bordered(false)
                .font_family(family)
                .text_size(size)
                .text_color(theme.label)
                .line_height(typography.line_height)
                .into_any_element(),
        }
    }
}

impl Editor {
    /// Push pending text and selection to the native field now, instead of at the next
    /// frame, so a key that follows a programmatic edit lands at the new caret.
    pub fn flush_to_native(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.kit.take() {
            state.sync(self, window, cx);
            self.kit = Some(state);
        }
    }
    pub(super) fn render_kit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        if self.kit.is_none() {
            if !self.kit_attaching {
                self.kit_attaching = true;
                // Attach outside rendering, in the actual window (including Settings).
                cx.defer_in(window, |this, window, cx| {
                    let focused = this.focus_handle.is_focused(window);
                    let state = State::new(this, window, cx);
                    this.focus_handle = state.focus_handle(cx);
                    this.kit_watches = state.subscribe(cx);
                    this.kit_version = this.version;
                    this.kit_reset = false;
                    this.kit_wrap = this.wrap;
                    this.kit = Some(state);
                    if focused {
                        window.focus(&this.focus_handle, cx);
                    }
                    cx.notify();
                });
            }
            return div()
                .w_full()
                .when(!self.auto_grow, |input| input.h_full())
                .into_any_element();
        }
        let state = self.kit.take().unwrap();
        state.sync(self, window, cx);
        // The outer clip owns the height; Kit's percentage-height input frame fills it.
        // Match GPUI's line-height rounding before multiplying by the wrapped rows.
        let content_height = match &state {
            State::Prose(entity) if self.auto_grow => Some(
                (cx.global::<Typography>().ui_size * 1.7).round()
                    * entity.read(cx).display_map().wrap_row_count().max(1) as f32,
            ),
            _ => None,
        };
        let element = state.element(self, cx);
        self.kit = Some(state);
        let this = cx.entity().downgrade();
        div()
            .id("editor-surface")
            .w_full()
            .when(!self.auto_grow, |input| input.h_full())
            .when_some(content_height, |input, height| input.h(height))
            .overflow_hidden()
            .key_context(self.context)
            .on_action(cx.listener(Self::continue_list))
            .when(self.default_context_menu, |surface| {
                surface.on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|_, event: &gpui_kit::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.dispatch_action(
                            Box::new(OpenContextMenu {
                                editor: cx.entity(),
                                position: event.position,
                            }),
                            cx,
                        );
                    }),
                )
            })
            .when(self.bold, |view| {
                view.font_weight(gpui_kit::FontWeight::SEMIBOLD)
            })
            .child(element)
            .child(
                gpui_kit::canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        this.update(cx, |this, cx| {
                            if let Some(state) = &this.kit {
                                with_state!(state, |entity| {
                                    let native = entity.read(cx);
                                    this.bounds = Some(native.input_bounds());
                                    // Kit prepares wrapping during layout, after the outer
                                    // frame read its row count. Reconcile that frame even when
                                    // the viewport stayed the same size while rows changed.
                                    let resized = content_height.is_some_and(|height| {
                                        let rows = native.display_map().wrap_row_count().max(1);
                                        let measured =
                                            cx.global::<Typography>().ui_size * 1.7 * rows as f32;
                                        height != measured
                                            || this.viewport != native.input_bounds().size
                                    });
                                    this.viewport = native.input_bounds().size;
                                    this.scroll = -native.scroll_offset();
                                    if let Some(height) = native.line_height() {
                                        this.line_height = height;
                                    }
                                    let underline = gpui_kit::UnderlineStyle {
                                        thickness: px(1.0),
                                        color: Some(cx.global::<Theme>().warning.into()),
                                        wavy: true,
                                    };
                                    window.with_content_mask(
                                        Some(gpui_kit::ContentMask {
                                            bounds: native.input_bounds(),
                                        }),
                                        |window| {
                                            if this.mode != EditorMode::Code
                                                && this.menu_selection
                                                && !native.focus_handle(cx).is_focused(window)
                                            {
                                                let selected = native.selected_range();
                                                if let Some(text) = this.text.get(selected.clone())
                                                {
                                                    for (index, character) in text.char_indices() {
                                                        let start = selected.start + index;
                                                        let end = start + character.len_utf8();
                                                        let Some(first) =
                                                            native.range_to_bounds(&(start..start))
                                                        else {
                                                            continue;
                                                        };
                                                        let Some(last) =
                                                            native.range_to_bounds(&(end..end))
                                                        else {
                                                            continue;
                                                        };
                                                        let right = if last.top() > first.top() {
                                                            native.input_bounds().right()
                                                        } else {
                                                            last.left()
                                                        };
                                                        if right > first.left() {
                                                            window.paint_quad(gpui_kit::fill(
                                                                Bounds::new(
                                                                    first.origin,
                                                                    size(
                                                                        right - first.left(),
                                                                        first.size.height,
                                                                    ),
                                                                ),
                                                                cx.global::<Theme>().selection,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                            for range in &this.squiggles {
                                                if let Some(bounds) = native.range_to_bounds(range)
                                                {
                                                    window.paint_underline(
                                                        point(
                                                            bounds.left(),
                                                            bounds.bottom() - px(3.0),
                                                        ),
                                                        bounds.size.width,
                                                        &underline,
                                                    );
                                                }
                                            }
                                        },
                                    );
                                    if resized {
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .ok();
                    },
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}

impl gpui_kit::EventEmitter<InputEvent> for Editor {}

impl gpui_kit::EventEmitter<gpui_kit::component::input::NumberInputEvent> for Editor {}
