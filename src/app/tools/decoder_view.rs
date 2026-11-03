use super::{MenuTarget, PANE_PAD, Tool, Workspace};
use crate::editor::Editor;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Named};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{Context, Entity, SharedString, div, prelude::*, px};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Transform {
    UrlEncode,
    UrlDecode,
    Base64Encode,
    Base64Decode,
    HtmlEncode,
    HtmlDecode,
    HexEncode,
    HexDecode,
}
impl Transform {
    const ALL: [Self; 8] = [
        Self::UrlEncode,
        Self::UrlDecode,
        Self::Base64Encode,
        Self::Base64Decode,
        Self::HtmlEncode,
        Self::HtmlDecode,
        Self::HexEncode,
        Self::HexDecode,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::UrlEncode => "URL encode",
            Self::UrlDecode => "URL decode",
            Self::Base64Encode => "Base64 encode",
            Self::Base64Decode => "Base64 decode",
            Self::HtmlEncode => "HTML encode",
            Self::HtmlDecode => "HTML decode",
            Self::HexEncode => "Hex encode",
            Self::HexDecode => "Hex decode",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::UrlEncode | Self::UrlDecode => "Escape text for a URL or form.",
            Self::Base64Encode | Self::Base64Decode => "Convert text to or from Base64.",
            Self::HtmlEncode | Self::HtmlDecode => "Escape text for HTML.",
            Self::HexEncode | Self::HexDecode => "Convert text to or from hexadecimal.",
        }
    }
    fn slug(self) -> &'static str {
        match self {
            Self::UrlEncode => "url-encode",
            Self::UrlDecode => "url-decode",
            Self::Base64Encode => "base64-encode",
            Self::Base64Decode => "base64-decode",
            Self::HtmlEncode => "html-encode",
            Self::HtmlDecode => "html-decode",
            Self::HexEncode => "hex-encode",
            Self::HexDecode => "hex-decode",
        }
    }
    fn apply(self, input: &str) -> Result<String, String> {
        match self {
            Self::UrlEncode => Ok(crate::inspect::url_encode(input)),
            Self::UrlDecode => {
                crate::inspect::url_decode(input).ok_or_else(|| "not valid percent-encoding".into())
            }
            Self::Base64Encode => Ok(crate::inspect::base64_encode(input.as_bytes())),
            Self::Base64Decode => {
                let bytes = crate::inspect::base64_decode(input)
                    .ok_or_else(|| "not valid Base64".to_string())?;
                String::from_utf8(bytes).map_err(|_| "decoded to bytes that are not UTF-8".into())
            }
            Self::HtmlEncode => Ok(crate::inspect::html_encode(input)),
            Self::HtmlDecode => Ok(crate::inspect::html_decode(input)),
            Self::HexEncode => Ok(crate::codec::hex_encode(input.as_bytes())),
            Self::HexDecode => hex_decode(input),
        }
    }
}
fn hex_decode(input: &str) -> Result<String, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if !cleaned.len().is_multiple_of(2) {
        return Err("hex needs an even number of digits".into());
    }
    let mut bytes = Vec::with_capacity(cleaned.len() / 2);
    let raw = cleaned.as_bytes();
    for pair in raw.chunks(2) {
        let hi = (pair[0] as char).to_digit(16);
        let lo = (pair[1] as char).to_digit(16);
        match (hi, lo) {
            (Some(hi), Some(lo)) => bytes.push((hi * 16 + lo) as u8),
            _ => return Err("not valid hex".into()),
        }
    }
    String::from_utf8(bytes).map_err(|_| "decoded to bytes that are not UTF-8".into())
}

