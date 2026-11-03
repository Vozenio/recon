//! The rule sets the proxy consults per message: pass-through hosts, match and replace, and
//! which messages are held for interception.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub enabled: bool,
    pub requests: bool,
    pub responses: bool,
    pub hosts: Vec<String>,
    pub in_scope_only: bool,
    pub scope_hosts: Vec<String>,
}
#[derive(Debug, Default)]
pub struct Passthrough {
    hosts: RwLock<Vec<String>>,
}
impl Passthrough {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn set(&self, hosts: Vec<String>) {
        if let Ok(mut held) = self.hosts.write() {
            *held = hosts;
        }
    }
    pub fn matches(&self, host: &str) -> bool {
        let Ok(hosts) = self.hosts.read() else {
            return false;
        };
        !hosts.is_empty() && in_scope(&hosts, host)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    RequestHeader,
    RequestBody,
    ResponseHeader,
    ResponseBody,
}
impl Part {
    fn is_request(self) -> bool {
        matches!(self, Part::RequestHeader | Part::RequestBody)
    }
    fn is_header(self) -> bool {
        matches!(self, Part::RequestHeader | Part::ResponseHeader)
    }
}
#[derive(Clone, Debug)]
pub struct Rule {
    pub part: Part,
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub hosts: Vec<String>,
}
pub(super) enum Matcher {
    Literal(String),
    Regex(regex::Regex),
}
pub(super) struct Compiled {
    part: Part,
    replace: String,
    hosts: Vec<String>,
    matcher: Matcher,
}
impl Compiled {
    fn compile(rule: Rule) -> Option<Self> {
        let matcher = if rule.regex {
            Matcher::Regex(regex::Regex::new(&rule.find).ok()?)
        } else {
            Matcher::Literal(rule.find)
        };
        Some(Self {
            part: rule.part,
            replace: rule.replace,
            hosts: rule.hosts,
            matcher,
        })
    }
    fn applies(&self, host: &str) -> bool {
        in_scope(&self.hosts, host)
    }
    fn rewrite(&self, text: &str) -> Option<String> {
        let replaced = match &self.matcher {
            Matcher::Literal(find) if find.is_empty() => return None,
            Matcher::Literal(find) => {
                if !text.contains(find.as_str()) {
                    return None;
                }
                text.replace(find.as_str(), &self.replace)
            }
            Matcher::Regex(regex) => {
                let out = regex.replace_all(text, self.replace.as_str());
                if out == text {
                    return None;
                }
                out.into_owned()
            }
        };
        Some(replaced)
    }
}
#[derive(Default)]
pub struct Rewrite {
    rules: RwLock<Vec<Compiled>>,
}
impl std::fmt::Debug for Rewrite {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Rewrite")
    }
}
impl Rewrite {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn set(&self, rules: Vec<Rule>) {
        let compiled = rules.into_iter().filter_map(Compiled::compile).collect();
        if let Ok(mut held) = self.rules.write() {
            *held = compiled;
        }
    }
    pub fn request(&self, message: &[u8], host: &str) -> Option<Vec<u8>> {
        self.run(message, host, true)
    }
    pub fn response(&self, message: &[u8], host: &str) -> Option<Vec<u8>> {
        self.run(message, host, false)
    }
    fn run(&self, message: &[u8], host: &str, request: bool) -> Option<Vec<u8>> {
        let rules = self.rules.read().ok()?;
        if rules.is_empty() {
            return None;
        }
        let (head_end, sep_len) = message_split(message)?;
        let mut head = String::from_utf8_lossy(&message[..head_end]).into_owned();
        let separator = &message[head_end..head_end + sep_len];
        let mut body = std::borrow::Cow::Borrowed(&message[head_end + sep_len..]);
        let mut head_changed = false;
        let mut body_changed = false;
        for rule in rules.iter() {
            if rule.part.is_request() != request || !rule.applies(host) {
                continue;
            }
            if rule.part.is_header() {
                if let Some(updated) = rewrite_lines(&head, rule) {
                    head = updated;
                    head_changed = true;
                }
            } else if let Ok(text) = std::str::from_utf8(&body)
                && let Some(updated) = rule.rewrite(text)
            {
                body = std::borrow::Cow::Owned(updated.into_bytes());
                body_changed = true;
            }
        }
        if !head_changed && !body_changed {
            return None;
        }
        if body_changed {
            head = set_content_length(&head, body.len());
        }
        let mut out = head.into_bytes();
        out.extend_from_slice(separator);
        out.extend_from_slice(&body);
        Some(out)
    }
}
pub(super) fn rewrite_lines(head: &str, rule: &Compiled) -> Option<String> {
    let mut changed = false;
    let mut out = String::with_capacity(head.len());
    for (index, raw_line) in head.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let (line, cr) = match raw_line.strip_suffix('\r') {
            Some(line) => (line, true),
            None => (raw_line, false),
        };
        match rule.rewrite(line) {
            Some(replaced) => {
                changed = true;
                out.push_str(&replaced);
            }
            None => out.push_str(line),
        }
        if cr {
            out.push('\r');
        }
    }
    changed.then_some(out)
}
#[derive(Debug, Default)]
pub struct Intercept {
    rules: RwLock<Rules>,
}
impl Intercept {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    #[cfg(test)]
    pub fn rules(&self) -> Rules {
        self.rules
            .read()
            .map(|rules| rules.clone())
            .unwrap_or_default()
    }
    pub fn set(&self, rules: Rules) {
        if let Ok(mut held) = self.rules.write() {
            *held = rules;
        }
    }
    pub fn holds(&self, direction: Direction, host: &str) -> bool {
        let Ok(rules) = self.rules.read() else {
            return false;
        };
        if !rules.enabled {
            return false;
        }
        let on = match direction {
            Direction::Request => rules.requests,
            Direction::Response => rules.responses,
        };
        on && in_scope(&rules.hosts, host)
            && (!rules.in_scope_only || in_scope(&rules.scope_hosts, host))
    }
}
