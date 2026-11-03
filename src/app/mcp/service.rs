use super::listener::port_failure;
use super::*;

impl Workspace {
    pub fn set_mcp_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if self.settings.mcp.port == port {
            return;
        }
        self.settings.mcp.port = port;
        self.apply_mcp(cx);
        self.schedule_save(cx);
    }
    pub fn sync_mcp_port_field(&self, cx: &mut Context<Self>) {
        let port = self.settings.mcp.port.to_string();
        self.settings_form
            .mcp_port_field
            .update(cx, |field, cx| field.set_text(port, cx));
    }
    pub fn commit_mcp_port_field(
        &mut self,
        _: &CommitMcpPort,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = self
            .settings_form
            .mcp_port_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        if let Ok(port) = typed.parse::<u16>()
            && port >= 1024
        {
            self.set_mcp_port(port, cx);
        }
        self.sync_mcp_port_field(cx);
    }
    pub fn apply_mcp(&mut self, cx: &mut Context<Self>) {
        self.mcp.server = None;
        self.mcp.task = None;
        self.clear_approvals(cx);
        self.mcp.error = None;
        self.mcp.port_taken = false;
        if !self.settings.mcp.enabled {
            self.mcp.activity.clear();
            cx.notify();
            return;
        }
        if self.settings.mcp.token.is_empty() {
            self.settings.mcp.token = crate::settings::Settings::fresh_token();
            self.schedule_save(cx);
        }
        if self.settings.mcp.token.is_empty() {
            self.mcp.error = Some("Could not generate a token".into());
            cx.notify();
            return;
        }
        let (bridge, commands) = crate::mcp::bridge::Bridge::new();
        self.mcp.bridge = Some(bridge.clone());
        self.sync_tool_catalog();
        self.publish_context_resources();
        match crate::mcp::server::start(
            self.settings.mcp.port,
            self.settings.mcp.token.clone(),
            bridge,
        ) {
            Ok(server) => {
                self.mcp.server = Some(server);
                self.serve_mcp(commands, cx);
            }
            Err(error) => {
                let (message, taken) = port_failure(self.settings.mcp.port, &error);
                self.mcp.error = Some(message);
                self.mcp.port_taken = taken;
            }
        }
        cx.notify();
    }
    pub fn set_mcp_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.mcp.enabled == enabled {
            return;
        }
        self.settings.mcp.enabled = enabled;
        self.apply_mcp(cx);
        self.schedule_save(cx);
    }
    pub fn regenerate_mcp_token_action(
        &mut self,
        _: &RegenerateMcpToken,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_tool(MCP, cx);
        self.confirm_regenerate_mcp_token(cx);
    }
    pub fn confirm_regenerate_mcp_token(&mut self, cx: &mut Context<Self>) {
        if self.settings.mcp.token.is_empty() {
            return;
        }
        self.mcp.confirm_regenerate_token = true;
        cx.notify();
    }
    pub fn regenerate_mcp_token(&mut self, cx: &mut Context<Self>) {
        self.settings.mcp.token = crate::settings::Settings::fresh_token();
        self.apply_mcp(cx);
        self.schedule_save(cx);
        self.notify_user("New token — update your client", cx);
    }
    pub fn mcp_status(&self) -> (bool, SharedString) {
        match (&self.mcp.server, &self.mcp.error) {
            (Some(server), _) => (true, server.url().into()),
            (None, Some(error)) => (false, error.clone()),
            (None, None) => (false, "Not listening".into()),
        }
    }
}
