use super::*;

#[test]
fn pretty_printing_gives_up_on_unclosed_tags_instead_of_growing_without_bound() {
    let html = "<p>x".repeat(20_000);
    assert!(pretty_xml(&html).is_none());
    assert!(pretty_xml("<a><b>1</b></a>").is_some());
}

#[test]
fn a_hand_typed_line_feed_before_the_blank_line_still_ends_the_head() {
    let raw = "POST / HTTP/1.1\r\nHost: a\r\nX-New: 1\n\r\n{\"u\":1}";
    let (head, body) = split_message(raw);
    assert_eq!(body, "{\"u\":1}");
    assert!(head.ends_with("X-New: 1"), "{head:?}");
}
