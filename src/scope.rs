pub(crate) fn in_scope(hosts: &[String], host: &str) -> bool {
    if hosts.is_empty() {
        return true;
    }
    let host = host_of(host).trim_end_matches('.');
    hosts.iter().any(|wanted| {
        let wanted = wanted
            .trim()
            .trim_start_matches("*.")
            .trim_start_matches('.');
        // An entry may be written bracketed (`[::1]`) or with a trailing dot. A port is not
        // honoured, so `host:8443` stays unmatched rather than quietly covering every port.
        let wanted = wanted
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.');
        !wanted.is_empty()
            && (host.eq_ignore_ascii_case(wanted)
                || host.len() > wanted.len()
                    // Bytes, not a str slice: a non-ASCII host may not break on that offset.
                    && host.as_bytes()[host.len() - wanted.len()..]
                        .eq_ignore_ascii_case(wanted.as_bytes())
                    && host.as_bytes()[host.len() - wanted.len() - 1] == b'.')
    })
}
pub(crate) fn host_of(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.bytes().all(|b| b.is_ascii_digit()) => {
            host
        }
        _ => authority,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_non_ascii_host_is_matched_without_slicing_inside_a_character() {
        let scope = vec!["x.com".to_string()];
        assert!(!in_scope(&scope, "aé.com"));
        assert!(in_scope(&scope, "é.x.com"));
        assert!(in_scope(&scope, "WWW.X.COM:443"));
        assert!(!in_scope(&["x.com:8443".to_string()], "x.com"));
        assert!(in_scope(&["[::1]".to_string()], "::1"));
    }
}
