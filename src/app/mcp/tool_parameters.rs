use super::*;
use crate::local_tool::{Parameter, ParameterType};
use crate::ui::{self, ButtonStyle, ControlSize, Hint as _};
use gpui_kit::{IntoElement, div, prelude::*};

struct ParameterRow {
    id: usize,
    name: Entity<Editor>,
    description: Entity<Editor>,
    kind: ParameterType,
    required: bool,
    values: [ValueRow; 2],
    _watches: Vec<Subscription>,
}
struct ValueRow {
    editor: Entity<Editor>,
    included: bool,
}
#[derive(Default)]
pub(super) struct ParameterForms {
    rows: Vec<ParameterRow>,
    next_id: usize,
    pub(super) advanced: bool,
    pub(super) defaults_advanced: bool,
    pub(super) arguments_advanced: bool,
}
impl ParameterRow {
    fn new(
        id: usize,
        parameter: Parameter,
        values: [Option<String>; 2],
        cx: &mut Context<Workspace>,
    ) -> Self {
        let name = cx.new(|cx| Editor::single_line(cx).value(parameter.name, cx));
        let description = cx.new(|cx| {
            Editor::single_line(cx)
                .ui_font(true)
                .value(parameter.description, cx)
        });
        let mut watches = [&name, &description]
            .map(|field| cx.observe(field, |this, _, cx| this.sync_parameter_schema(cx)))
            .into_iter()
            .collect::<Vec<_>>();
        let [defaults, arguments] = values;
        let values = [(false, defaults), (true, arguments)].map(|(test, value)| {
            let included = value.is_some();
            let editor = cx.new(|cx| {
                let mut editor = Editor::single_line(cx);
                let value = value.filter(|value| !value.is_empty()).unwrap_or_else(|| {
                    if parameter.kind == ParameterType::Boolean {
                        "false".into()
                    } else {
                        String::new()
                    }
                });
                editor.set_text(value, cx);
                editor
            });
            watches.push(cx.observe(&editor, move |this, _, cx| {
                this.sync_parameter_values(test, cx)
            }));
            ValueRow { editor, included }
        });
        Self {
            id,
            name,
            description,
            kind: parameter.kind,
            required: parameter.required,
            values,
            _watches: watches,
        }
    }
}
impl ParameterForms {
    pub(super) fn advanced() -> Self {
        Self {
            advanced: true,
            defaults_advanced: true,
            arguments_advanced: true,
            ..Default::default()
        }
    }
}

