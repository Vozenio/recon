//! Snapshot setup for the repeater steps.
use super::*;

/// Prepares `step` when it belongs here; returns whether it did.
pub(super) fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) -> bool {
    match step {
        "repeater-workbench" | "repeater-inspector" | "repeater-profiles" => {
            this.select_tool(REPEATER, cx);
            this.seed_repeater_workbench_snapshot(step, cx);
        }
        "repeater-stale" => {
            this.new_tab_with("GET /saved-request HTTP/1.1\nHost: api.example.com\n\n", cx);
            super::prepare(this, "repeater", cx);
            let tab = this.active_tab_mut();
            let request = tab.request.read(cx).text().to_string();
            tab.raw_response =
                "HTTP/1.1 200 OK\nContent-Type: application/json\n\n{\"saved\":true}".into();
            tab.response.update(cx, |editor, cx| {
                editor.set_text(tab.view.render(&tab.raw_response), cx)
            });
            tab.history = vec![Exchange {
                target: None,
                request,
                response: tab.raw_response.clone(),
                status: Some(200),
                meta: String::new(),
                notes: String::new(),
                context: None,
            }];
            tab.cursor = 0;
            tab.request.update(cx, |editor, cx| {
                editor.set_text("GET /changed-draft HTTP/1.1\nHost: api.example.com\n\n", cx);
            });
        }
        "repeater-blank" => {
            this.new_tab_with(BLANK_REQUEST, cx);
            this.select_tool(REPEATER, cx);
        }
        "repeater-response" => {
            super::prepare(this, "repeater", cx);
            let tab = this.active_tab_mut();
            let request = tab.request.read(cx).text().to_string();
            tab.raw_response = "HTTP/2 200 OK\nContent-Type: application/json\nAccess-Control-Allow-Origin: https://httpbin.org\nAccess-Control-Allow-Credentials: true\nX-Content-Type-Options: nosniff\nCache-Control: no-store\n\n{\n  \"success\": true,\n  \"method\": \"POST\",\n  \"headers\": {\n    \"Accept\": \"application/json, text/plain, */*\",\n    \"Content-Type\": \"application/json\",\n    \"Host\": \"httpbin.org\"\n  },\n  \"cost_ms\": 327.993,\n  \"url\": \"https://httpbin.org/post\",\n  \"data\": { \"url\": \"https://httpbin.org/status/200\" }\n}".into();
            tab.status = Some(200);
            tab.meta = "709 B · 1.00 s".into();
            tab.response.update(cx, |editor, cx| {
                editor.set_text(tab.view.render(&tab.raw_response), cx)
            });
            tab.history = vec![Exchange {
                target: None,
                request,
                response: tab.raw_response.clone(),
                status: tab.status,
                meta: tab.meta.to_string(),
                notes: String::new(),
                context: None,
            }];
            tab.cursor = 0;
        }
        "repeater-response-tabs" => {
            super::prepare(this, "repeater-response", cx);
            this.set_layout(Layout::Tabs, cx);
            this.repeater.message = super::message_area::MessageState {
                side: Pane::Response,
                drawn: Layout::Tabs,
            };
        }
        "repeater-find" => {
            this.new_tab_with("POST /test HTTP/1.1\r\nHost: example.test\r\nContent-Type: application/json\r\n\r\n{\"one\":\"samplevalue\",\"two\":\"samplevalue\",\"number\":12345}", cx);
            this.set_layout(Layout::Columns, cx);
            this.select_tool(REPEATER, cx);
        }
        "repeater" | "repeater-menu" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(REPEATER, cx);
            if step == "repeater-menu" {
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(370.0), gpui_kit::px(250.0)),
                    MenuTarget::Pane(Pane::Request),
                    cx,
                );
            }
        }
        "repeater-rows" => {
            this.set_layout(Layout::Rows, cx);
            this.select_tool(REPEATER, cx);
        }
        "repeater-tabs" => {
            this.set_layout(Layout::Tabs, cx);
            this.select_tool(REPEATER, cx);
        }
        "repeater-tab-strip" | "repeater-tab-rename" | "repeater-all-tabs" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(REPEATER, cx);
            while this.repeater.tabs.len() < 14 {
                this.new_tab_with("", cx);
            }
            for tab in &mut this.repeater.tabs {
                tab.name = None;
                tab.colour = None;
                tab.finished_unseen = false;
            }
            this.repeater.active = 4;
            if step == "repeater-all-tabs" {
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(1400.0), gpui_kit::px(52.0)),
                    MenuTarget::AllTabs,
                    cx,
                );
            }
        }
        "repeater-tab-colours" | "repeater-tab-colours-menu" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(REPEATER, cx);
            while this.repeater.tabs.len() < TabColour::ALL.len() {
                this.new_tab_with("", cx);
            }
            this.repeater.tabs.truncate(TabColour::ALL.len());
            for ((tab, (colour, _)), name) in
                this.repeater.tabs.iter_mut().zip(TabColour::ALL).zip([
                    "Login",
                    "Members",
                    "Invitations",
                    "Organization",
                    "Activity",
                    "Session",
                    "Role check",
                    "Health",
                ])
            {
                tab.name = Some(name.into());
                tab.colour = Some(colour);
                tab.finished_unseen = false;
            }
            this.repeater.tabs[2].finished_unseen = true;
            this.repeater.active = 0;
            if step == "repeater-tab-colours-menu" {
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(250.0), gpui_kit::px(60.0)),
                    MenuTarget::Tab(0),
                    cx,
                );
            }
        }
        _ => return false,
    }
    true
}
