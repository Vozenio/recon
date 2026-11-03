use serde::{Deserialize, Serialize};

const MAX_PROFILES: usize = 64;
const MAX_COOKIES: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Selection {
    #[default]
    Manual,
    Anonymous,
    Profile(u64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestContext {
    pub source: String,
    pub selection: Selection,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    entries: Vec<Profile>,
    next_id: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    id: u64,
    name: String,
    origin: String,
    token: String,
    expires_at: Option<u64>,
    cookies: Vec<Cookie>,
    revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Cookie {
    name: String,
    value: String,
    path: String,
    secure: bool,
    expires_at: Option<u64>,
}

impl Profiles {
    pub fn entries(&self) -> &[Profile] {
        &self.entries
    }
    pub fn get(&self, id: u64) -> Option<&Profile> {
        self.entries.iter().find(|p| p.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Profile> {
        self.entries.iter_mut().find(|p| p.id == id)
    }
    pub fn create(&mut self, name: &str, url: &str) -> Result<u64, String> {
        if self.entries.len() >= MAX_PROFILES {
            return Err("Session profile limit reached".into());
        }
        let origin = origin(url)?;
        let name = valid_name(name)?;
        self.next_id = self
            .next_id
            .max(self.entries.iter().map(|p| p.id).max().unwrap_or(0))
            .saturating_add(1);
        let id = self.next_id;
        self.entries.push(Profile {
            id,
            name,
            origin,
            revision: 1,
            ..Default::default()
        });
        Ok(id)
    }
    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|p| p.id != id);
    }
    /// Apply only a send's cookie updates, never overwrite credentials edited during the send.
    pub fn merge_received(&mut self, sent: &Profile, received: Profile) {
        if let Some(current) = self.get_mut(sent.id)
            && current.origin == sent.origin
            && current.revision == sent.revision
        {
            // Merge this response's delta against its send snapshot. Another tab may
            // have received unrelated cookies while this request was in flight.
            let same_key = |a: &Cookie, b: &Cookie| a.name == b.name && a.path == b.path;
            for previous in &sent.cookies {
                if !received
                    .cookies
                    .iter()
                    .any(|cookie| same_key(cookie, previous))
                {
                    current.cookies.retain(|cookie| !same_key(cookie, previous));
                }
            }
            for cookie in received.cookies {
                if sent.cookies.iter().any(|previous| previous == &cookie) {
                    continue;
                }
                // For a key changed by both responses, the last completed response wins.
                current
                    .cookies
                    .retain(|previous| !same_key(previous, &cookie));
                if current.cookies.len() < MAX_COOKIES {
                    current.cookies.push(cookie);
                }
            }
        }
    }
    pub fn prepare(
        &self,
        selection: &Selection,
        raw: &str,
        url: &str,
        now: u64,
    ) -> Result<(String, Option<Profile>), String> {
        match selection {
            Selection::Manual => Ok((raw.to_string(), None)),
            Selection::Anonymous => Ok((without_credentials(raw), None)),
            Selection::Profile(id) => {
                let profile = self
                    .get(*id)
                    .ok_or("Selected session profile no longer exists")?;
                Ok((profile.apply(raw, url, now)?, Some(profile.clone())))
            }
        }
    }
}

impl Profile {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
    pub fn token(&self) -> &str {
        &self.token
    }
    pub fn expires_at(&self) -> Option<u64> {
        self.expires_at
    }
    pub fn cookie_count(&self, now: u64) -> usize {
        self.cookies.iter().filter(|c| !c.expired(now)).count()
    }
    pub fn is_expired(&self, now: u64) -> bool {
        self.expires_at.is_some_and(|at| at <= now)
    }
    pub fn rename(&mut self, name: &str) -> Result<(), String> {
        self.name = valid_name(name)?;
        Ok(())
    }
    pub fn set_credentials(
        &mut self,
        cookie: &str,
        token: &str,
        expires_at: Option<u64>,
    ) -> Result<(), String> {
        if token.len() > 16384 || token.bytes().any(|c| c < 32 || c == 127) {
            return Err("Token must be a single header value".into());
        }
        let mut cookies = Vec::new();
        for pair in cookie.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, value) = pair
                .split_once('=')
                .ok_or("Cookie must contain name=value pairs")?;
            if !valid_cookie(name, value) {
                return Err("Invalid Cookie name or value".into());
            }
            cookies.push(Cookie {
                name: name.into(),
                value: value.into(),
                path: "/".into(),
                ..Default::default()
            });
        }
        if cookies.len() > MAX_COOKIES {
            return Err("Session cookie limit reached".into());
        }
        if cookie.trim() != self.cookie_header(crate::project::now()) {
            self.cookies = cookies;
        }
        self.token = token.trim().into();
        self.expires_at = expires_at;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    pub fn cookie_header(&self, now: u64) -> String {
        self.cookies
            .iter()
            .filter(|c| !c.expired(now))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }
    pub fn clear_cookies(&mut self) {
        self.cookies.clear();
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn apply(&self, raw: &str, url: &str, now: u64) -> Result<String, String> {
        if self.is_expired(now) {
            return Err("Session profile expired; update its credentials before sending".into());
        }
        if origin(url)? != self.origin {
            return Err("Session profile is bound to a different origin".into());
        }
        let url = http_client::Url::parse(url).map_err(|e| e.to_string())?;
        let path = url.path();
        let mut cookies: Vec<_> = self
            .cookies
            .iter()
            .filter(|c| {
                !c.expired(now)
                    && (!c.secure || url.scheme() == "https")
                    && path_matches(path, &c.path)
            })
            .collect();
        cookies.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        let cookie = cookies
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        let mut fields = Vec::new();
        if !cookie.is_empty() {
            fields.push(format!("Cookie: {cookie}"));
        }
        if !self.token.is_empty() {
            fields.push(format!("Authorization: {}", self.token));
        }
        Ok(replace_credentials(raw, &fields))
    }
    /// Cookies are origin-bound even when a server supplies a wider Domain attribute.
    pub fn receive(&mut self, url: &str, values: impl Iterator<Item = String>, now: u64) {
        if origin(url).ok().as_deref() != Some(self.origin.as_str()) {
            return;
        }
        let Ok(url) = http_client::Url::parse(url) else {
            return;
        };
        self.cookies.retain(|c| !c.expired(now));
        for value in values {
            if value.len() > 16384 {
                continue;
            }
            let mut fields = value.split(';').map(str::trim);
            let Some((name, value)) = fields.next().and_then(|v| v.split_once('=')) else {
                continue;
            };
            if !valid_cookie(name, value) {
                continue;
            }
            let default_path = url
                .path()
                .rsplit_once('/')
                .map(|(p, _)| if p.is_empty() { "/" } else { p })
                .unwrap_or("/");
            let mut cookie = Cookie {
                name: name.into(),
                value: value.into(),
                path: default_path.into(),
                ..Default::default()
            };
            let mut max_age = None;
            let mut invalid_domain = false;
            for field in fields {
                let (key, value) = field.split_once('=').unwrap_or((field, ""));
                match key.trim().to_ascii_lowercase().as_str() {
                    "path" if value.starts_with('/') => cookie.path = value.into(),
                    "secure" => cookie.secure = true,
                    "max-age" => max_age = value.parse::<i64>().ok(),
                    "expires" => cookie.expires_at = cookie_expiry(value),
                    "domain" => {
                        let domain = value.trim_start_matches('.');
                        let host = url.host_str().unwrap_or("");
                        invalid_domain = !host.eq_ignore_ascii_case(domain)
                            && !host
                                .to_ascii_lowercase()
                                .ends_with(&format!(".{}", domain.to_ascii_lowercase()));
                    }
                    _ => {}
                }
            }
            if invalid_domain || (cookie.secure && url.scheme() != "https") {
                continue;
            }
            if let Some(age) = max_age {
                cookie.expires_at = Some(if age <= 0 {
                    now
                } else {
                    now.saturating_add(age as u64)
                });
            }
            self.cookies
                .retain(|c| c.name != cookie.name || c.path != cookie.path);
            if !cookie.expired(now) && self.cookies.len() < MAX_COOKIES {
                self.cookies.push(cookie);
            }
        }
    }
}
impl Cookie {
    fn expired(&self, now: u64) -> bool {
        self.expires_at.is_some_and(|at| at <= now)
    }
}
fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        Err("Enter a name of 1–100 characters".into())
    } else {
        Ok(name.into())
    }
}
fn valid_cookie(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
        && value
            .bytes()
            .all(|c| c >= 33 && c != 127 && c != b';' && c != b',' && c != b'"' && c != b'\\')
}
fn path_matches(path: &str, cookie: &str) -> bool {
    path == cookie
        || path
            .strip_prefix(cookie)
            .is_some_and(|rest| cookie.ends_with('/') || rest.starts_with('/'))
}
pub fn origin(url: &str) -> Result<String, String> {
    let parsed = http_client::Url::parse(url)
        .map_err(|_| "Enter an HTTP target before choosing a session profile")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Session profile requires an HTTP origin without URL credentials".into());
    }
    Ok(parsed.origin().ascii_serialization())
}
pub fn without_credentials(raw: &str) -> String {
    replace_credentials(raw, &[])
}
fn replace_credentials(raw: &str, fields: &[String]) -> String {
    let (head, body) = crate::format::split_message(raw);
    let newline = if head.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = String::with_capacity(raw.len());
    let mut skip = false;
    for (ix, line) in head.lines().enumerate() {
        if ix > 0 && !line.starts_with([' ', '\t']) {
            skip = line.split_once(':').is_some_and(|(name, _)| {
                ["cookie", "authorization", "proxy-authorization"]
                    .iter()
                    .any(|key| name.trim().eq_ignore_ascii_case(key))
            });
        }
        if !skip {
            result.push_str(line.trim_end_matches('\r'));
            result.push_str(newline);
        }
    }
    for field in fields {
        result.push_str(field);
        result.push_str(newline);
    }
    result.push_str(newline);
    result.push_str(body);
    result
}

