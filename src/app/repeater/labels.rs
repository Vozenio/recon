pub(crate) fn split_url(url: &str) -> (String, String) {
    match url.parse::<http_client::Uri>() {
        Ok(uri) => (
            uri.host().unwrap_or_default().to_string(),
            uri.path_and_query()
                .map(ToString::to_string)
                .unwrap_or_else(|| "/".to_string()),
        ),
        Err(_) => (String::new(), url.to_string()),
    }
}
pub(crate) fn derive_tab_label(request: &str) -> String {
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let target = target.split('?').next().unwrap_or(target);
    format!("{method} {}", elide_path(target))
}
pub(crate) fn elide_path(target: &str) -> String {
    const LIMIT: usize = 18;
    if target.chars().count() <= LIMIT {
        return target.to_string();
    }
    let mut rest = target.trim_start_matches('/');
    while rest.chars().count() + 2 > LIMIT {
        match rest.split_once('/') {
            Some((_, tail)) => rest = tail,
            None => break,
        }
    }
    if rest.chars().count() + 2 > LIMIT {
        let skip = rest.chars().count() + 1 - LIMIT;
        return format!("…{}", rest.chars().skip(skip).collect::<String>());
    }
    format!("…/{rest}")
}