impl Workspace {
    pub(super) fn rebuild_parameter_forms(&mut self, cx: &mut Context<Self>) -> bool {
        let parameters: Vec<Parameter> =
            match serde_json::from_str(self.mcp.tools_ui.parameters.read(cx).text()) {
                Ok(parameters) => parameters,
                Err(error) => {
                    self.mcp.tools_ui.error = Some(
                        rust_i18n::t!("ui.feedback.parameter_error", error = (error).to_string())
                            .to_string(),
                    );
                    cx.notify();
                    return false;
                }
            };
        let defaults: std::collections::BTreeMap<String, String> =
            match serde_json::from_str(self.mcp.tools_ui.defaults.read(cx).text()) {
                Ok(defaults) => defaults,
                Err(error) => {
                    self.mcp.tools_ui.error = Some(
                        rust_i18n::t!(
                            "ui.feedback.project_parameter_error",
                            error = (error).to_string()
                        )
                        .to_string(),
                    );
                    cx.notify();
                    return false;
                }
            };
        let arguments: serde_json::Map<String, serde_json::Value> =
            match serde_json::from_str(self.mcp.tools_ui.test_arguments.read(cx).text()) {
                Ok(arguments) => arguments,
                Err(error) => {
                    self.mcp.tools_ui.error = Some(
                        rust_i18n::t!(
                            "ui.feedback.test_parameter_error",
                            error = (error).to_string()
                        )
                        .to_string(),
                    );
                    cx.notify();
                    return false;
                }
            };
        // Keep unknown fields in advanced mode rather than silently dropping data.
        let unknown_defaults = defaults.iter().any(|(name, value)| {
            parameters
                .iter()
                .find(|p| &p.name == name)
                .is_none_or(|p| match p.kind {
                    ParameterType::String => false,
                    ParameterType::Boolean => value != "true" && value != "false",
                    ParameterType::Integer => serde_json::from_str::<serde_json::Value>(value)
                        .map_or(true, |value| !(value.is_i64() || value.is_u64())),
                })
        });
        let unknown_arguments = arguments.iter().any(|(name, value)| {
            parameters
                .iter()
                .find(|p| &p.name == name)
                .is_none_or(|p| match p.kind {
                    ParameterType::String => !value.is_string(),
                    ParameterType::Boolean => !value.is_boolean(),
                    ParameterType::Integer => !(value.is_i64() || value.is_u64()),
                })
        });
        let mut forms = ParameterForms {
            defaults_advanced: unknown_defaults,
            arguments_advanced: unknown_arguments,
            ..Default::default()
        };
        for (id, parameter) in parameters.into_iter().enumerate() {
            let values = [
                defaults.get(&parameter.name).cloned(),
                arguments.get(&parameter.name).map(|value| {
                    value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.to_string())
                }),
            ];
            forms
                .rows
                .push(ParameterRow::new(id, parameter, values, cx));
        }
        forms.next_id = forms.rows.len();
        self.mcp.tools_ui.forms = forms;
        true
    }
    fn sync_parameter_schema(&mut self, cx: &mut Context<Self>) {
        if self.mcp.tools_ui.forms.advanced {
            return;
        }
        let parameters: Vec<Parameter> = self
            .mcp
            .tools_ui
            .forms
            .rows
            .iter()
            .map(|row| Parameter {
                name: row.name.read(cx).text().into(),
                description: row.description.read(cx).text().into(),
                kind: row.kind,
                required: row.required,
            })
            .collect();
        self.sync_parameter_values(false, cx);
        self.sync_parameter_values(true, cx);
        let text = serde_json::to_string_pretty(&parameters).unwrap_or_default();
        self.mcp
            .tools_ui
            .parameters
            .update(cx, |editor, cx| editor.set_text(text, cx));
        cx.notify();
    }
    fn sync_parameter_values(&mut self, test: bool, cx: &mut Context<Self>) {
        let forms = &self.mcp.tools_ui.forms;
        if if test {
            forms.arguments_advanced
        } else {
            forms.defaults_advanced
        } {
            return;
        }
        let mut object = serde_json::Map::new();
        for row in &forms.rows {
            let value = &row.values[usize::from(test)];
            if !value.included {
                continue;
            }
            let text = value.editor.read(cx).text().to_string();
            let value = if test && row.kind != ParameterType::String {
                serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
            } else {
                serde_json::Value::String(text)
            };
            object.insert(row.name.read(cx).text().to_owned(), value);
        }
        let text = serde_json::to_string_pretty(&object).unwrap_or_default();
        let editor = if test {
            &self.mcp.tools_ui.test_arguments
        } else {
            &self.mcp.tools_ui.defaults
        };
        editor.update(cx, |editor, cx| editor.set_text(text, cx));
        cx.notify();
    }
    pub(super) fn render_parameter_schema(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let forms = &self.mcp.tools_ui.forms;
        let mut body = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("Parameters")),
                    )
                    .child(
                        ui::toggle(
                            "tool-schema-json",
                            "JSON",
                            None,
                            forms.advanced,
                            ControlSize::Medium,
                            &theme,
                            typography,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.mcp.tools_ui.forms.advanced {
                                if this.rebuild_parameter_forms(cx) {
                                    this.mcp.tools_ui.forms.advanced = false;
                                }
                            } else {
                                this.mcp.tools_ui.forms.advanced = true;
                            }
                            cx.notify();
                        })),
                    ),
            );
        if forms.advanced {
            return body
                .child(
                    ui::editor_field(&self.mcp.tools_ui.parameters, window, &theme, cx)
                        .h(gpui_kit::rems(6.0)),
                )
                .into_any_element();
        }
        for row in &forms.rows {
            let id = row.id;
            let name = &row.name;
            let description = &row.description;
            let mut types = ui::segmented_track(&theme);
            for (kind, label, index) in [
                (ParameterType::String, "Text", 0),
                (ParameterType::Integer, "Integer", 1),
                (ParameterType::Boolean, "Boolean", 2),
            ] {
                types = types.child(
                    ui::segment(
                        (SharedString::from(format!("parameter-type-{id}")), index),
                        label,
                        row.kind == kind,
                        &theme,
                        typography,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(row) = this
                            .mcp
                            .tools_ui
                            .forms
                            .rows
                            .iter_mut()
                            .find(|row| row.id == id)
                        {
                            row.kind = kind;
                        }
                        this.sync_parameter_schema(cx);
                    })),
                );
            }
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    // The same gap between fields as the rest of the tool form.
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("Name · description")),
                    )
                    .child(
                        ui::editor_field(name, window, &theme, cx)
                            .debug_selector(move || format!("parameter-name-{id}")),
                    )
                    .child(
                        ui::editor_field(description, window, &theme, cx)
                            .debug_selector(move || format!("parameter-description-{id}")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(ui::space().sm)
                            .child(types)
                            .child(ui::labelled_switch(
                                SharedString::from(format!("parameter-required-{id}")),
                                crate::i18n::text("Required"),
                                row.required,
                                true,
                                &theme,
                                typography,
                                cx.listener(move |this, wanted: &bool, _, cx| {
                                    if let Some(row) = this
                                        .mcp
                                        .tools_ui
                                        .forms
                                        .rows
                                        .iter_mut()
                                        .find(|row| row.id == id)
                                    {
                                        row.required = *wanted;
                                    }
                                    this.sync_parameter_schema(cx);
                                }),
                            ))
                            .child(
                                ButtonStyle::Danger
                                    .button(
                                        SharedString::from(format!("parameter-remove-{id}")),
                                        "Remove",
                                        None,
                                        true,
                                        cx,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mcp.tools_ui.forms.rows.retain(|row| row.id != id);
                                        this.sync_parameter_schema(cx);
                                    })),
                            ),
                    ),
            );
        }
        body.child(
            ButtonStyle::Bordered
                .button(
                    "tool-parameter-add",
                    "Add parameter",
                    Some(Icon::Plus),
                    true,
                    cx,
                )
                .flex_none()
                .self_start()
                .on_click(cx.listener(|this, _, _, cx| {
                    let id = this.mcp.tools_ui.forms.next_id;
                    let row = ParameterRow::new(
                        id,
                        Parameter {
                            name: String::new(),
                            description: String::new(),
                            kind: ParameterType::String,
                            required: false,
                        },
                        [None, None],
                        cx,
                    );
                    this.mcp.tools_ui.forms.rows.push(row);
                    this.mcp.tools_ui.forms.next_id += 1;
                    this.sync_parameter_schema(cx);
                })),
        )
        .into_any_element()
    }
    pub(super) fn render_parameter_values(
        &self,
        test: bool,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let forms = &self.mcp.tools_ui.forms;
        let advanced = if test {
            forms.arguments_advanced
        } else {
            forms.defaults_advanced
        };
        let editor = if test {
            &self.mcp.tools_ui.test_arguments
        } else {
            &self.mcp.tools_ui.defaults
        };
        let prefix = if test { "argument" } else { "default" };
        let mut body = div().flex_none().flex().flex_col().gap(ui::space().sm)
            .child(div().flex().items_center().gap(ui::space().sm).child(div().flex_1().text_color(theme.secondary).child(crate::i18n::text(if test { "Test arguments" } else { "Defaults for this project" })))
                .child(ui::toggle(SharedString::from(format!("tool-{prefix}-json")), "JSON", None, advanced, ControlSize::Medium, &theme, typography, cx).on_click(cx.listener(move |this, _, _, cx| {
                    let advanced = if test { this.mcp.tools_ui.forms.arguments_advanced } else { this.mcp.tools_ui.forms.defaults_advanced };
                    if advanced {
                        if !this.rebuild_parameter_forms(cx) { return; }
                        if if test { this.mcp.tools_ui.forms.arguments_advanced } else { this.mcp.tools_ui.forms.defaults_advanced } {
                            this.mcp.tools_ui.error = Some("Invalid or unknown parameters: correct the JSON before switching to the form".into()); cx.notify(); return;
                        }
                    } else if test { this.mcp.tools_ui.forms.arguments_advanced = true; } else { this.mcp.tools_ui.forms.defaults_advanced = true; }
                    cx.notify();
                }))));
        if advanced {
            return body
                .child(ui::editor_field(editor, window, &theme, cx).h(gpui_kit::rems(4.0)))
                .into_any_element();
        }
        if forms.rows.is_empty() {
            return body
                .child(
                    div()
                        .text_color(theme.tertiary)
                        .child(crate::i18n::text("No parameters defined")),
                )
                .into_any_element();
        }
        for row in &forms.rows {
            let name = row.name.read(cx).text().to_owned();
            let value = &row.values[usize::from(test)];
            let label = format!(
                "{}{} · {}",
                name,
                if row.required { " *" } else { "" },
                crate::i18n::text(match row.kind {
                    ParameterType::String => "text",
                    ParameterType::Integer => "integer",
                    ParameterType::Boolean => "boolean",
                })
            );
            let included = value.included;
            let id = row.id;
            let mut field = div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(ui::space().xs)
                // Including an argument is a checkbox, not a switch: a switch beside a text
                // parameter reads as its value.
                .child(
                    gpui_kit::component::checkbox::Checkbox::new(SharedString::from(format!(
                        "tool-{prefix}-include-{name}"
                    )))
                    .debug_selector({
                        let selector = format!("tool-{prefix}-include-{name}");
                        move || selector.clone()
                    })
                    .label(label)
                    .checked(included)
                    .h(gpui_kit::px(ControlSize::Medium.height()))
                    .cursor(ui::action_cursor(true))
                    .on_click(cx.listener(move |this, wanted: &bool, _, cx| {
                        if let Some(row) = this
                            .mcp
                            .tools_ui
                            .forms
                            .rows
                            .iter_mut()
                            .find(|row| row.id == id)
                        {
                            row.values[usize::from(test)].included = *wanted;
                        }
                        this.sync_parameter_values(test, cx);
                    }))
                    .hint(ui::Tooltip::owned(
                        row.description.read(cx).text().to_owned().into(),
                    )),
                );
            if included {
                if row.kind == ParameterType::Boolean {
                    let editor = value.editor.clone();
                    let value = editor.read(cx).text() == "true";
                    field = field.child(ui::labelled_switch(
                        SharedString::from(format!("tool-{prefix}-value-{name}")),
                        crate::i18n::text("Value"),
                        value,
                        true,
                        &theme,
                        typography,
                        cx.listener(move |this, wanted: &bool, _, cx| {
                            editor.update(cx, |editor, cx| editor.set_text(wanted.to_string(), cx));
                            this.sync_parameter_values(test, cx);
                        }),
                    ));
                } else {
                    field = field.child(
                        ui::editor_field(&value.editor, window, &theme, cx)
                            .debug_selector(move || format!("tool-{prefix}-value-{name}")),
                    );
                }
            }
            body = body.child(field);
        }
        body.into_any_element()
    }
}