/// `Expires` as servers actually write it: RFC 2822, or the older `Thu, 01-Jan-1970 00:00:01 GMT`
/// and two-digit-year forms (RFC 6265 §5.1.1). A deletion date that fails to parse would leave
/// the stale cookie in the profile.
fn cookie_expiry(value: &str) -> Option<u64> {
    if let Ok(date) = jiff::fmt::rfc2822::parse(value) {
        return Some(date.timestamp().as_second().max(0) as u64);
    }
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let (mut day, mut month, mut year, mut time) = (None, None, None, None);
    for token in value
        .split([' ', '-', ','])
        .filter(|token| !token.is_empty())
    {
        if time.is_none() && token.contains(':') {
            let mut parts = token.split(':').map(|part| part.parse::<i8>().ok());
            time = Some((
                parts.next()??,
                parts.next()??,
                parts.next().flatten().unwrap_or(0),
            ));
        } else if month.is_none()
            && let Some(at) = MONTHS
                .iter()
                .position(|name| token.len() >= 3 && token[..3].eq_ignore_ascii_case(name))
        {
            month = Some(at as i8 + 1);
        } else if let Ok(number) = token.parse::<i16>() {
            if day.is_none() && token.len() <= 2 {
                day = Some(number as i8);
            } else if year.is_none() {
                year = Some(match number {
                    0..=69 => 2000 + number,
                    70..=99 => 1900 + number,
                    _ => number,
                });
            }
        }
    }
    let (hour, minute, second) = time?;
    let date = jiff::civil::DateTime::new(year?, month?, day?, hour, minute, second, 0).ok()?;
    let zoned = date.to_zoned(jiff::tz::TimeZone::UTC).ok()?;
    Some(zoned.timestamp().as_second().max(0) as u64)
}

#[cfg(test)]
mod cookie_date_tests {
    use super::cookie_expiry;

    #[test]
    fn legacy_cookie_dates_parse_so_a_logout_can_delete_the_cookie() {
        assert_eq!(cookie_expiry("Thu, 01-Jan-1970 00:00:01 GMT"), Some(1));
        assert_eq!(
            cookie_expiry("Wednesday, 21-Oct-15 07:28:00 GMT"),
            cookie_expiry("Wed, 21 Oct 2015 07:28:00 GMT")
        );
        assert!(cookie_expiry("Wed, 21 Oct 2015 07:28:00 GMT").is_some());
        assert_eq!(cookie_expiry("soon"), None);
    }
}
