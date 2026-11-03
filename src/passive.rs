use crate::finding::Severity;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub rule: &'static str,
    pub title: String,
    pub severity: Severity,
    pub detail: String,
}

pub struct Observed<'a> {
    pub url: &'a str,
    pub tls: bool,
    pub status: Option<u16>,
    pub response_head: &'a str,
    pub content_type: &'a str,
}

pub fn scan(observed: &Observed) -> Vec<Note> {
    let mut notes = Vec::new();
    let is_html = observed.content_type.contains("text/html");
    let ok = observed
        .status
        .is_none_or(|code| (200..300).contains(&code));
    if is_html && ok {
        for (header, rule, title, severity) in [
            (
                "content-security-policy",
                "missing-csp",
                "Missing Content-Security-Policy",
                Severity::Low,
            ),
            (
                "x-content-type-options",
                "missing-xcto",
                "Missing X-Content-Type-Options",
                Severity::Info,
            ),
            (
                "x-frame-options",
                "missing-xfo",
                "Missing X-Frame-Options",
                Severity::Low,
            ),
        ] {
            if header_value(observed.response_head, header).is_none() {
                notes.push(Note {
                    rule,
                    title: title.to_string(),
                    severity,
                    detail: format!(
                        "The HTML response from {} carries no {header} header.",
                        host_of(observed.url)
                    ),
                });
            }
        }
    }
    let deliverable = observed
        .status
        .is_none_or(|code| (200..400).contains(&code));
    if observed.tls
        && deliverable
        && header_value(observed.response_head, "strict-transport-security").is_none()
    {
        notes.push(Note {
            rule: "missing-hsts",
            title: "Missing Strict-Transport-Security".to_string(),
            severity: Severity::Low,
            detail: "An HTTPS response with no HSTS header lets a downgrade go unnoticed.".into(),
        });
    }
    for cookie in header_values(observed.response_head, "set-cookie") {
        let name = cookie.split('=').next().unwrap_or("").trim().to_string();
        // Attributes follow the first `;`; the name, value and `Path=/secure` are not flags.
        let attributes: Vec<String> = cookie
            .split(';')
            .skip(1)
            .map(|part| {
                part.split('=')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .collect();
        let has = |flag: &str| attributes.iter().any(|attribute| attribute == flag);
        let mut missing = Vec::new();
        if observed.tls && !has("secure") {
            missing.push("Secure");
        }
        if !has("httponly") {
            missing.push("HttpOnly");
        }
        if !has("samesite") {
            missing.push("SameSite");
        }
        if !missing.is_empty() {
            notes.push(Note {
                rule: "cookie-flags",
                title: format!("Cookie `{name}` missing {}", missing.join(", ")),
                severity: if missing.contains(&"HttpOnly") {
                    Severity::Low
                } else {
                    Severity::Info
                },
                detail: format!(
                    "Set-Cookie for `{name}` is missing: {}.",
                    missing.join(", ")
                ),
            });
        }
    }
    if let Some(server) = header_value(observed.response_head, "server")
        && server.chars().any(|c| c.is_ascii_digit())
    {
        notes.push(Note {
            rule: "server-version",
            title: "Server version disclosed".to_string(),
            severity: Severity::Info,
            detail: format!("The Server header names a version: `{server}`."),
        });
    }
    notes
}

fn header_value(head: &str, name: &str) -> Option<String> {
    crate::format::header_fields(head)
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string())
}
fn header_values(head: &str, name: &str) -> Vec<String> {
    crate::format::header_fields(head)
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string())
        .collect()
}
fn host_of(url: &str) -> &str {
    url.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url)
}

#[cfg(test)]
mod cookie_tests {
    use super::*;

    fn flags_missing(cookie: &str) -> String {
        let head = format!("HTTP/1.1 200 OK\r\nSet-Cookie: {cookie}\r\n");
        let notes = scan(&Observed {
            url: "https://a.test/",
            tls: true,
            status: Some(200),
            response_head: &head,
            content_type: "text/plain",
        });
        notes
            .iter()
            .find(|note| note.rule == "cookie-flags")
            .map(|note| note.title.clone())
            .unwrap_or_default()
    }

    #[test]
    fn cookie_flags_are_read_from_attributes_not_from_the_name_or_path() {
        let title = flags_missing("httponly_pref=1; Path=/secure");
        assert!(
            title.contains("Secure") && title.contains("HttpOnly"),
            "{title}"
        );
        assert_eq!(flags_missing("sid=1; Secure; HttpOnly; SameSite=Lax"), "");
    }
}
