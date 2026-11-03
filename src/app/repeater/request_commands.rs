use super::*;

impl Workspace {
    pub fn format_request(&mut self, _: &FormatRequest, _: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let request = self.active_tab().request.clone();
        let applied = request.update(cx, |editor, cx| {
            let raw = editor.text();
            let (head, body) = split_message(raw);
            let content_type = header_value(raw, "content-type");
            let Some(pretty) = format::pretty_body(body, content_type) else {
                return false;
            };
            let formatted = inspect::with_content_length(&format!("{head}\n\n{pretty}"));
            editor.replace_keeping_caret(formatted, cx);
            true
        });
        if !applied {
            self.report_failure("Body is not JSON or XML", cx);
        }
        cx.notify();
    }
    pub fn save_response(&mut self, _: &SaveResponse, _: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let tab = self.active_tab();
        if tab.raw_response.is_empty() {
            self.report_failure("No response to save", cx);
            return;
        }
        let body = split_message(&tab.raw_response).1.to_string();
        // Binary bodies are not kept, so an empty file here would look like a successful save.
        if body.is_empty() && tab.notes.contains("Binary body") {
            self.report_failure(
                "This response is binary and Recon does not keep its bytes, so it cannot be saved",
                cx,
            );
            return;
        }
        let suggested = format!(
            "response.{}",
            match header_value(&tab.raw_response, "content-type") {
                Some(kind) if kind.contains("json") => "json",
                Some(kind) if kind.contains("html") => "html",
                Some(kind) if kind.contains("xml") => "xml",
                Some(kind) if kind.contains("javascript") => "js",
                Some(kind) if kind.contains("css") => "css",
                _ => "txt",
            }
        );
        let home = crate::paths::home_dir();
        let directory = home.unwrap_or_else(std::env::temp_dir);
        let prompt = cx.prompt_for_new_path(&directory, Some(&suggested));
        self.repeater.save_response_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, body) })
                .await;
            this.update(&mut *cx, |this, cx| match written {
                Ok(()) => this.notify_user(
                    rust_i18n::t!(
                        "ui.feedback.file_saved",
                        p0 = (path.file_name().unwrap_or_default().to_string_lossy()).to_string()
                    )
                    .to_string(),
                    cx,
                ),
                Err(error) => this.report_failure(
                    rust_i18n::t!("ui.feedback.file_save_error", error = (error).to_string())
                        .to_string(),
                    cx,
                ),
            })
            .ok();
        }));
    }
    pub fn copy_response_body(
        &mut self,
        _: &CopyResponseBody,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.active_tab();
        if tab.raw_response.is_empty() {
            self.report_failure("No response to copy", cx);
            return;
        }
        let body = split_message(&tab.raw_response).1.to_string();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(body));
        self.notify_user("Copied response body", cx);
    }
    pub fn paste_from_curl(&mut self, _: &PasteFromCurl, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| !text.trim().is_empty())
        else {
            self.report_failure("The clipboard has no curl command", cx);
            return;
        };
        if !text.trim_start().starts_with("curl") {
            self.report_failure("The clipboard does not start with `curl`", cx);
            return;
        }
        match inspect::from_curl(&text) {
            Ok(request) => {
                self.new_tab_with(&request, cx);
                self.notify_user("Opened the curl command as a request", cx);
            }
            Err(error) => self.report_failure(
                rust_i18n::t!("ui.feedback.curl_paste_error", error = (error).to_string())
                    .to_string(),
                cx,
            ),
        }
        cx.notify();
    }
    pub fn copy_as_curl(&mut self, _: &CopyAsCurl, _: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let raw = self.active_tab().request.read(cx).text().to_string();
        let target = self.active_tab().target.clone();
        match inspect::to_curl_with_target(&raw, &target) {
            Ok(command) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(command));
                self.notify_user("Copied as curl", cx);
            }
            Err(error) => self.report_failure(error, cx),
        }
        cx.notify();
    }
    pub(super) fn copy_request_as_curl(&mut self, raw: &str, cx: &mut Context<Self>) {
        match inspect::to_curl(raw) {
            Ok(command) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(command));
                self.notify_user("Copied as curl", cx);
            }
            Err(error) => self.report_failure(
                rust_i18n::t!("ui.feedback.curl_copy_error", error = (error).to_string())
                    .to_string(),
                cx,
            ),
        }
    }
    pub fn url_encode_selection(
        &mut self,
        _: &UrlEncodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, |text| Some(inspect::url_encode(text)));
    }
    pub fn url_decode_selection(
        &mut self,
        _: &UrlDecodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, inspect::url_decode);
    }
    pub fn base64_encode_selection(
        &mut self,
        _: &Base64EncodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, |text| {
            Some(inspect::base64_encode(text.as_bytes()))
        });
    }
    pub fn base64_decode_selection(
        &mut self,
        _: &Base64DecodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, |text| {
            inspect::base64_decode(text).and_then(|bytes| String::from_utf8(bytes).ok())
        });
    }
    fn transform_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        transform: impl Fn(&str) -> Option<String>,
    ) {
        let request = self.active_tab().request_surface();
        let applied = request.update(cx, |editor, cx| {
            let selection = editor.selection();
            if selection.is_empty() {
                return Err("Select some text first");
            }
            let Some(replacement) = transform(editor.selected_text()) else {
                return Err("Could not transform the selected text");
            };
            let start = selection.start;
            let end = start + replacement.len();
            editor.replace_range(selection, &replacement, cx);
            editor.select_range(start..end, cx);
            Ok(())
        });
        if let Err(error) = applied {
            self.report_failure(error, cx);
        }
        let _ = window;
        cx.notify();
    }
    pub(super) fn written_target(&self, tab: &Tab, cx: &App) -> Option<crate::net::Target> {
        parse_request(tab.request.read(cx).text())
            .ok()
            .map(|parsed| crate::net::Target::from_url(&parsed.url))
    }
    pub(super) fn effective_target(&self, tab: &Tab, cx: &App) -> Option<crate::net::Target> {
        if tab.target.is_set() {
            return Some(tab.target.clone());
        }
        self.written_target(tab, cx)
    }
    pub(super) fn target_overridden(&self, tab: &Tab, cx: &App) -> bool {
        tab.target.is_set()
            && !self
                .written_target(tab, cx)
                .is_some_and(|written| written.same_place(&tab.target))
    }
    pub fn edit_target(&mut self, _: &EditTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.effective_target(self.active_tab(), cx) else {
            return;
        };
        let id = self.active_tab().id;
        let field = self.active_tab().target_field.clone();
        field.update(cx, |editor, cx| {
            editor.set_text(shown.address(), cx);
            editor.select_all(&crate::editor::SelectAll, window, cx);
        });
        let focus = field.read(cx).focus_handle.clone();
        let blur = cx.subscribe_in(
            &field,
            window,
            move |this, _, event: &gpui_kit::component::input::InputEvent, window, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Blur) {
                    this.stop_editing_target(id, window, cx);
                }
            },
        );
        let tab = self.active_tab_mut();
        tab.target_editing = true;
        tab.target_blur = Some(blur);
        window.focus(&focus, cx);
        cx.notify();
    }
    pub(super) fn target_error(&self, tab: &Tab, cx: &App) -> Option<String> {
        if !tab.target_editing {
            return None;
        }
        crate::net::parse_target(tab.target_field.read(cx).text()).err()
    }
    pub fn commit_target(&mut self, _: &CommitTarget, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active_tab().target_editing {
            return;
        }
        let typed = self.active_tab().target_field.read(cx).text().to_string();
        let Ok(typed) = crate::net::parse_target(&typed) else {
            return;
        };
        let written = self.written_target(self.active_tab(), cx);
        let tab = self.active_tab_mut();
        tab.target = if written.is_some_and(|written| written.same_place(&typed)) {
            crate::net::Target::default()
        } else {
            typed
        };
        self.schedule_save(cx);
        let id = self.active_tab().id;
        self.stop_editing_target(id, window, cx);
    }
    pub fn cancel_target(&mut self, _: &CancelTarget, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.active_tab().id;
        self.stop_editing_target(id, window, cx);
    }
    fn stop_editing_target(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.repeater.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let tab = &mut self.repeater.tabs[index];
        if !tab.target_editing {
            return;
        }
        tab.target_editing = false;
        tab.target_blur = None;
        let focus = tab.target_field.read(cx).focus_handle.clone();
        if index == self.repeater.active && focus.is_focused(window) {
            self.restore_focus = Some(
                self.active_tab()
                    .request_surface()
                    .read(cx)
                    .focus_handle
                    .clone(),
            );
            self.apply_focus(window, cx);
        }
        cx.notify();
    }
    pub fn clear_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.active_tab_mut();
        tab.target = crate::net::Target::default();
        self.schedule_save(cx);
        let id = self.active_tab().id;
        self.stop_editing_target(id, window, cx);
        cx.notify();
    }
    pub fn toggle_follow_redirects(
        &mut self,
        _: &ToggleFollowRedirects,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.active_tab_mut();
        tab.follow_redirects = !tab.follow_redirects;
        self.refresh_menus(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn add_request_header(
        &mut self,
        _: &AddHeader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool != REPEATER {
            return;
        }
        self.flush_request_part(cx);
        let request = self.active_tab().request.clone();
        let raw = request.read(cx).text().to_string();
        let updated = inspect::add_header(&raw, NEW_HEADER.0, NEW_HEADER.1);
        if updated == raw {
            self.report_failure(
                "The first line is not a request line, so there is nowhere to put a header. Fix it and try again.",
                cx,
            );
            return;
        }
        request.update(cx, |editor, cx| {
            editor.replace_keeping_caret(updated, cx);
        });
        if self.active_tab().request_view == ResponseView::Body {
            self.set_request_view(ResponseView::Headers, window, cx);
        } else {
            self.sync_part_from_request(&request, cx);
        }
        let surface = self.active_tab().request_surface();
        let text = surface.read(cx).text().to_string();
        if let Some(start) = new_header_offset(&text) {
            surface.update(cx, |editor, cx| {
                editor.select_range(start..start + NEW_HEADER.0.len(), cx)
            });
        }
        cx.focus_view(&surface, window);
        cx.notify();
    }
    pub fn change_method(&mut self, _: &ChangeMethod, _: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let request = self.active_tab().request.clone();
        let outcome = request.update(cx, |editor, cx| {
            let raw = editor.text();
            let preserves_body = !split_message(raw).1.trim().is_empty()
                && !header_value(raw, "content-type").is_some_and(|value| {
                    value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
                });
            match inspect::change_method(raw) {
                Ok(changed) => {
                    editor.replace_keeping_caret(changed, cx);
                    Ok(preserves_body)
                }
                Err(reason) => Err(reason),
            }
        });
        match outcome {
            Ok(true) => {
                self.notify_user("Method changed; the non-form body was kept unchanged", cx)
            }
            Ok(false) => {}
            Err(reason) => self.report_failure(reason, cx),
        }
        cx.notify();
    }
    pub fn minify_request(&mut self, _: &MinifyRequest, _: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let request = self.active_tab().request.clone();
        let applied = request.update(cx, |editor, cx| {
            let raw = editor.text();
            let (head, body) = split_message(raw);
            let Some(minified) = format::minify_json(body) else {
                return false;
            };
            let compact = inspect::with_content_length(&format!("{head}\n\n{minified}"));
            editor.replace_keeping_caret(compact, cx);
            true
        });
        if !applied {
            self.report_failure("Body is not JSON", cx);
        }
        cx.notify();
    }
    pub fn html_encode_selection(
        &mut self,
        _: &HtmlEncodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, |text| Some(inspect::html_encode(text)));
    }
    pub fn html_decode_selection(
        &mut self,
        _: &HtmlDecodeSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selection(window, cx, |text| Some(inspect::html_decode(text)));
    }
}
const NEW_HEADER: (&str, &str) = ("Name", "value");
fn new_header_offset(text: &str) -> Option<usize> {
    let head_end = text
        .find("\n\n")
        .or_else(|| text.find("\r\n\r\n"))
        .unwrap_or(text.len());
    let line = format!("\n{}: {}", NEW_HEADER.0, NEW_HEADER.1);
    text[..head_end].rfind(&line).map(|at| at + 1)
}
