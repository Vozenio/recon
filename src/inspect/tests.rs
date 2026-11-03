use super::*;
#[test]
fn display_detection_distinguishes_http_start_lines_from_json_and_logs() {
    for raw in [
        "GET / HTTP/1.1\r\nHost: x\r\n\r\n",
        "HTTP/2 202 Accepted\r\n\r\n",
        "M-SEARCH * HTTP/1.1\n\n",
    ] {
        assert!(is_http_message(raw), "{raw:?}");
    }
    for raw in [
        "",
        "GET result from logs",
        "{\"request\":\"GET / HTTP/1.1\"}",
        "HTTP/1.1 failed",
        "body fragment\r\nHTTP/1.1 200 OK",
        "GET / HTTP/1.1 extra",
    ] {
        assert!(!is_http_message(raw), "{raw:?}");
    }
}
fn p(name: &str, value: &str) -> Param {
    Param::new(name, value)
}
const POST_FORM: &str = concat!(
    "POST /api/search?q=hello%20world&lang=zh-CN&tag=caf%C3%A9&empty HTTP/1.1\r\n",
    "Host: example.com\r\n",
    "User-Agent: recon/0.1\r\n",
    "Content-Type: application/x-www-form-urlencoded; charset=utf-8\r\n",
    "Cookie: session=abc123; theme=dark; raw=%2Fnot%2Fdecoded; flag\r\n",
    "Content-Length: 24\r\n",
    "\r\n",
    "name=Ada+Lovelace&age=36"
);
#[test]
fn inspect_realistic_post() {
    let got = inspect(POST_FORM);
    assert_eq!(
        got.query,
        vec![
            p("q", "hello world"),
            p("lang", "zh-CN"),
            p("tag", "café"),
            p("empty", ""),
        ]
    );
    assert_eq!(
        got.headers,
        vec![
            p("Host", "example.com"),
            p("User-Agent", "recon/0.1"),
            p(
                "Content-Type",
                "application/x-www-form-urlencoded; charset=utf-8"
            ),
            p(
                "Cookie",
                "session=abc123; theme=dark; raw=%2Fnot%2Fdecoded; flag"
            ),
            p("Content-Length", "24"),
        ]
    );
    assert_eq!(
        got.cookies,
        vec![
            p("session", "abc123"),
            p("theme", "dark"),
            p("raw", "%2Fnot%2Fdecoded"),
            p("flag", ""),
        ]
    );
    assert_eq!(
        got.body_params,
        vec![p("name", "Ada Lovelace"), p("age", "36")]
    );
}
#[test]
fn inspect_garbage_input() {
    for junk in [
        "",
        "\r\n",
        "\n\n",
        "????",
        "not even close to http",
        "GET",
        ":::::",
        "\u{1F600}\u{1F600}\u{1F600}",
        "GET \u{4F60}\u{597D}?\u{952E}=\u{503C} HTTP/1.1",
    ] {
        let got = inspect(junk);
        let _ = got.headers.len();
    }
    assert_eq!(inspect(""), Inspection::default());
    assert_eq!(inspect("total garbage"), Inspection::default());
    let got = inspect("GET /x?ok=1&bad=%ZZ HTTP/1.1");
    assert_eq!(got.query, vec![p("ok", "1"), p("bad", "%ZZ")]);
    assert!(got.headers.is_empty());
}
#[test]
fn inspect_multibyte_query_and_cookies() {
    let raw = "GET /\u{8DEF}\u{5F84}?\u{952E}=\u{503C}&emoji=\u{1F980} HTTP/1.1\nCookie: \u{7528}\u{6237}=\u{5C0F}\u{660E}\n\n";
    let got = inspect(raw);
    assert_eq!(
        got.query,
        vec![p("\u{952E}", "\u{503C}"), p("emoji", "\u{1F980}")]
    );
    assert_eq!(got.cookies, vec![p("\u{7528}\u{6237}", "\u{5C0F}\u{660E}")]);
}
#[test]
fn inspect_reads_every_split_cookie_field_without_losing_duplicate_names() {
    let raw = concat!(
        "POST /graphql HTTP/2\r\nHost: api.example.test\r\n",
        "cookie: csrf=first; preference=dark\r\n",
        "Cookie: session=second==\r\n",
        "COOKIE: preference=light\r\n\r\n{}"
    );
    let got = inspect(raw);
    assert_eq!(
        got.cookies,
        vec![
            p("csrf", "first"),
            p("preference", "dark"),
            p("session", "second=="),
            p("preference", "light"),
        ]
    );
    assert_eq!(got.headers.len(), 4, "inspection keeps the captured fields");
}
#[test]
fn exporting_http2_to_curl_joins_split_cookie_fields() {
    let raw = "GET / HTTP/2\nHost: example.test\ncookie: csrf=a\nCookie: session=b==\n\n";
    let cmd = to_curl(raw).unwrap();
    assert!(cmd.contains("-H 'cookie: csrf=a; session=b=='"), "{cmd}");
    assert_eq!(cmd.matches("-H ").count(), 1, "{cmd}");
}
#[test]
fn inspect_body_params_require_form_content_type() {
    let json = "POST /x HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\n\r\na=1&b=2";
    assert!(inspect(json).body_params.is_empty());
    let form = "POST /x HTTP/1.1\r\nHost: h\r\ncOnTeNt-TyPe: Application/X-WWW-Form-Urlencoded\r\n\r\na=1&b=2";
    assert_eq!(inspect(form).body_params, vec![p("a", "1"), p("b", "2")]);
    let nope = "POST /x HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded-ish\r\n\r\na=1";
    assert!(inspect(nope).body_params.is_empty());
}
#[test]
fn inspect_no_query_and_no_body() {
    let got = inspect("GET /plain HTTP/1.1\r\nHost: h\r\n\r\n");
    assert!(got.query.is_empty());
    assert!(got.cookies.is_empty());
    assert!(got.body_params.is_empty());
    assert_eq!(got.headers, vec![p("Host", "h")]);
}
#[test]
fn to_curl_get() {
    let raw = "GET /a?b=1 HTTP/1.1\r\nHost: api.test\r\nAccept: */*\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(
        to_curl(raw).unwrap(),
        "curl 'https://api.test/a?b=1' -H 'Accept: */*'"
    );
}
#[test]
fn to_curl_post_json_with_quote() {
    let raw = concat!(
        "POST /v1/msg HTTP/1.1\r\n",
        "Host: h.example\r\n",
        "Content-Type: application/json\r\n",
        "Content-Length: 19\r\n",
        "\r\n",
        "{\"msg\":\"it's ok\"}"
    );
    assert_eq!(
        to_curl(raw).unwrap(),
        "curl -X POST 'https://h.example/v1/msg' \
             -H 'Content-Type: application/json' \
             --data-raw '{\"msg\":\"it'\\''s ok\"}'"
    );
}
#[test]
fn to_curl_absolute_target_wins_over_host() {
    let raw = "DELETE http://other.example/x HTTP/1.1\r\nHost: ignored.example\r\n\r\n";
    assert_eq!(
        to_curl(raw).unwrap(),
        "curl -X DELETE 'http://other.example/x'"
    );
}
#[test]
fn to_curl_errors() {
    assert!(to_curl("").is_err());
    assert!(to_curl("   \r\n\r\n").is_err());
    assert!(to_curl("GET\r\nHost: h\r\n\r\n").is_err());
    let err = to_curl("GET /x HTTP/1.1\r\nAccept: */*\r\n\r\n").unwrap_err();
    assert!(err.contains("Host"), "unhelpful message: {err}");
    assert!(to_curl("GET /x HTTP/1.1\r\nHost:   \r\n\r\n").is_err());
}
#[test]
fn to_curl_multibyte_body_and_headers() {
    let raw = "POST /\u{6295}\u{7A3F} HTTP/1.1\nHost: \u{4F8B}.test\nX-Note: \u{1F680}\n\n\u{4F60}\u{597D}";
    let cmd = to_curl(raw).unwrap();
    assert!(cmd.contains("'https://\u{4F8B}.test/\u{6295}\u{7A3F}'"));
    assert!(cmd.contains("-H 'X-Note: \u{1F680}'"));
    assert!(cmd.ends_with("--data-raw '\u{4F60}\u{597D}'"));
}
#[test]
fn shell_quote_escapes_quotes() {
    assert_eq!(shell_quote("plain"), "'plain'");
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
    assert_eq!(shell_quote("''"), "''\\'''\\'''");
}
#[test]
fn url_encode_basics() {
    assert_eq!(url_encode(""), "");
    assert_eq!(url_encode("aZ09-_.~"), "aZ09-_.~");
    assert_eq!(url_encode("a b"), "a%20b");
    assert_eq!(url_encode("a+b"), "a%2Bb");
    assert_eq!(url_encode("/?&=#"), "%2F%3F%26%3D%23");
    assert_eq!(url_encode("\u{4F60}"), "%E4%BD%A0");
    assert_eq!(url_encode("\u{1F980}"), "%F0%9F%A6%80");
    assert!(url_encode("\u{00FF}").chars().all(|c| !c.is_lowercase()));
}
#[test]
fn url_decode_basics() {
    assert_eq!(url_decode("").unwrap(), "");
    assert_eq!(url_decode("a%20b").unwrap(), "a b");
    assert_eq!(url_decode("a+b").unwrap(), "a b");
    assert_eq!(url_decode("%2b").unwrap(), "+");
    assert_eq!(url_decode("%e4%bd%a0").unwrap(), "\u{4F60}");
    assert_eq!(url_decode("no-escapes").unwrap(), "no-escapes");
}
#[test]
fn url_decode_malformed_returns_none() {
    assert_eq!(url_decode("%"), None);
    assert_eq!(url_decode("%2"), None);
    assert_eq!(url_decode("%ZZ"), None);
    assert_eq!(url_decode("%2G"), None);
    assert_eq!(url_decode("ok%"), None);
    assert_eq!(url_decode("ok%A"), None);
    assert_eq!(url_decode("%FF"), None);
    assert_eq!(url_decode("%E4%BD"), None);
}
#[test]
fn url_round_trip() {
    for s in [
        "",
        "simple",
        "with space",
        "a+b",
        "100%",
        "\u{4F60}\u{597D}，\u{4E16}\u{754C}",
        "\u{1F980}\u{1F600}\u{1F1E8}\u{1F1F3}",
        "mixed \u{4F60} + \u{1F680} / ?&=",
        "tabs\tand\nnewlines\r",
        "\u{0}\u{1}\u{7F}",
    ] {
        let enc = url_encode(s);
        assert!(
            !enc.contains('+'),
            "encoder must not emit a bare '+': {enc}"
        );
        assert_eq!(url_decode(&enc).as_deref(), Some(s), "round trip for {s:?}");
    }
}
#[test]
fn base64_known_vectors() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
    assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
}
#[test]
fn base64_round_trip_lengths() {
    for n in 0..=16usize {
        let bytes: Vec<u8> = (0..n)
            .map(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
            .collect();
        let enc = base64_encode(&bytes);
        assert_eq!(enc.len() % 4, 0, "padded output must be a multiple of 4");
        assert_eq!(base64_decode(&enc).as_deref(), Some(&bytes[..]));
    }
    let all: Vec<u8> = (0..=255u8).collect();
    assert_eq!(base64_decode(&base64_encode(&all)).unwrap(), all);
}
#[test]
fn base64_decode_accepts_url_safe_and_unpadded() {
    let bytes = [0xfb_u8, 0xff, 0xbe, 0x3f];
    let std = base64_encode(&bytes);
    assert!(std.contains('+') || std.contains('/'), "want a +/ in {std}");
    let url_safe: String = std
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    assert_eq!(base64_decode(&url_safe).unwrap(), bytes);
    let unpadded = url_safe.trim_end_matches('=');
    assert_eq!(base64_decode(unpadded).unwrap(), bytes);
    assert_eq!(base64_decode("Zm9vYmE").unwrap(), b"fooba");
    assert_eq!(base64_decode("Zg").unwrap(), b"f");
    assert_eq!(base64_decode("Zm9v\r\nYmFy").unwrap(), b"foobar");
}
#[test]
fn base64_decode_rejects_bad_input() {
    assert_eq!(base64_decode("Zg==="), None);
    assert_eq!(base64_decode("Z"), None);
    assert_eq!(base64_decode("Zm9vYmFyZ"), None);
    assert_eq!(base64_decode("****"), None);
    assert_eq!(base64_decode("Zm=9v"), None);
    assert_eq!(base64_decode("\u{4F60}\u{597D}"), None);
}
#[test]
fn html_encode_basics() {
    assert_eq!(html_encode(""), "");
    assert_eq!(
        html_encode("plain \u{4F60} \u{1F980}"),
        "plain \u{4F60} \u{1F980}"
    );
    assert_eq!(
        html_encode("<a href=\"x\">it's & so</a>"),
        "&lt;a href=&quot;x&quot;&gt;it&#39;s &amp; so&lt;/a&gt;"
    );
}
#[test]
fn html_decode_basics() {
    assert_eq!(html_decode("nothing to do"), "nothing to do");
    assert_eq!(
        html_decode("&amp;&lt;&gt;&quot;&#39;&#x27;&apos;"),
        "&<>\"'''"
    );
    assert_eq!(html_decode("&#65;&#x41;&#X41;"), "AAA");
    assert_eq!(html_decode("&#128512;"), "\u{1F600}");
    assert_eq!(html_decode("&#x1F680;"), "\u{1F680}");
    assert_eq!(html_decode("&bogus;"), "&bogus;");
    assert_eq!(html_decode("&copy; &eacute;"), "© é");
    assert_eq!(html_decode("a & b"), "a & b");
    assert_eq!(html_decode("&"), "&");
    assert_eq!(html_decode("&;"), "&;");
    assert_eq!(html_decode("&#;"), "&#;");
    assert_eq!(html_decode("&#xZZ;"), "&#xZZ;");
    assert_eq!(html_decode("&#99999999999999;"), "&#99999999999999;");
    assert_eq!(html_decode("&#xD800;"), "&#xD800;");
    assert_eq!(html_decode("&#\u{4F60};"), "&#\u{4F60};");
}
#[test]
fn html_round_trip() {
    for s in [
        "",
        "plain",
        "<script>alert('x' & \"y\")</script>",
        "already &amp; encoded",
        "\u{4F60}\u{597D} <b>\u{1F980}</b>",
        "&&&<<<'''",
    ] {
        assert_eq!(html_decode(&html_encode(s)), s, "round trip for {s:?}");
    }
}
#[test]
fn content_length_rewritten_in_place_crlf() {
    let raw = "POST / HTTP/1.1\r\ncontent-length: 999\r\nHost: x\r\n\r\nabcde";
    assert_eq!(
        with_content_length(raw),
        "POST / HTTP/1.1\r\ncontent-length: 5\r\nHost: x\r\n\r\nabcde"
    );
}
#[test]
fn content_length_inserted_as_last_header_lf() {
    let raw = "POST / HTTP/1.1\nHost: x\nAccept: */*\n\nabc";
    assert_eq!(
        with_content_length(raw),
        "POST / HTTP/1.1\nHost: x\nAccept: */*\nContent-Length: 3\n\nabc"
    );
}
#[test]
fn content_length_removed_when_body_empty() {
    let raw = "GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nAccept: */*\r\n\r\n";
    assert_eq!(
        with_content_length(raw),
        "GET / HTTP/1.1\r\nHost: x\r\nAccept: */*\r\n\r\n"
    );
    assert_eq!(with_content_length("GET / HTTP/1.1"), "GET / HTTP/1.1");
}
#[test]
fn content_length_counts_utf8_bytes() {
    let raw = "POST / HTTP/1.1\r\nHost: x\r\n\r\n\u{540D}\u{524D}=\u{5024}";
    let out = with_content_length(raw);
    assert!(out.contains("Content-Length: 10"), "got {out:?}");
}
#[test]
fn content_length_collapses_duplicates() {
    let raw = "POST / HTTP/1.1\r\nContent-Length: 1\r\nHost: x\r\nContent-Length: 2\r\n\r\nabcd";
    assert_eq!(
        with_content_length(raw),
        "POST / HTTP/1.1\r\nContent-Length: 4\r\nHost: x\r\n\r\nabcd"
    );
}
#[test]
fn remove_header_works_and_is_a_noop_when_absent() {
    let raw = "GET / HTTP/1.1\r\nHost: x\r\nX-Drop: 1\r\nAccept: */*\r\n\r\nbody";
    assert_eq!(
        remove_header(raw, "x-drop"),
        "GET / HTTP/1.1\r\nHost: x\r\nAccept: */*\r\n\r\nbody"
    );
    assert_eq!(remove_header(raw, "Nope"), raw);
    assert_eq!(remove_header("", "Nope"), "");
    let abs = "GET http://x/y HTTP/1.1\r\nHost: x\r\n\r\n";
    assert_eq!(remove_header(abs, "GET http"), abs);
}
#[test]
fn header_edits_survive_round_trip_through_inspect() {
    let edited = set_header(POST_FORM, "Cookie", "session=zzz");
    let got = inspect(&edited);
    assert_eq!(got.cookies, vec![p("session", "zzz")]);
    let names: Vec<&str> = got.headers.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Host",
            "User-Agent",
            "Content-Type",
            "Cookie",
            "Content-Length"
        ]
    );
}
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
}
#[test]
fn get_becomes_a_form_post_carrying_its_query() {
    let out = change_method("GET /search?q=a%20b&p=2 HTTP/2\r\nHost: ex.com\r\n\r\n")
        .expect("GET converts");
    assert!(out.starts_with("POST /search HTTP/2"), "{out}");
    assert!(out.ends_with("q=a%20b&p=2"), "{out}");
    assert_eq!(out.matches("\r\n").count(), 5, "CRLF must survive: {out:?}");
}
#[test]
fn method_swap_round_trips() {
    let get = "GET /search?q=a+b&p=2 HTTP/2\r\nHost: ex.com\r\n\r\n";
    let post = change_method(get).expect("to POST");
    assert!(post.starts_with("POST /search HTTP/2"), "{post}");
    assert!(post.contains("Content-Type: application/x-www-form-urlencoded"));
    assert!(post.contains("Content-Length: 9"), "{post}");
    assert!(post.ends_with("q=a+b&p=2"), "{post}");
    assert!(post.contains("\r\n"), "line endings must be preserved");
    let back = change_method(&post).expect("back to GET");
    assert!(back.starts_with("GET /search?q=a+b&p=2 HTTP/2"), "{back}");
    assert!(!back.contains("Content-Type"));
    assert!(!back.contains("Content-Length"));
}
#[test]
fn a_json_body_is_preserved_when_switching_to_get() {
    let raw = "POST /a HTTP/2\nHost: ex\nContent-Type: application/json\n\n{\"k\":1}";
    let changed = change_method(raw).expect("changes method");
    assert!(changed.starts_with("GET /a HTTP/2"), "{changed}");
    assert!(
        changed.contains("Content-Type: application/json"),
        "{changed}"
    );
    assert!(changed.ends_with("{\"k\":1}"), "{changed}");
}
#[test]
fn a_get_with_a_body_is_preserved_when_switching_to_post() {
    let changed = change_method("GET /a HTTP/2\nHost: ex\n\nstray").expect("changes method");
    assert!(changed.starts_with("POST /a HTTP/2"), "{changed}");
    assert!(changed.ends_with("stray"), "{changed}");
}
#[test]
fn method_swap_handles_a_path_less_target() {
    let out = change_method("GET ?a=1 HTTP/1.1\r\nHost: h\r\n\r\n").expect("converts");
    assert!(out.starts_with("POST / HTTP/1.1\r\n"), "{out:?}");
    let back = change_method(&out).expect("converts back");
    assert!(back.starts_with("GET /?a=1 HTTP/1.1\r\n"), "{back:?}");
}
#[test]
fn method_swap_drops_the_fragment_rather_than_sending_it() {
    let out = change_method("GET /a?b=1#frag HTTP/1.1\nHost: h\n\n").expect("converts");
    assert!(out.ends_with("b=1"), "a fragment is never sent: {out:?}");
    assert!(out.contains("Content-Length: 3"), "{out:?}");
}
#[test]
fn method_swap_keeps_empty_pairs() {
    let post = "POST /a HTTP/1.1\nHost: h\nContent-Type: application/x-www-form-urlencoded\nContent-Length: 7\n\nx=1&&y=2";
    let get = change_method(post).expect("converts");
    assert!(get.starts_with("GET /a?x=1&&y=2 HTTP/1.1"), "{get:?}");
}
#[test]
fn method_swap_leaves_a_foreign_content_type_alone() {
    let get = "GET /a?x=1 HTTP/1.1\nHost: h\nContent-Type: text/plain\n\n";
    let post = change_method(get).expect("converts");
    assert!(post.contains("application/x-www-form-urlencoded"));
    let back = change_method(&post).expect("converts back");
    assert!(
        !back.contains("Content-Type"),
        "the form type goes: {back:?}"
    );
}
#[test]
fn method_swap_keeps_the_message_well_formed() {
    let get = "GET /a?x=1 HTTP/1.1\r\nHost: h\r\n\r\n";
    let post = change_method(get).expect("converts");
    let back = change_method(&post).expect("converts back");
    assert!(
        back.ends_with("\r\n\r\n"),
        "the blank line must survive: {back:?}"
    );
    assert_eq!(back, get, "the round trip is an identity here");
}
#[test]
fn method_swap_never_panics_on_junk() {
    for raw in [
        "",
        "\n",
        "GET",
        "GET /",
        "???",
        "POST /a HTTP/2\n\n&&&=",
        "键 值",
    ] {
        let _ = change_method(raw);
    }
}
#[test]
fn never_panics_on_arbitrary_input() {
    const POOL: &[&str] = &[
        "a",
        "Z",
        "0",
        " ",
        "\t",
        "\r",
        "\n",
        ":",
        "?",
        "&",
        "=",
        "%",
        "+",
        ";",
        "/",
        "'",
        "\"",
        "<",
        ">",
        "#",
        "\u{4F60}",
        "\u{597D}",
        "\u{1F980}",
        "\u{1F1E8}\u{1F1F3}",
        "\u{00E9}",
        "\u{0}",
        "\u{7F}",
        "HTTP/1.1",
        "GET",
        "POST",
        "Host",
        "Content-Length",
        "Cookie",
        "Content-Type",
        "application/x-www-form-urlencoded",
        "&amp;",
        "&#x",
        "%E4",
        "%FF",
        "==",
        "\u{2028}",
    ];
    let mut rng = Lcg(0x5EED_1234_ABCD_0001);
    for _ in 0..4000 {
        let len = (rng.next() % 24) as usize;
        let mut s = String::new();
        for _ in 0..len {
            s.push_str(POOL[(rng.next() as usize) % POOL.len()]);
        }
        let _ = inspect(&s);
        let _ = to_curl(&s);
        let _ = url_encode(&s);
        let _ = url_decode(&s);
        let _ = base64_encode(s.as_bytes());
        let _ = base64_decode(&s);
        let _ = html_encode(&s);
        let _ = html_decode(&s);
        let _ = with_content_length(&s);
        let _ = set_header(&s, "X-Fuzz", &s);
        let _ = remove_header(&s, "X-Fuzz");
        assert_eq!(url_decode(&url_encode(&s)).as_deref(), Some(s.as_str()));
        assert_eq!(html_decode(&html_encode(&s)), s);
        assert_eq!(
            base64_decode(&base64_encode(s.as_bytes())).as_deref(),
            Some(s.as_bytes())
        );
    }
}
#[test]
fn header_edits_are_idempotent_under_fuzz() {
    let mut rng = Lcg(0xC0FF_EE00_1234_5678);
    for _ in 0..500 {
        let n = (rng.next() % 5) as usize;
        let eol = if rng.next().is_multiple_of(2) {
            "\r\n"
        } else {
            "\n"
        };
        let mut raw = String::from("POST /p?x=1 HTTP/1.1");
        for i in 0..n {
            raw.push_str(eol);
            raw.push_str(&format!("X-{i}: v{i}"));
        }
        if !rng.next().is_multiple_of(3) {
            raw.push_str(eol);
            raw.push_str(eol);
            raw.push_str("body\u{4F60}");
        }
        let once = set_header(&raw, "X-Token", "abc");
        let twice = set_header(&once, "x-token", "abc");
        assert_eq!(once, twice, "set_header must be idempotent: {raw:?}");
        let stripped = remove_header(&once, "X-TOKEN");
        assert_eq!(stripped, raw, "remove_header must undo set_header: {raw:?}");
        let sized = with_content_length(&raw);
        assert_eq!(sized, with_content_length(&sized));
    }
}
#[test]
fn add_header_appends_after_the_last_header() {
    let raw = "POST /s HTTP/1.1\r\nHost: example.com\r\nContent-Length: 4\r\n\r\nbody";
    assert_eq!(
        add_header(raw, "X-New", "1"),
        "POST /s HTTP/1.1\r\nHost: example.com\r\nContent-Length: 4\r\nX-New: 1\r\n\r\nbody"
    );
    let lf = "GET / HTTP/2\nHost: h\n\n";
    assert_eq!(add_header(lf, "A", "b"), "GET / HTTP/2\nHost: h\nA: b\n\n");
    assert_eq!(add_header("GET / HTTP/2", "A", "b"), "GET / HTTP/2\nA: b");
}
#[test]
fn add_header_leaves_a_request_without_a_request_line_alone() {
    for junk in ["", "\n", "GET", "  ", "\u{1F980}"] {
        assert_eq!(add_header(junk, "A", "b"), junk, "{junk:?}");
    }
}
#[test]
fn request_line_reads_and_writes_the_first_line() {
    let raw = "GET /a?b=1#frag HTTP/1.1\r\nHost: h\r\n\r\n";
    assert_eq!(
        request_line(raw),
        Some(("GET".into(), "/a?b=1#frag".into()))
    );
    assert_eq!(
        set_request_line(raw, "POST", "/c?d=2#other"),
        "POST /c?d=2#other HTTP/1.1\r\nHost: h\r\n\r\n"
    );
    let abs = "DELETE http://x.test/y?z=1 HTTP/2\nHost: h\n\n";
    assert_eq!(
        request_line(abs),
        Some(("DELETE".into(), "http://x.test/y?z=1".into()))
    );
    assert_eq!(
        set_request_line(abs, "GET", "http://x.test/y"),
        "GET http://x.test/y HTTP/2\nHost: h\n\n"
    );
    assert_eq!(
        set_request_line("GET /a\nHost: h", "PUT", "/b"),
        "PUT /b\nHost: h"
    );
    assert_eq!(
        set_request_line("GET   /a   HTTP/1.1", "PUT", "/b"),
        "PUT /b HTTP/1.1"
    );
    assert_eq!(
        set_request_line("GET /a HTTP/1.1", "PUT", "  "),
        "PUT / HTTP/1.1"
    );
    assert_eq!(set_request_line(raw, "", "/x"), raw);
    assert_eq!(set_request_line(raw, "GE T", "/x"), raw);
    assert_eq!(set_request_line(raw, "GET\t", "/x"), raw);
    for junk in ["", "\n", "???", "GET", "  ", "\u{1F980}"] {
        assert_eq!(set_request_line(junk, "GET", "/x"), junk, "{junk:?}");
        assert_eq!(request_line(junk), None, "{junk:?}");
    }
    assert_eq!(
        request_line("\u{4F60} \u{8DEF}\u{5F84} HTTP/1.1"),
        Some(("\u{4F60}".into(), "\u{8DEF}\u{5F84}".into()))
    );
}
#[test]
fn from_curl_builds_a_get_with_host_and_path() {
    let raw = from_curl("curl 'https://api.example.com/v1/me?verbose=1'").unwrap();
    assert!(raw.starts_with("GET /v1/me?verbose=1 HTTP/1.1\n"), "{raw}");
    assert!(raw.contains("\nHost: api.example.com\n"), "{raw}");
}
#[test]
fn from_curl_reads_method_headers_and_body() {
    let raw = from_curl(
        "curl -X POST https://api.example.com/login -H 'Content-Type: application/json' -d '{\"u\":1}'",
    )
    .unwrap();
    assert!(raw.starts_with("POST /login HTTP/1.1\n"), "{raw}");
    assert!(raw.contains("\nContent-Type: application/json\n"));
    assert!(raw.contains("\nContent-Length: 7\n"), "{raw}");
    assert!(raw.ends_with("{\"u\":1}"));
}
#[test]
fn from_curl_defaults_to_post_and_form_type_when_data_is_present() {
    let raw = from_curl("curl https://x.test/a -d name=bob -d age=3").unwrap();
    assert!(raw.starts_with("POST /a HTTP/1.1\n"), "{raw}");
    assert!(raw.contains("Content-Type: application/x-www-form-urlencoded"));
    assert!(raw.ends_with("name=bob&age=3"), "{raw}");
}
#[test]
fn from_curl_sends_data_as_query_with_dash_g() {
    let raw = from_curl("curl -G https://x.test/search -d q=hello -d n=2").unwrap();
    assert!(
        raw.starts_with("GET /search?q=hello&n=2 HTTP/1.1\n"),
        "{raw}"
    );
    assert!(!raw.contains("\n\n"), "a -G request has no body: {raw}");
}
#[test]
fn from_curl_turns_user_into_basic_auth_and_agent_into_a_header() {
    let raw = from_curl("curl https://x.test/ -u alice:secret -A recon/1").unwrap();
    assert!(
        raw.contains("\nAuthorization: Basic YWxpY2U6c2VjcmV0\n"),
        "{raw}"
    );
    assert!(raw.contains("\nUser-Agent: recon/1\n"), "{raw}");
}
#[test]
fn from_curl_needs_a_url() {
    assert!(from_curl("curl -X GET").is_err());
}
#[test]
fn from_curl_ignores_switches_it_does_not_model() {
    let raw = from_curl("curl -sSL -k --compressed https://x.test/y").unwrap();
    assert!(raw.starts_with("GET /y HTTP/1.1\n"), "{raw}");
}

#[test]
fn curl_keeps_get_body_and_independent_http_destination() {
    let raw = "GET /echo HTTP/1.1\r\nHost: virtual.example\r\n\r\nhello";
    let target = crate::net::Target {
        host: "127.0.0.1".into(),
        port: 18947,
        tls: false,
    };
    let command = to_curl_with_target(raw, &target).unwrap();
    assert!(command.contains("-X GET"));
    assert!(command.contains("'http://127.0.0.1:18947/echo'"));
    assert!(command.contains("-H 'Host: virtual.example'"));
    assert!(command.contains("--data-raw 'hello'"));
    assert!(to_curl(raw).unwrap().contains("-X GET"));
}

#[test]
fn a_chunked_request_keeps_its_framing_when_the_length_is_updated() {
    let raw =
        "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n";
    assert_eq!(with_content_length(raw), raw);
}
