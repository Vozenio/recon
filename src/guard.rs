use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    SendRequest,
    Modify,
    Control,
    LocalTool,
    ManageTools,
}
impl Capability {
    pub fn label(self) -> &'static str {
        match self {
            Self::SendRequest => "Send requests",
            Self::Modify => "Modify workspace",
            Self::Control => "Control proxy",
            Self::LocalTool => "Run local tools",
            Self::ManageTools => "Manage tools",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stance {
    Allow,
    #[default]
    Ask,
    Deny,
}
impl Stance {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Allow, "Allow"),
        (Self::Ask, "Ask"),
        (Self::Deny, "Deny"),
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Guardrails {
    pub send: Stance,
    pub modify: Stance,
    pub control: Stance,
    pub local_tools: Stance,
    pub manage_tools: Stance,
    pub enforce_scope: bool,
    pub max_batch: usize,
    pub rate_per_minute: usize,
}
impl Default for Guardrails {
    fn default() -> Self {
        Self {
            send: Stance::Allow,
            modify: Stance::Allow,
            control: Stance::Allow,
            local_tools: Stance::Ask,
            manage_tools: Stance::Ask,
            enforce_scope: false,
            max_batch: 0,
            rate_per_minute: 0,
        }
    }
}
impl Guardrails {
    pub fn stance(&self, capability: Capability) -> Stance {
        match capability {
            Capability::SendRequest => self.send,
            Capability::Modify => self.modify,
            Capability::Control => self.control,
            Capability::LocalTool => self.local_tools,
            Capability::ManageTools => self.manage_tools,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ruling {
    Allow,
    Ask(String),
    Deny(String),
}

#[derive(Debug, Default)]
pub struct Rate {
    stamps: std::collections::VecDeque<u64>,
}
impl Rate {
    pub fn would_exceed(&mut self, count: usize, limit: usize, now: u64) -> bool {
        let cutoff = now.saturating_sub(60_000);
        while self.stamps.front().is_some_and(|stamp| *stamp < cutoff) {
            self.stamps.pop_front();
        }
        if limit == 0 {
            return false;
        }
        self.stamps.len() + count > limit
    }
    pub fn record(&mut self, count: usize, now: u64) {
        self.would_exceed(0, 0, now);
        for _ in 0..count {
            self.stamps.push_back(now);
        }
    }
    pub fn in_last_minute(&self, now: u64) -> usize {
        let cutoff = now.saturating_sub(60_000);
        self.stamps.iter().filter(|stamp| **stamp >= cutoff).count()
    }
}

pub struct Request<'a> {
    pub capability: Capability,
    pub tool: &'a str,
    pub hosts: Vec<String>,
    pub count: usize,
}

pub struct Context<'a> {
    pub scope: &'a [String],
    pub now: u64,
}

pub fn rule(rails: &Guardrails, request: &Request, context: &Context, rate: &Rate) -> Ruling {
    let stance = rails.stance(request.capability);
    if stance == Stance::Deny {
        return Ruling::Deny(format!(
            "capability_off: {} is turned off for agents in this workspace. Enable it in the MCP guardrails.",
            request.capability.label()
        ));
    }
    if request.capability == Capability::SendRequest {
        if rails.max_batch != 0 && request.count > rails.max_batch {
            return Ruling::Deny(format!(
                "batch_too_large: This call would send {} requests; the limit is {} per call.",
                request.count, rails.max_batch
            ));
        }
        if rails.enforce_scope
            && !context.scope.is_empty()
            && let Some(outside) = request
                .hosts
                .iter()
                .find(|host| !crate::scope::in_scope(context.scope, host))
        {
            return Ruling::Deny(format!(
                "scope_denied: `{outside}` is outside the target scope. Add it to the scope to allow it, \
                 or send to a host that is in scope."
            ));
        }
        let mut probe = Rate {
            stamps: rate.stamps.clone(),
        };
        if probe.would_exceed(request.count, rails.rate_per_minute, context.now) {
            return Ruling::Deny(format!(
                "rate_limited: The agent rate limit of {} requests a minute would be exceeded. Wait a minute and retry.",
                rails.rate_per_minute
            ));
        }
    }
    // Widening or clearing the scope would switch enforcement off, so it is never silent.
    if request.tool == "set_scope" && rails.enforce_scope && stance == Stance::Allow {
        return Ruling::Ask(format!(
            "{} · {} (scope enforcement is on)",
            request.capability.label(),
            request.tool
        ));
    }
    match stance {
        Stance::Allow => Ruling::Allow,
        Stance::Ask => Ruling::Ask(format!("{} · {}", request.capability.label(), request.tool)),
        Stance::Deny => unreachable!("handled above"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managing_tools_requires_approval_independently_of_running_them() {
        let rails: Guardrails = toml::from_str("local-tools = 'allow'").unwrap();
        assert_eq!(rails.local_tools, Stance::Allow);
        assert_eq!(rails.manage_tools, Stance::Ask);
        let request = Request {
            capability: Capability::ManageTools,
            tool: "manage_tool",
            hosts: Vec::new(),
            count: 0,
        };
        assert!(matches!(
            rule(&rails, &request, &ctx(&[], 0), &Rate::default()),
            Ruling::Ask(_)
        ));
    }
    fn send(hosts: &[&str], count: usize) -> Request<'static> {
        Request {
            capability: Capability::SendRequest,
            tool: "send_request",
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            count,
        }
    }
    fn ctx<'a>(scope: &'a [String], now: u64) -> Context<'a> {
        Context { scope, now }
    }
    #[test]
    fn sending_is_allowed_by_default_but_asks_when_set_to() {
        assert_eq!(
            rule(
                &Guardrails::default(),
                &send(&["example.com"], 1),
                &ctx(&[], 0),
                &Rate::default()
            ),
            Ruling::Allow
        );
        let asking = Guardrails {
            send: Stance::Ask,
            ..Default::default()
        };
        assert!(matches!(
            rule(
                &asking,
                &send(&["example.com"], 1),
                &ctx(&[], 0),
                &Rate::default()
            ),
            Ruling::Ask(_)
        ));
    }
    #[test]
    fn a_host_outside_a_non_empty_scope_is_refused() {
        let rails = Guardrails {
            send: Stance::Allow,
            enforce_scope: true,
            ..Default::default()
        };
        let scope = vec!["example.com".to_string()];
        assert!(matches!(
            rule(
                &rails,
                &send(&["evil.test"], 1),
                &ctx(&scope, 0),
                &Rate::default()
            ),
            Ruling::Deny(_)
        ));
        assert_eq!(
            rule(
                &rails,
                &send(&["api.example.com"], 1),
                &ctx(&scope, 0),
                &Rate::default()
            ),
            Ruling::Allow
        );
        assert_eq!(
            rule(
                &rails,
                &send(&["anywhere.test"], 1),
                &ctx(&[], 0),
                &Rate::default()
            ),
            Ruling::Allow
        );
    }
    #[test]
    fn scope_enforcement_can_be_turned_off() {
        let rails = Guardrails {
            send: Stance::Allow,
            enforce_scope: false,
            ..Default::default()
        };
        let scope = vec!["example.com".to_string()];
        assert_eq!(
            rule(
                &rails,
                &send(&["evil.test"], 1),
                &ctx(&scope, 0),
                &Rate::default()
            ),
            Ruling::Allow
        );
    }
    #[test]
    fn a_batch_over_the_cap_is_refused() {
        let rails = Guardrails {
            send: Stance::Allow,
            max_batch: 10,
            ..Default::default()
        };
        assert!(matches!(
            rule(
                &rails,
                &send(&["x.test"], 11),
                &ctx(&[], 0),
                &Rate::default()
            ),
            Ruling::Deny(_)
        ));
    }
    #[test]
    fn the_rate_limit_counts_a_rolling_minute() {
        let rails = Guardrails {
            send: Stance::Allow,
            rate_per_minute: 5,
            ..Default::default()
        };
        let mut rate = Rate::default();
        rate.record(5, 1_000);
        assert!(matches!(
            rule(&rails, &send(&["x.test"], 1), &ctx(&[], 2_000), &rate),
            Ruling::Deny(_)
        ));
        assert_eq!(
            rule(&rails, &send(&["x.test"], 1), &ctx(&[], 62_000), &rate),
            Ruling::Allow
        );
    }
    #[test]
    fn a_deny_stance_beats_a_scope_or_rate_reason() {
        let rails = Guardrails {
            control: Stance::Deny,
            local_tools: Stance::Ask,
            ..Default::default()
        };
        let request = Request {
            capability: Capability::Control,
            tool: "set_intercept",
            hosts: vec![],
            count: 0,
        };
        match rule(&rails, &request, &ctx(&[], 0), &Rate::default()) {
            Ruling::Deny(reason) => assert!(reason.contains("Control proxy")),
            other => panic!("expected a deny, got {other:?}"),
        }
    }
    #[test]
    fn default_limits_and_scope_do_not_block_ordinary_work() {
        let rails = Guardrails::default();
        assert_eq!(rails.control, Stance::Allow);
        assert_eq!(
            rule(
                &rails,
                &send(&["outside.test"], 1000),
                &ctx(&["project.test".into()], 0),
                &Rate::default()
            ),
            Ruling::Allow
        );
    }
    #[test]
    fn the_rolling_window_prunes_old_stamps() {
        let mut rate = Rate::default();
        rate.record(3, 1_000);
        rate.record(2, 61_500);
        assert_eq!(rate.in_last_minute(61_600), 2);
        assert!(!rate.would_exceed(1, 10, 61_600));
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn changing_the_scope_asks_while_scope_enforcement_is_on() {
        let request = Request {
            capability: Capability::Modify,
            tool: "set_scope",
            hosts: Vec::new(),
            count: 0,
        };
        let context = Context { scope: &[], now: 0 };
        let mut rails = Guardrails::default();
        assert_eq!(
            rule(&rails, &request, &context, &Rate::default()),
            Ruling::Allow
        );
        rails.enforce_scope = true;
        assert!(matches!(
            rule(&rails, &request, &context, &Rate::default()),
            Ruling::Ask(_)
        ));
    }
}
