/// The longest UTF-8 prefix within a byte limit, without altering the source.
pub(crate) fn utf8_prefix(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("writing into a String");
    }
    out
}

use std::io::Read;
pub fn decode(content_encoding: &str, body: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut current = body.to_vec();
    let codings: Vec<String> = content_encoding
        .split(',')
        .map(|coding| coding.trim().to_ascii_lowercase())
        .filter(|coding| !coding.is_empty() && coding != "identity")
        .collect();
    for coding in codings.iter().rev() {
        let source = current.as_slice();
        let reader: Box<dyn Read + '_> = match coding.as_str() {
            "gzip" | "x-gzip" => Box::new(flate2::read::MultiGzDecoder::new(source)),
            "deflate" => {
                if source.first().is_some_and(|byte| byte & 0x0f == 8) {
                    Box::new(flate2::read::ZlibDecoder::new(source))
                } else {
                    Box::new(flate2::read::DeflateDecoder::new(source))
                }
            }
            "br" => Box::new(brotli::Decompressor::new(source, 4096)),
            "zstd" => Box::new(
                ruzstd::decoding::StreamingDecoder::new(source)
                    .map_err(|error| format!("{coding}: {error}"))?,
            ),
            other => return Err(format!("unsupported encoding `{other}`")),
        };
        let mut decoded = Vec::new();
        reader
            .take(limit as u64 + 1)
            .read_to_end(&mut decoded)
            .map_err(|error| format!("{coding}: {error}"))?;
        if decoded.len() > limit {
            return Err(format!("{coding}: decoded body exceeds {} bytes", limit));
        }
        current = decoded;
    }
    Ok(current)
}
pub fn readable(
    content_encoding: Option<&str>,
    content_type: Option<&str>,
    body: &[u8],
    limit: usize,
) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    let mut decoded = std::borrow::Cow::Borrowed(body);
    if let Some(encoding) = content_encoding.filter(|value| !value.trim().is_empty())
        && !body.is_empty()
    {
        match decode(encoding, body, limit) {
            Ok(bytes) => {
                if !encoding.trim().eq_ignore_ascii_case("identity") {
                    notes.push(format!(
                        "Decoded from {} ({} → {} bytes)",
                        encoding.trim(),
                        body.len(),
                        bytes.len()
                    ));
                }
                decoded = std::borrow::Cow::Owned(bytes);
            }
            Err(error) => notes.push(format!("Could not decode body ({error}); showing it raw")),
        }
    }
    match std::str::from_utf8(&decoded) {
        Ok(text) => (text.to_string(), notes),
        Err(_) if content_type.is_none_or(is_textual) => {
            notes.push("Body is not valid UTF-8; invalid bytes shown as U+FFFD".into());
            (String::from_utf8_lossy(&decoded).into_owned(), notes)
        }
        Err(_) => {
            notes.push(format!(
                "Binary body ({} bytes, {}) not shown",
                decoded.len(),
                content_type.unwrap_or_default().trim()
            ));
            (String::new(), notes)
        }
    }
}
fn is_textual(content_type: &str) -> bool {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    essence.is_empty()
        || essence.starts_with("text/")
        || essence.ends_with("+json")
        || essence.ends_with("+xml")
        || [
            "application/json",
            "application/xml",
            "application/javascript",
            "application/ecmascript",
            "application/x-www-form-urlencoded",
            "application/graphql",
            "application/x-ndjson",
        ]
        .contains(&essence.as_str())
}