/// Pipe `input` through every step in order. Stops at the first step that fails and reports
/// it by position, keeping the text the steps before it produced.
fn run_chain(input: &str, steps: &[Transform]) -> (String, Option<(usize, String)>) {
    let mut text = input.to_string();
    for (at, step) in steps.iter().enumerate() {
        match step.apply(&text) {
            Ok(next) => text = next,
            Err(reason) => return (text, Some((at, reason))),
        }
    }
    (text, None)
}
pub(crate) struct Decoder {
    pub(super) input: Entity<Editor>,
    pub(super) output: Entity<Editor>,
    error: Option<SharedString>,
    /// The transforms applied in order; editing the input re-runs them.
    pub(super) steps: Vec<Transform>,
    last_input: String,
    _input_watch: gpui_kit::Subscription,
    split: Entity<gpui_kit::component::ResizableState>,
    _split_watch: gpui_kit::Subscription,
}
impl Decoder {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| {
            Editor::new("", cx)
                .context_menu(false)
                .placeholder("Paste text, then apply a transform.")
        });
        let split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let split_watch = Workspace::remember_split(
            &split,
            0,
            160.0,
            |window| &mut window.decoder_input_width,
            cx,
        );
        let input_watch = cx.observe(&input, |this: &mut Workspace, input, cx| {
            let text = input.read(cx).text().to_string();
            if text != this.decoder.last_input {
                this.decoder.last_input = text;
                if !this.decoder.steps.is_empty() {
                    this.run_decoder_chain(cx);
                }
            }
        });
        Self {
            input,
            output: cx.new(|cx| {
                Editor::read_only("", cx)
                    .context_menu(false)
                    .placeholder("The result of the steps appears here.")
            }),
            error: None,
            steps: Vec::new(),
            last_input: String::new(),
            _input_watch: input_watch,
            split,
            _split_watch: split_watch,
        }
    }
}
impl Workspace {
    /// Load a message pane's selection (or the whole text when nothing is selected) into the
    /// Decoder input, without leaving the current tool.
    pub(super) fn send_to_decoder(&mut self, target: MenuTarget, cx: &mut Context<Self>) {
        let Some(editor) = self.menu_editor(target) else {
            return;
        };
        let text = {
            let editor = editor.read(cx);
            let selection = editor.selection();
            if selection.is_empty() {
                editor.text().to_string()
            } else {
                editor.text()[selection].to_string()
            }
        };
        self.load_into_decoder(text, cx);
    }
    pub(super) fn load_into_decoder(&mut self, text: String, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        self.decoder.last_input = text.clone();
        self.decoder
            .input
            .update(cx, |editor, cx| editor.set_text(text, cx));
        self.decoder
            .output
            .update(cx, |editor, cx| editor.set_text("", cx));
        self.decoder.error = None;
        if !self.decoder.steps.is_empty() {
            self.run_decoder_chain(cx);
        }
        self.delivered(Tool::Decoder, "Sent to Decoder", cx);
    }
    fn run_transform(&mut self, transform: Transform, cx: &mut Context<Self>) {
        self.decoder.steps.push(transform);
        self.run_decoder_chain(cx);
    }
    pub(super) fn run_decoder_chain(&mut self, cx: &mut Context<Self>) {
        let input = self.decoder.input.read(cx).text().to_string();
        let (output, failure) = run_chain(&input, &self.decoder.steps);
        self.decoder.error = failure.map(|(at, reason)| {
            rust_i18n::t!(
                "ui.decoder.step_failed",
                step = (at + 1).to_string(),
                name = crate::i18n::text(self.decoder.steps[at].label()),
                reason = crate::i18n::text(&reason)
            )
            .to_string()
            .into()
        });
        let output = if self.decoder.error.is_none() {
            output
        } else {
            String::new()
        };
        self.decoder
            .output
            .update(cx, |editor, cx| editor.set_text(output, cx));
        cx.notify();
    }
    fn remove_decoder_step(&mut self, at: usize, cx: &mut Context<Self>) {
        if at < self.decoder.steps.len() {
            self.decoder.steps.remove(at);
            self.run_decoder_chain(cx);
        }
    }
    fn clear_decoder_steps(&mut self, cx: &mut Context<Self>) {
        self.decoder.steps.clear();
        self.decoder.error = None;
        self.decoder
            .output
            .update(cx, |editor, cx| editor.set_text("", cx));
        cx.notify();
    }
    fn copy_decoder_output(&mut self, cx: &mut Context<Self>) {
        let output = self.decoder.output.read(cx).text().to_string();
        if self.decoder.error.is_some() || output.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(output));
        self.notify_user("Copied output", cx);
    }
    fn fold_decoder_output(&mut self, cx: &mut Context<Self>) {
        if self.decoder.error.is_some() || self.decoder.output.read(cx).text().is_empty() {
            return;
        }
        let output = self.decoder.output.read(cx).text().to_string();
        self.decoder
            .input
            .update(cx, |editor, cx| editor.set_text(output, cx));
        self.decoder
            .output
            .update(cx, |editor, cx| editor.set_text("", cx));
        self.decoder.error = None;
        self.decoder.steps.clear();
        cx.notify();
    }
    fn render_decoder_steps(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        // With no steps there is nothing to show: the input's placeholder already says what to do.
        if self.decoder.steps.is_empty() {
            return div();
        }
        let mut row = div()
            .debug_selector(|| "decoder-steps".into())
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(ui::space().xs)
            .px(px(PANE_PAD))
            .pt(px(PANE_PAD))
            .text_size(typography.small)
            .text_color(theme.secondary)
            .child(crate::i18n::text("Steps"));
        for (at, step) in self.decoder.steps.iter().enumerate() {
            if at > 0 {
                row = row.child("›");
            }
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().xxs)
                    .px(ui::space().xs)
                    .rounded(theme.radius_micro)
                    .bg(theme.control_hover)
                    .text_color(theme.label)
                    .child(crate::i18n::text(step.label()))
                    .child(
                        ui::micro_button(
                            SharedString::from(format!("decoder-step-remove-{at}")),
                            super::Icon::Close,
                            theme,
                        )
                        .named("Remove step", None)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.remove_decoder_step(at, cx)),
                        ),
                    ),
            );
        }
        row.child(
            ui::link_button("decoder-steps-clear", "Clear steps", theme, typography, cx)
                .on_click(cx.listener(|this, _, _, cx| this.clear_decoder_steps(cx))),
        )
    }
    pub(super) fn render_decoder(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let pane = |title: &'static str,
                    side: super::Pane,
                    editor: Entity<Editor>,
                    actions: Vec<gpui_kit::AnyElement>,
                    theme: &Theme,
                    cx: &mut Context<Self>| {
            ui::work_panel(theme)
                .size_full()
                .min_h_0()
                .min_w_0()
                .child(
                    super::tables::titled(title, theme)
                        .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
                        .children(actions),
                )
                .child(
                    div()
                        .id(super::TextField::Decoder(side).selector())
                        .test_support()
                        .debug_selector(move || super::TextField::Decoder(side).selector().into())
                        .flex_1()
                        .min_h_0()
                        .child(editor)
                        .on_mouse_down(
                            gpui_kit::MouseButton::Right,
                            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.open_context_menu(
                                    event.position,
                                    super::MenuTarget::Text(super::TextField::Decoder(side)),
                                    cx,
                                );
                            }),
                        ),
                )
        };
        let has_output =
            self.decoder.error.is_none() && !self.decoder.output.read(cx).text().is_empty();
        let mut buttons = ui::action_bar(&theme)
            .debug_selector(|| "decoder-actions".into())
            .gap(ui::space().xs);
        for transform in Transform::ALL {
            buttons = buttons.child(
                ButtonStyle::Ghost
                    .button(
                        SharedString::from(format!("decoder-{}", transform.slug())),
                        transform.label(),
                        None,
                        true,
                        cx,
                    )
                    .hinted(transform.description(), None)
                    .debug_selector(move || format!("decoder-{}", transform.slug()))
                    .on_click(cx.listener(move |this, _, _, cx| this.run_transform(transform, cx))),
            );
        }
        // What acts on the result sits on the Output card it acts on; the top bar keeps the
        // transforms, so it stays one row at ordinary window widths.
        let output_actions = vec![
            ButtonStyle::Ghost
                .small_button("decoder-fold", "Output → input", None, has_output, cx)
                .on_click(cx.listener(|this, _, _, cx| this.fold_decoder_output(cx)))
                .into_any_element(),
            ButtonStyle::Ghost
                .small_button(
                    "decoder-copy",
                    "Copy output",
                    Some(super::Icon::Copy),
                    has_output,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.copy_decoder_output(cx)))
                .into_any_element(),
        ];
        buttons = buttons.child(ui::toolbar_spacer());
        let input_width = self
            .decoder
            .split
            .read(cx)
            .sizes()
            .first()
            .copied()
            .map(f32::from)
            .filter(|width| *width > 0.0)
            .or(self.settings.window.decoder_input_width);
        self.hoist_top_bar(buttons);
        ui::page()
            .debug_selector(|| "decoder".into())
            .child(self.render_decoder_steps(&theme, typography, cx))
            .child(
                div().flex_1().min_h_0().p(px(PANE_PAD)).child(
                    gpui_kit::component::h_resizable("decoder-split")
                        .with_state(&self.decoder.split)
                        .with_handle_appearance(ui::message_split_handle(&theme))
                        .child({
                            // Half a page inset on each side keeps the cards one inset apart.
                            let first = gpui_kit::component::resizable_panel()
                                .size_range(px(160.0)..px(4000.0))
                                .pr(px(PANE_PAD / 2.0))
                                .child(pane(
                                    "Input",
                                    super::Pane::Request,
                                    self.decoder.input.clone(),
                                    Vec::new(),
                                    &theme,
                                    cx,
                                ));
                            match input_width {
                                Some(width) => first.size(px(width)),
                                None => first,
                            }
                        })
                        .child(
                            gpui_kit::component::resizable_panel()
                                .size_range(px(160.0)..px(4000.0))
                                .pl(px(PANE_PAD / 2.0))
                                .child(pane(
                                    "Output",
                                    super::Pane::Response,
                                    self.decoder.output.clone(),
                                    output_actions,
                                    &theme,
                                    cx,
                                )),
                        ),
                ),
            )
            .children(self.decoder.error.clone().map(|error| {
                div()
                    .flex_none()
                    .px(px(PANE_PAD))
                    .pb(px(PANE_PAD))
                    .text_size(typography.small)
                    .text_color(theme.danger)
                    .child(crate::i18n::text(error))
            }))
            .into_any_element()
    }
}
