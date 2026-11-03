use super::*;
#[test]
#[ignore = "measures multi-megabyte JSON formatting; run explicitly with --ignored --nocapture"]
fn large_json_pretty_preserves_unicode_and_values() {
    let row = serde_json::json!({"name": "研发组织 · 0 O o 1 I l", "padding": "x".repeat(128)});
    let expected = serde_json::Value::Array(vec![row; 32_000]);
    let raw = serde_json::to_string(&expected).unwrap();
    assert!(raw.len() > 5 * 1024 * 1024);
    let started = std::time::Instant::now();
    let shown = pretty_body(&raw, Some("application/json")).unwrap();
    println!("{} bytes JSON: pretty {:?}", raw.len(), started.elapsed());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&shown).unwrap(),
        expected
    );
}
fn assert_boundaries(line: &str, spans: &[(Range<usize>, Token)]) {
    let mut last = 0usize;
    for (r, _) in spans {
        assert!(r.start <= r.end, "range inverted in {line:?}: {r:?}");
        assert!(r.start >= last, "ranges not ascending in {line:?}: {r:?}");
        assert!(
            line.is_char_boundary(r.start),
            "start {} not a char boundary in {line:?}",
            r.start
        );
        assert!(
            line.is_char_boundary(r.end),
            "end {} not a char boundary in {line:?}",
            r.end
        );
        assert!(r.end <= line.len(), "range past end in {line:?}");
        last = r.end;
    }
}
#[test]
fn split_message_crlf() {
    let raw = "GET / HTTP/1.1\r\nHost: a\r\n\r\nbody here";
    let (head, body) = split_message(raw);
    assert_eq!(head, "GET / HTTP/1.1\r\nHost: a");
    assert_eq!(body, "body here");
}
#[test]
fn split_message_lf() {
    let raw = "GET / HTTP/1.1\nHost: a\n\n{\"a\":1}";
    let (head, body) = split_message(raw);
    assert_eq!(head, "GET / HTTP/1.1\nHost: a");
    assert_eq!(body, "{\"a\":1}");
}
#[test]
fn split_message_no_body() {
    let raw = "GET / HTTP/1.1\r\nHost: a\r\n";
    let (head, body) = split_message(raw);
    assert_eq!(head, raw);
    assert_eq!(body, "");
    let (h2, b2) = split_message("");
    assert_eq!(h2, "");
    assert_eq!(b2, "");
}
#[test]
fn split_message_prefers_earliest_separator() {
    let raw = "A\n\nB\r\n\r\nC";
    let (head, body) = split_message(raw);
    assert_eq!(head, "A");
    assert_eq!(body, "B\r\n\r\nC");
}
#[test]
fn replacing_the_head_keeps_the_separator_and_body_bytes() {
    let raw = "GET / HTTP/1.1\r\nHost: a\r\n\r\n{\"a\":1}";
    assert_eq!(
        replace_head(raw, "POST / HTTP/1.1\r\nHost: b"),
        "POST / HTTP/1.1\r\nHost: b\r\n\r\n{\"a\":1}"
    );
    assert_eq!(
        replace_head("GET / HTTP/1.1\n", "GET /x HTTP/1.1\n"),
        "GET /x HTTP/1.1\n"
    );
}
#[test]
fn joining_request_cookies_preserves_values_other_fields_and_body() {
    for eol in ["\n", "\r\n"] {
        let raw = [
            "POST /graphql HTTP/2",
            "Host: example.test",
            "Cookie: csrf=a; pref=x",
            "X-Repeat: first",
            "cookie: session=b==",
            "X-Repeat: second",
            "Set-Cookie: one=1",
            "Set-Cookie: two=2",
            "COOKIE: pref=y",
            "",
            "",
        ]
        .join(eol)
            + "cookie: body=untouched\r\n\n{}";
        let expected = [
            "POST /graphql HTTP/2",
            "Host: example.test",
            "Cookie: csrf=a; pref=x; session=b==; pref=y",
            "X-Repeat: first",
            "X-Repeat: second",
            "Set-Cookie: one=1",
            "Set-Cookie: two=2",
            "",
            "",
        ]
        .join(eol)
            + "cookie: body=untouched\r\n\n{}";
        assert_eq!(join_request_cookies(&raw), expected);
    }
    let raw = "GET / HTTP/2\nHost: h\nCookie: single=a\n";
    assert_eq!(join_request_cookies(raw), raw);
    let raw = "GET / HTTP/2\r\nCookie: a=1\r\nCookie: b=2\r\n";
    assert_eq!(
        join_request_cookies(raw),
        "GET / HTTP/2\r\nCookie: a=1; b=2\r\n"
    );
}
#[test]
fn replacing_the_body_keeps_the_head_bytes() {
    let raw = "POST / HTTP/1.1\r\nHost: a\r\n\r\nold";
    assert_eq!(
        replace_body(raw, "new"),
        "POST / HTTP/1.1\r\nHost: a\r\n\r\nnew"
    );
    assert_eq!(
        replace_body("GET / HTTP/1.1\nHost: a\n", ""),
        "GET / HTTP/1.1\nHost: a\n"
    );
    assert_eq!(
        replace_body("GET / HTTP/1.1\nHost: a\n", "x=1"),
        "GET / HTTP/1.1\nHost: a\n\nx=1"
    );
    assert_eq!(
        replace_body("GET / HTTP/1.1\r\nHost: a", "x=1"),
        "GET / HTTP/1.1\r\nHost: a\r\n\r\nx=1"
    );
}
#[test]
fn split_message_empty_body_after_separator() {
    let (head, body) = split_message("HTTP/1.1 204 No Content\r\n\r\n");
    assert_eq!(head, "HTTP/1.1 204 No Content");
    assert_eq!(body, "");
}
#[test]
fn header_value_is_case_insensitive() {
    let raw = "GET / HTTP/1.1\r\nContent-Type: application/json; charset=utf-8\r\nX-A: 1\r\n\r\n{}";
    assert_eq!(
        header_value(raw, "content-type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(
        header_value(raw, "CONTENT-TYPE"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(header_value(raw, "x-a"), Some("1"));
    assert_eq!(header_value(raw, "missing"), None);
}
#[test]
fn header_value_ignores_request_line_and_body() {
    let raw = "GET http://example.com:8080/p HTTP/1.1\nHost: example.com\n\nHost: not-a-header";
    assert_eq!(header_value(raw, "GET http"), None);
    assert_eq!(header_value(raw, "host"), Some("example.com"));
}
#[test]
fn header_value_on_headers_only_blob() {
    let raw = "Content-Length: 12\r\nServer: nginx";
    assert_eq!(header_value(raw, "content-length"), Some("12"));
}
#[test]
fn header_value_empty_value() {
    let raw = "HTTP/1.1 200 OK\r\nX-Empty:\r\n\r\n";
    assert_eq!(header_value(raw, "x-empty"), Some(""));
}
#[test]
fn pretty_json_basic_shape() {
    let out = pretty_json(r#"{"b":1,"a":[1,2],"c":{"d":null}}"#).unwrap();
    assert_eq!(
        out,
        "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2\n  ],\n  \"c\": {\n    \"d\": null\n  }\n}"
    );
}
#[test]
fn pretty_json_preserves_key_order() {
    let out = pretty_json(r#"{"z":1,"m":2,"a":3}"#).unwrap();
    let zi = out.find("\"z\"").unwrap();
    let mi = out.find("\"m\"").unwrap();
    let ai = out.find("\"a\"").unwrap();
    assert!(zi < mi && mi < ai);
}
#[test]
fn pretty_json_keeps_duplicate_keys() {
    let out = pretty_json(r#"{"a":1,"a":2}"#).unwrap();
    assert_eq!(out, "{\n  \"a\": 1,\n  \"a\": 2\n}");
    assert_eq!(out.matches("\"a\":").count(), 2);
}
#[test]
fn pretty_json_empty_containers_stay_inline() {
    assert_eq!(pretty_json("{}").unwrap(), "{}");
    assert_eq!(pretty_json("[]").unwrap(), "[]");
    assert_eq!(
        pretty_json(r#"{"a":{},"b":[]}"#).unwrap(),
        "{\n  \"a\": {},\n  \"b\": []\n}"
    );
}
#[test]
fn json_round_trip_pretty_then_minify() {
    let cases = [
        r#"{"a":1,"b":[true,false,null],"c":{"d":"e"}}"#,
        r#"[1,2,[3,[4,[5]]]]"#,
        r#"{"n":-1.5e+10,"m":0,"z":1E-3}"#,
        r#"{"s":"line\nbreak \"quoted\" \\ \u00e9"}"#,
        r#"[]"#,
        r#"{}"#,
        r#""bare string""#,
        r#"42"#,
        r#"true"#,
        r#"null"#,
    ];
    for case in cases {
        let pretty = pretty_json(case).unwrap();
        let a = minify_json(&pretty).unwrap();
        let b = minify_json(case).unwrap();
        assert_eq!(a, b, "round trip mismatch for {case}");
    }
}
#[test]
fn minify_json_collapses_whitespace() {
    let input = "{\n  \"a\" : [ 1 , 2 ] ,\n  \"b\": \"x\"\n}";
    assert_eq!(minify_json(input).unwrap(), r#"{"a":[1,2],"b":"x"}"#);
}
#[test]
fn json_escape_round_trip() {
    let input = r#"{"k":"a\"b\\c\/d\be\ff\ng\rh\ti"}"#;
    let min = minify_json(input).unwrap();
    assert_eq!(min, "{\"k\":\"a\\\"b\\\\c/d\\be\\ff\\ng\\rh\\ti\"}");
    assert_eq!(minify_json(&min).unwrap(), min);
}
#[test]
fn json_control_char_uses_u_escape() {
    let min = minify_json(r#"{"k":"\u0001\u001f"}"#).unwrap();
    assert_eq!(min, "{\"k\":\"\\u0001\\u001f\"}");
}
#[test]
fn json_surrogate_pairs() {
    let min = minify_json(r#"{"e":"\ud83d\ude00"}"#).unwrap();
    assert_eq!(min, "{\"e\":\"😀\"}");
    assert!(!min.contains("\\u"));
    assert_eq!(minify_json(r#"{"e":"\ud83d"}"#), None);
    assert_eq!(minify_json(r#"{"e":"\udc00"}"#), None);
    assert_eq!(minify_json(r#"{"e":"\ud83dx"}"#), None);
}
#[test]
fn json_unicode_content_is_preserved() {
    let input = r#"{"名前":"日本語","emoji":"🎉🚀"}"#;
    assert_eq!(minify_json(input).unwrap(), input);
    let pretty = pretty_json(input).unwrap();
    assert!(pretty.contains("\"名前\": \"日本語\""));
}
#[test]
fn json_numbers_keep_their_literal() {
    let input = r#"[0,-0,1.5,1e10,1E+10,-2.25e-3,123456789012345678901234567890]"#;
    assert_eq!(minify_json(input).unwrap(), input);
}
#[test]
fn json_keeps_nested_duplicates_and_literals_without_interpreting_special_keys() {
    let input = r#"{"a":{"x":1E+999999,"x":-0},"a":[{},[],"},:[\\\""],"$serde_json::private::RawValue":1e-999999}"#;
    assert_eq!(minify_json(input).as_deref(), Some(input));
    assert_eq!(
        minify_json(&pretty_json(input).unwrap()).as_deref(),
        Some(input)
    );
    for invalid in [
        r#"{"\ud800":0}"#,
        r#"{"a":["\udc00"]}"#,
        r#"{"a":1,}"#,
        r#"[0,]"#,
        "[1\u{a0},2]",
    ] {
        assert_eq!(pretty_json(invalid), None, "{invalid:?}");
        assert_eq!(minify_json(invalid), None, "{invalid:?}");
    }
}
#[test]
fn invalid_json_returns_none() {
    let bad = [
        "",
        "   ",
        "{",
        "}",
        "[1,]",
        "{\"a\":}",
        "{\"a\" 1}",
        "{a:1}",
        "{'a':1}",
        "nul",
        "truex",
        "01",
        "1.",
        "1e",
        "+1",
        ".5",
        "\"unterminated",
        "{\"a\":1} trailing",
        "[1,2]]",
        "{\"a\":\"raw\tcontrol\"}",
        "{\"a\":\"\\q\"}",
    ];
    for case in bad {
        assert_eq!(pretty_json(case), None, "expected None for {case:?}");
        assert_eq!(minify_json(case), None, "expected None for {case:?}");
    }
}
#[test]
fn json_depth_guard() {
    let deep_ok = format!("{}{}", "[".repeat(200), "]".repeat(200));
    assert!(minify_json(&deep_ok).is_some());
    for (levels, leaf, accepted) in [
        (256, "0", true),
        (257, "0", false),
        (257, "", true),
        (258, "", false),
    ] {
        let input = format!("{}{leaf}{}", "[".repeat(levels), "]".repeat(levels));
        assert_eq!(
            minify_json(&input).is_some(),
            accepted,
            "{levels}, {leaf:?}"
        );
        assert_eq!(
            pretty_json(&input).is_some(),
            accepted,
            "{levels}, {leaf:?}"
        );
    }
    let too_deep = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
    assert_eq!(minify_json(&too_deep), None);
}
#[test]
fn json_accepts_leading_and_trailing_whitespace() {
    assert_eq!(minify_json("  \n\t{\"a\":1}\r\n ").unwrap(), r#"{"a":1}"#);
}
#[test]
fn pretty_xml_indents_nested_elements() {
    let out = pretty_xml("<root><a>x</a><b><c>y</c></b></root>").unwrap();
    assert_eq!(
        out,
        "<root>\n  <a>x</a>\n  <b>\n    <c>y</c>\n  </b>\n</root>"
    );
}
#[test]
fn pretty_xml_keeps_short_text_inline() {
    let out = pretty_xml("<a>\n   hello\n</a>").unwrap();
    assert_eq!(out, "<a>hello</a>");
}
#[test]
fn pretty_xml_empty_element() {
    assert_eq!(pretty_xml("<a></a>").unwrap(), "<a></a>");
    assert_eq!(pretty_xml("<a/>").unwrap(), "<a/>");
}
#[test]
fn pretty_xml_handles_declaration_comment_and_void() {
    let out = pretty_xml(
        "<?xml version=\"1.0\"?><!-- note --><html><head><meta charset=\"utf-8\"><br></head></html>",
    )
    .unwrap();
    assert_eq!(
        out,
        "<?xml version=\"1.0\"?>\n<!-- note -->\n<html>\n  <head>\n    <meta charset=\"utf-8\">\n    <br>\n  </head>\n</html>"
    );
}
#[test]
fn pretty_xml_attribute_with_angle_bracket() {
    let out = pretty_xml("<a title=\"a > b\"><b>1</b></a>").unwrap();
    assert_eq!(out, "<a title=\"a > b\">\n  <b>1</b>\n</a>");
    let single = pretty_xml("<a title='x > y'/>").unwrap();
    assert_eq!(single, "<a title='x > y'/>");
}
#[test]
fn pretty_xml_cdata_keeps_its_contents_verbatim() {
    let out = pretty_xml("<doc><![CDATA[if (a < b && c > d) {}]]></doc>").unwrap();
    assert_eq!(out, "<doc>\n  <![CDATA[if (a < b && c > d) {}]]>\n</doc>");
}
#[test]
fn pretty_xml_script_body_is_raw_text() {
    let out = pretty_xml("<div><script>if (a < b) f(x&y);</script></div>").unwrap();
    assert!(out.contains("<script>"), "{out}");
    assert!(out.contains("</script>"), "{out}");
    assert!(out.contains("if (a < b) f(x&y);"), "{out}");
    assert!(!out.contains("<b) f"), "{out}");
}
#[test]
fn pretty_xml_long_text_goes_on_its_own_line() {
    let long = "x".repeat(120);
    let out = pretty_xml(&format!("<a>{long}</a>")).unwrap();
    assert_eq!(out, format!("<a>\n  {long}\n</a>"));
}
#[test]
fn pretty_xml_rejects_non_markup() {
    assert_eq!(pretty_xml("hello"), None);
    assert_eq!(pretty_xml("{\"a\":1}"), None);
    assert_eq!(pretty_xml(""), None);
    assert_eq!(pretty_xml("<unterminated"), None);
}
#[test]
fn pretty_xml_unicode_text() {
    let out = pretty_xml("<p>日本語 🎉</p>").unwrap();
    assert_eq!(out, "<p>日本語 🎉</p>");
}
#[test]
fn pretty_body_uses_content_type() {
    let out = pretty_body(r#"{"a":1}"#, Some("application/json; charset=utf-8")).unwrap();
    assert_eq!(out, "{\n  \"a\": 1\n}");
    let out = pretty_body("<a><b>1</b></a>", Some("text/html")).unwrap();
    assert_eq!(out, "<a>\n  <b>1</b>\n</a>");
}
#[test]
fn pretty_body_sniffs_without_hint() {
    assert_eq!(pretty_body(r#"[1,2]"#, None).unwrap(), "[\n  1,\n  2\n]");
    assert_eq!(
        pretty_body("  <a><b/></a>", Some("text/plain")).unwrap(),
        "<a>\n  <b/>\n</a>"
    );
}
#[test]
fn pretty_body_returns_none_when_no_improvement() {
    assert_eq!(pretty_body("plain text", None), None);
    assert_eq!(pretty_body("{}", Some("application/json")), None);
    assert_eq!(pretty_body("not json", Some("application/json")), None);
    assert_eq!(pretty_body("", None), None);
}
#[test]
fn classify_request() {
    let text = "POST /api/v1 HTTP/1.1\nHost: example.com\nContent-Type: application/json\n\n{\"a\":1}\n\n{\"b\":2}";
    assert_eq!(
        classify_lines(text),
        vec![
            LineKind::RequestLine,
            LineKind::Header,
            LineKind::Header,
            LineKind::Blank,
            LineKind::Body,
            LineKind::Body,
            LineKind::Body,
        ]
    );
}
#[test]
fn classify_response_with_crlf() {
    let text = "HTTP/1.1 404 Not Found\r\nServer: nginx\r\n\r\nnope";
    assert_eq!(
        classify_lines(text),
        vec![
            LineKind::StatusLine,
            LineKind::Header,
            LineKind::Blank,
            LineKind::Body,
        ]
    );
}
#[test]
fn classify_non_http_buffer_is_all_body() {
    let text = "{\n  \"a\": 1\n}";
    assert_eq!(
        classify_lines(text),
        vec![LineKind::Body, LineKind::Body, LineKind::Body]
    );
}
#[test]
fn classify_edge_cases() {
    assert_eq!(classify_lines(""), vec![LineKind::Blank]);
    assert_eq!(
        classify_lines("\nbody"),
        vec![LineKind::Blank, LineKind::Body]
    );
    assert_eq!(classify_lines("GET / HTTP/1.1 extra"), vec![LineKind::Body]);
    assert_eq!(classify_lines("get / HTTP/1.1"), vec![LineKind::Body]);
    assert_eq!(classify_lines("HTTP/2 200"), vec![LineKind::StatusLine]);
}
#[test]
fn classify_index_matches_split() {
    let text = "GET / HTTP/1.1\r\nA: b\r\n\r\nx\ny";
    let kinds = classify_lines(text);
    assert_eq!(kinds.len(), text.split('\n').count());
}
#[test]
fn highlight_request_line_tokens() {
    let line = "POST /api/v1?q=1 HTTP/1.1";
    let spans = highlight_line(line, LineKind::RequestLine);
    assert_boundaries(line, &spans);
    assert_eq!(
        spans,
        vec![
            (0..4, Token::Method),
            (5..16, Token::Target),
            (17..25, Token::Version),
        ]
    );
    assert_eq!(&line[0..4], "POST");
    assert_eq!(&line[5..16], "/api/v1?q=1");
    assert_eq!(&line[17..25], "HTTP/1.1");
}
#[test]
fn highlight_request_line_partial() {
    let spans = highlight_line("GET", LineKind::RequestLine);
    assert_eq!(spans, vec![(0..3, Token::Method)]);
    assert_eq!(highlight_line("", LineKind::RequestLine), vec![]);
}
#[test]
fn highlighting_preserves_ascii_spacing_and_unicode_byte_ranges() {
    for (line, kind, expected) in [
        (
            "\t GET\t/中 GET\r",
            LineKind::RequestLine,
            vec![
                (2..5, Token::Method),
                (6..10, Token::Target),
                (11..15, Token::Version),
            ],
        ),
        (
            "\tX-中 \t: \t值 \r\t",
            LineKind::Header,
            vec![
                (1..6, Token::HeaderName),
                (8..9, Token::Punctuation),
                (11..14, Token::HeaderValue),
            ],
        ),
        (
            " HTTP/2\t503 错误 \t\r",
            LineKind::StatusLine,
            vec![(1..7, Token::Version), (8..18, Token::StatusServerError)],
        ),
    ] {
        let spans = highlight_line(line, kind);
        assert_boundaries(line, &spans);
        assert_eq!(spans, expected, "{line:?}");
    }
}
#[test]
fn number_highlights_keep_partial_input_and_word_boundaries() {
    for (input, numbers) in [
        ("01 -0 1.5 -2E+3", vec!["01", "-0", "1.5", "-2E+3"]),
        ("1e 1. 1e+ 1.e2 x12 12中 12$", vec![]),
        ("1e+2.3 --1 +42", vec!["2.3", "42"]),
    ] {
        let spans = highlight_line(input, LineKind::Body);
        assert_boundaries(input, &spans);
        let actual: Vec<_> = spans
            .into_iter()
            .filter_map(|(range, kind)| (kind == Token::JsonNumber).then(|| &input[range]))
            .collect();
        assert_eq!(actual, numbers, "{input}");
    }
}
#[test]
fn highlight_status_line_classes() {
    for (line, token) in [
        ("HTTP/1.1 200 OK", Token::StatusOk),
        ("HTTP/2 301 Moved Permanently", Token::StatusRedirect),
        ("HTTP/1.1 404 Not Found", Token::StatusClientError),
        ("HTTP/1.1 503 Service Unavailable", Token::StatusServerError),
    ] {
        let spans = highlight_line(line, LineKind::StatusLine);
        assert_boundaries(line, &spans);
        assert_eq!(spans.len(), 2, "{line}");
        assert_eq!(spans[0].1, Token::Version);
        assert_eq!(spans[1].1, token, "{line}");
        assert_eq!(&line[spans[1].0.clone()], &line[spans[1].0.start..]);
    }
}
#[test]
fn highlight_status_line_without_reason() {
    let line = "HTTP/2 204\r";
    let spans = highlight_line(line, LineKind::StatusLine);
    assert_eq!(
        spans,
        vec![(0..6, Token::Version), (7..10, Token::StatusOk)]
    );
}
#[test]
fn highlight_status_line_bad_code() {
    let line = "HTTP/1.1 OK";
    let spans = highlight_line(line, LineKind::StatusLine);
    assert_eq!(spans, vec![(0..8, Token::Version)]);
}
#[test]
fn highlight_header_tokens() {
    let line = "Content-Type: application/json";
    let spans = highlight_line(line, LineKind::Header);
    assert_boundaries(line, &spans);
    assert_eq!(
        spans,
        vec![
            (0..12, Token::HeaderName),
            (12..13, Token::Punctuation),
            (14..30, Token::HeaderValue),
        ]
    );
    assert_eq!(&line[0..12], "Content-Type");
    assert_eq!(&line[14..30], "application/json");
}
#[test]
fn highlight_header_without_colon_or_value() {
    assert_eq!(highlight_line("garbage", LineKind::Header), vec![]);
    assert_eq!(
        highlight_line("X-Empty:", LineKind::Header),
        vec![(0..7, Token::HeaderName), (7..8, Token::Punctuation)]
    );
}
#[test]
fn highlight_blank_is_empty() {
    assert_eq!(highlight_line("", LineKind::Blank), vec![]);
    assert_eq!(highlight_line("anything", LineKind::Blank), vec![]);
}
#[test]
fn highlight_body_json_tokens() {
    let line = r#"  {"key": "value", "n": -1.5e3, "ok": true, "z": null},"#;
    let spans = highlight_line(line, LineKind::Body);
    assert_boundaries(line, &spans);
    let kinds: Vec<Token> = spans.iter().map(|(_, t)| *t).collect();
    assert_eq!(
        kinds,
        vec![
            Token::Punctuation,
            Token::JsonKey,
            Token::Punctuation,
            Token::JsonString,
            Token::Punctuation,
            Token::JsonKey,
            Token::Punctuation,
            Token::JsonNumber,
            Token::Punctuation,
            Token::JsonKey,
            Token::Punctuation,
            Token::JsonLiteral,
            Token::Punctuation,
            Token::JsonKey,
            Token::Punctuation,
            Token::JsonLiteral,
            Token::Punctuation,
            Token::Punctuation,
        ]
    );
    let key = spans.iter().find(|(_, t)| *t == Token::JsonKey).unwrap();
    assert_eq!(&line[key.0.clone()], "\"key\"");
    let num = spans.iter().find(|(_, t)| *t == Token::JsonNumber).unwrap();
    assert_eq!(&line[num.0.clone()], "-1.5e3");
}
#[test]
fn highlight_body_array_and_brackets() {
    let line = "[1, 2, [3]]";
    let spans = highlight_line(line, LineKind::Body);
    assert_boundaries(line, &spans);
    assert_eq!(
        spans,
        vec![
            (0..1, Token::Punctuation),
            (1..2, Token::JsonNumber),
            (2..3, Token::Punctuation),
            (4..5, Token::JsonNumber),
            (5..6, Token::Punctuation),
            (7..8, Token::Punctuation),
            (8..9, Token::JsonNumber),
            (9..10, Token::Punctuation),
            (10..11, Token::Punctuation),
        ]
    );
}
#[test]
fn highlight_body_unterminated_string_ends_at_eol() {
    let line = r#"{"a": "unterminated"#;
    let spans = highlight_line(line, LineKind::Body);
    assert_boundaries(line, &spans);
    let last = spans.last().unwrap();
    assert_eq!(last.1, Token::JsonString);
    assert_eq!(last.0.end, line.len());
}
#[test]
fn highlight_body_escaped_quote_inside_string() {
    let line = r#"{"a": "x\"y", "b": 1}"#;
    let spans = highlight_line(line, LineKind::Body);
    assert_boundaries(line, &spans);
    let strings: Vec<&str> = spans
        .iter()
        .filter(|(_, t)| *t == Token::JsonString)
        .map(|(r, _)| &line[r.clone()])
        .collect();
    assert_eq!(strings, vec![r#""x\"y""#]);
}
#[test]
fn highlight_body_key_detection_across_spaces() {
    let line = r#"{"a"   : 1}"#;
    let spans = highlight_line(line, LineKind::Body);
    assert_eq!(spans[1].1, Token::JsonKey);
}
#[test]
fn highlight_body_leaves_prose_mostly_alone() {
    let line = "Updated on 2026-09-20 by user_42 with identifier abc123";
    let spans = highlight_line(line, LineKind::Body);
    assert_boundaries(line, &spans);
    let numbers: Vec<&str> = spans
        .iter()
        .filter(|(_, t)| *t == Token::JsonNumber)
        .map(|(r, _)| &line[r.clone()])
        .collect();
    assert!(numbers.is_empty(), "unexpected numbers: {numbers:?}");
    assert!(!spans.iter().any(|(_, t)| *t == Token::JsonLiteral));
    let line = "semver 1.2.3-beta and count 7";
    let spans = highlight_line(line, LineKind::Body);
    let numbers: Vec<&str> = spans
        .iter()
        .filter(|(_, t)| *t == Token::JsonNumber)
        .map(|(r, _)| &line[r.clone()])
        .collect();
    assert_eq!(numbers, vec!["7"]);
}
#[test]
fn highlight_body_literals_need_word_boundaries() {
    let line = "truest nullify falsehood true";
    let spans = highlight_line(line, LineKind::Body);
    assert_eq!(spans.len(), 1);
    assert_eq!(&line[spans[0].0.clone()], "true");
}
#[test]
fn highlight_is_utf8_boundary_safe() {
    let lines = [
        r#"{"名前": "日本語のテキスト", "絵文字": "😀🎉🚀", "n": 42}"#,
        r#"["日本", "한국어", "🇯🇵", true]"#,
        r#"{"escaped": "a\😀b", "x": 1}"#,
        "日本語だけの行です",
        "😀",
        r#""未閉じの文字列"#,
    ];
    for line in lines {
        for kind in [
            LineKind::Body,
            LineKind::Header,
            LineKind::RequestLine,
            LineKind::StatusLine,
            LineKind::Blank,
        ] {
            let spans = highlight_line(line, kind);
            assert_boundaries(line, &spans);
            for (r, _) in &spans {
                let _ = &line[r.clone()];
            }
        }
    }
}
#[test]
fn highlight_multibyte_header_and_request_line() {
    let line = "X-名前: 値 🎉";
    let spans = highlight_line(line, LineKind::Header);
    assert_boundaries(line, &spans);
    assert_eq!(&line[spans[0].0.clone()], "X-名前");
    assert_eq!(&line[spans[2].0.clone()], "値 🎉");
    let line = "GET /日本語/🎉 HTTP/1.1";
    let spans = highlight_line(line, LineKind::RequestLine);
    assert_boundaries(line, &spans);
    assert_eq!(&line[spans[1].0.clone()], "/日本語/🎉");
    assert_eq!(&line[spans[2].0.clone()], "HTTP/1.1");
}
#[test]
fn classify_and_highlight_full_response() {
    let raw = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\n  \"emoji\": \"🎉\"\n}";
    let kinds = classify_lines(raw);
    for (line, kind) in raw.split('\n').zip(kinds) {
        let spans = highlight_line(line, kind);
        assert_boundaries(line, &spans);
    }
}
