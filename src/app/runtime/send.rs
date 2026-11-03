use super::*;

pub(crate) type SendResult = Result<(String, usize, u128, usize, Vec<String>), String>;

/// What one send needs: the request and where it goes, and how the connection is made.
pub(crate) struct SendSpec {
    pub client: std::sync::Arc<dyn http_client::HttpClient>,
    pub raw: String,
    pub url: String,
    pub verify_tls: bool,
    pub timeout: std::time::Duration,
    pub proxy: Option<crate::wire::Proxy>,
    pub follow: bool,
}

pub(crate) async fn perform(
    client: std::sync::Arc<dyn http_client::HttpClient>,
    raw: String,
    url: String,
    verify_tls: bool,
    timeout: std::time::Duration,
    proxy: Option<crate::wire::Proxy>,
    follow: bool,
) -> SendResult {
    let spec = SendSpec {
        client,
        raw,
        url,
        verify_tls,
        timeout,
        proxy,
        follow,
    };
    perform_inner(spec, &mut None).await
}

pub(crate) async fn perform_with_identity(
    spec: SendSpec,
    mut profile: Option<crate::identity::Profile>,
) -> (SendResult, Option<crate::identity::Profile>) {
    let result = perform_inner(spec, &mut profile).await;
    (result, profile)
}

async fn perform_inner(
    spec: SendSpec,
    profile: &mut Option<crate::identity::Profile>,
) -> SendResult {
    let SendSpec {
        client,
        mut raw,
        mut url,
        verify_tls,
        timeout,
        proxy,
        follow,
    } = spec;
    let initial_origin = crate::identity::origin(&url).ok();
    let started = Instant::now();
    let mut hops = 0usize;
    let mut downgraded = false;
    loop {
        if let Some(profile) = profile.as_ref() {
            raw = if crate::identity::origin(&url).ok().as_deref() == Some(profile.origin()) {
                profile.apply(&raw, &url, crate::project::now())?
            } else {
                crate::identity::without_credentials(&raw)
            };
        } else if crate::identity::origin(&url).ok() != initial_origin {
            // A redirect to another origin never receives the original credentials, in any identity mode.
            raw = crate::identity::without_credentials(&raw);
        }
        let parsed = parse_request(&raw)?;
        let (head, body) = split_message(&raw);
        let endpoint = crate::wire::Endpoint::from_url(&url)?;
        let spec = crate::wire::Wire {
            head: head.to_string(),
            body: body.as_bytes().to_vec(),
            version: crate::wire::request_version(&raw),
            endpoint,
            verify_tls,
            proxy: proxy.clone(),
            timeout,
            limit: MAX_RESPONSE_BYTES as usize + 1,
        };
        let mut builder = Request::builder().method(parsed.method.clone()).uri(&url);
        for (name, value) in &parsed.headers {
            if name.eq_ignore_ascii_case("content-length") {
                continue;
            }
            builder = builder.header(name, value);
        }
        let request = builder
            .extension(spec)
            .body(AsyncBody::from(body.to_string()))
            .map_err(|e| e.to_string())?;
        let response = client
            .send(request)
            .await
            .map_err(|error| crate::net::describe_failure(&error))?;
        let status = response.status();
        if let Some(profile) = profile.as_mut() {
            profile.receive(
                &url,
                response
                    .headers()
                    .get_all(http_client::http::header::SET_COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().ok().map(str::to_string)),
                crate::project::now(),
            );
        }
        if follow && status.is_redirection() && hops < MAX_REDIRECTS {
            let location = response
                .headers()
                .get(http_client::http::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            if let Some(location) = location
                && let Some(next) = resolve_redirect(&url, &location)
                && let Some(rewritten) = redirected_request(&raw, &next, status.as_u16())
            {
                raw = rewritten;
                url = next;
                hops += 1;
                continue;
            }
        }
        if response
            .extensions()
            .get::<crate::wire::Downgraded>()
            .is_some()
        {
            downgraded = true;
        }
        let version = match response.version() {
            http_client::http::Version::HTTP_2 => "HTTP/2",
            http_client::http::Version::HTTP_10 => "HTTP/1.0",
            http_client::http::Version::HTTP_11 => "HTTP/1.1",
            http_client::http::Version::HTTP_3 => "HTTP/3",
            _ => "HTTP",
        };
        let mut text = format!(
            "{version} {} {}\n",
            status.as_u16(),
            status.canonical_reason().unwrap_or("")
        );
        for (name, value) in response.headers() {
            text.push_str(name.as_str());
            text.push_str(": ");
            text.push_str(&String::from_utf8_lossy(value.as_bytes()));
            text.push('\n');
        }
        text.push('\n');
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let encoding = header(http_client::http::header::CONTENT_ENCODING);
        let content_type = header(http_client::http::header::CONTENT_TYPE);
        let mut stream = response.into_body().take(MAX_RESPONSE_BYTES + 1);
        let mut bytes = Vec::new();
        stream
            .read_to_end(&mut bytes)
            .await
            .map_err(|e| e.to_string())?;
        let truncated = bytes.len() as u64 > MAX_RESPONSE_BYTES;
        bytes.truncate(MAX_RESPONSE_BYTES as usize);
        let (body_text, mut notes) = crate::codec::readable(
            encoding.as_deref(),
            content_type.as_deref(),
            &bytes,
            MAX_RESPONSE_BYTES as usize,
        );
        if truncated {
            notes.insert(0, "Response truncated at 5 MiB".into());
        }
        if downgraded {
            notes.insert(
                0,
                "Sent as HTTP/1.1: the server did not accept HTTP/2".into(),
            );
        }
        text.push_str(&body_text);
        return Ok::<_, String>((
            text,
            bytes.len(),
            started.elapsed().as_millis(),
            hops,
            notes,
        ));
    }
}

/// The capture log records transport failures without a synthetic response body.
#[allow(clippy::type_complexity)]
pub(crate) fn log_result(
    outcome: &SendResult,
) -> (Option<u16>, String, usize, u64, String, String) {
    match outcome {
        Ok((text, bytes, millis, _, notes)) => (
            status_of(text),
            text.clone(),
            *bytes,
            *millis as u64,
            String::new(),
            notes.join(" · "),
        ),
        Err(error) => (None, String::new(), 0, 0, error.clone(), String::new()),
    }
}
