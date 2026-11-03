pub mod bridge;
pub mod failure;
pub mod read;
pub mod server;
pub mod tools;

pub const DEFAULT_PORT: u16 = if crate::paths::DEVELOPMENT {
    19877
} else {
    9877
};

pub fn truncate(text: &str) -> String {
    const CAP: usize = bridge::MAX_TOOL_BODY;
    if text.len() <= CAP {
        return text.to_string();
    }
    format!(
        "{}… [{} bytes]",
        crate::codec::utf8_prefix(text, CAP),
        text.len()
    )
}
