use base64::Engine as _;

pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Opcode {
    Continuation,
    Text,
    Binary,
    Close,
    Ping,
    Pong,
    Reserved,
}
impl Opcode {
    pub fn from_bits(bits: u8) -> Self {
        match bits {
            0x0 => Self::Continuation,
            0x1 => Self::Text,
            0x2 => Self::Binary,
            0x8 => Self::Close,
            0x9 => Self::Ping,
            0xA => Self::Pong,
            _ => Self::Reserved,
        }
    }
    pub fn bits(self) -> u8 {
        match self {
            Self::Continuation => 0x0,
            Self::Text => 0x1,
            Self::Binary => 0x2,
            Self::Close => 0x8,
            Self::Ping => 0x9,
            Self::Pong => 0xA,
            Self::Reserved => 0x3,
        }
    }
    pub fn is_control(self) -> bool {
        matches!(self, Self::Close | Self::Ping | Self::Pong)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Continuation => "Continuation",
            Self::Text => "Text",
            Self::Binary => "Binary",
            Self::Close => "Close",
            Self::Ping => "Ping",
            Self::Pong => "Pong",
            Self::Reserved => "Reserved",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub fin: bool,
    pub rsv1: bool,
    pub opcode: Opcode,
    pub masked: bool,
    pub payload: Vec<u8>,
}

pub fn parse_frame(buffer: &[u8]) -> Result<Option<(Frame, usize)>, String> {
    if buffer.len() < 2 {
        return Ok(None);
    }
    let first = buffer[0];
    let second = buffer[1];
    let masked = second & 0x80 != 0;
    let mut at = 2;
    let length = match second & 0x7F {
        126 => {
            if buffer.len() < at + 2 {
                return Ok(None);
            }
            let length = u16::from_be_bytes([buffer[at], buffer[at + 1]]) as u64;
            at += 2;
            length
        }
        127 => {
            if buffer.len() < at + 8 {
                return Ok(None);
            }
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&buffer[at..at + 8]);
            at += 8;
            u64::from_be_bytes(bytes)
        }
        short => short as u64,
    };
    if length > MAX_FRAME_BYTES as u64 {
        return Err(format!(
            "a frame of {length} bytes is larger than the {} MiB the proxy decodes",
            MAX_FRAME_BYTES >> 20
        ));
    }
    let length = length as usize;
    let mask = if masked {
        if buffer.len() < at + 4 {
            return Ok(None);
        }
        let key = [buffer[at], buffer[at + 1], buffer[at + 2], buffer[at + 3]];
        at += 4;
        Some(key)
    } else {
        None
    };
    if buffer.len() < at + length {
        return Ok(None);
    }
    let mut payload = buffer[at..at + length].to_vec();
    if let Some(key) = mask {
        apply_mask(&mut payload, key);
    }
    let frame = Frame {
        fin: first & 0x80 != 0,
        rsv1: first & 0x40 != 0,
        opcode: Opcode::from_bits(first & 0x0F),
        masked,
        payload,
    };
    Ok(Some((frame, at + length)))
}

pub fn apply_mask(payload: &mut [u8], key: [u8; 4]) {
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= key[index % 4];
    }
}

pub fn encode_frame(
    opcode: Opcode,
    payload: &[u8],
    fin: bool,
    rsv1: bool,
    mask: Option<[u8; 4]>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push((if fin { 0x80 } else { 0 }) | (if rsv1 { 0x40 } else { 0 }) | opcode.bits());
    let mask_bit = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        length if length < 126 => out.push(mask_bit | length as u8),
        length if length <= u16::MAX as usize => {
            out.push(mask_bit | 126);
            out.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            out.push(mask_bit | 127);
            out.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    match mask {
        Some(key) => {
            out.extend_from_slice(&key);
            let start = out.len();
            out.extend_from_slice(payload);
            apply_mask(&mut out[start..], key);
        }
        None => out.extend_from_slice(payload),
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub opcode: Opcode,
    pub payload: Vec<u8>,
    pub compressed: bool,
    pub frames: usize,
}
impl Message {
    pub fn text(&self) -> String {
        match self.opcode {
            Opcode::Close => close_text(&self.payload),
            _ => String::from_utf8_lossy(&self.payload).into_owned(),
        }
    }
}
fn close_text(payload: &[u8]) -> String {
    if payload.len() < 2 {
        return String::new();
    }
    let code = u16::from_be_bytes([payload[0], payload[1]]);
    let reason = String::from_utf8_lossy(&payload[2..]);
    if reason.is_empty() {
        code.to_string()
    } else {
        format!("{code} {reason}")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Deflate {
    pub server_no_context_takeover: bool,
    pub client_no_context_takeover: bool,
}
impl Deflate {
    pub fn negotiated(response_head: &str) -> Option<Self> {
        let value = crate::format::header_value(response_head, "sec-websocket-extensions")?;
        let offer = value
            .split(',')
            .map(str::trim)
            .find(|offer| offer.to_ascii_lowercase().starts_with("permessage-deflate"))?;
        let params: Vec<String> = offer
            .split(';')
            .skip(1)
            .map(|param| param.trim().to_ascii_lowercase())
            .collect();
        Some(Self {
            server_no_context_takeover: params.iter().any(|p| p == "server_no_context_takeover"),
            client_no_context_takeover: params.iter().any(|p| p == "client_no_context_takeover"),
        })
    }
}

pub struct Watcher {
    buffer: Vec<u8>,
    partial: Option<(Opcode, Vec<u8>, bool, usize)>,
    inflater: Option<(flate2::Decompress, bool)>,
    broken: Option<String>,
}
impl Watcher {
    pub fn new(deflate: Option<Deflate>, from_client: bool) -> Self {
        let inflater = deflate.map(|deflate| {
            let reset = if from_client {
                deflate.client_no_context_takeover
            } else {
                deflate.server_no_context_takeover
            };
            (flate2::Decompress::new(false), reset)
        });
        Self {
            buffer: Vec::new(),
            partial: None,
            inflater,
            broken: None,
        }
    }
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Message> {
        let mut out = Vec::new();
        if self.broken.is_some() {
            return out;
        }
        self.buffer.extend_from_slice(bytes);
        loop {
            match parse_frame(&self.buffer) {
                Ok(Some((frame, used))) => {
                    self.buffer.drain(..used);
                    match self.take(frame) {
                        Ok(Some(message)) => out.push(message),
                        Ok(None) => {}
                        Err(problem) => {
                            self.stop(problem);
                            return out;
                        }
                    }
                }
                Ok(None) => {
                    if self.buffer.len() > MAX_FRAME_BYTES + 14 {
                        self.stop("a frame never finished arriving".into());
                    }
                    return out;
                }
                Err(problem) => {
                    self.stop(problem);
                    return out;
                }
            }
        }
    }
    fn stop(&mut self, problem: String) {
        self.broken = Some(problem);
        self.buffer = Vec::new();
        self.partial = None;
    }
    fn take(&mut self, frame: Frame) -> Result<Option<Message>, String> {
        if frame.opcode.is_control() {
            return Ok(Some(Message {
                opcode: frame.opcode,
                payload: frame.payload,
                compressed: false,
                frames: 1,
            }));
        }
        let (opcode, mut payload, compressed, frames) = match (frame.opcode, self.partial.take()) {
            (Opcode::Continuation, Some((opcode, mut payload, compressed, frames))) => {
                payload.extend_from_slice(&frame.payload);
                (opcode, payload, compressed, frames + 1)
            }
            (Opcode::Continuation, None) => {
                return Err("a continuation frame arrived with no message to continue".into());
            }
            (opcode, _) => (opcode, frame.payload, frame.rsv1, 1),
        };
        if payload.len() > MAX_FRAME_BYTES {
            return Err("a fragmented message grew past the decoding limit".into());
        }
        if !frame.fin {
            self.partial = Some((opcode, payload, compressed, frames));
            return Ok(None);
        }
        if compressed {
            payload = self.inflate(&payload)?;
        }
        Ok(Some(Message {
            opcode,
            payload,
            compressed,
            frames,
        }))
    }
    fn inflate(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        let Some((inflater, reset)) = self.inflater.as_mut() else {
            return Err("a compressed message arrived without permessage-deflate".into());
        };
        let mut input = payload.to_vec();
        input.extend_from_slice(&[0x00, 0x00, 0xFF, 0xFF]);
        let out = inflate_with(inflater, &input)?;
        if *reset {
            inflater.reset(false);
        }
        Ok(out)
    }
}
fn inflate_with(inflater: &mut flate2::Decompress, input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3);
    let mut consumed = 0usize;
    loop {
        if out.len() == out.capacity() {
            out.reserve(out.capacity().max(4096));
        }
        if out.len() > MAX_FRAME_BYTES {
            return Err("a compressed message inflated past the decoding limit".into());
        }
        let before_in = inflater.total_in();
        let before_out = out.len();
        let before_consumed = consumed;
        let status = inflater
            .decompress_vec(&input[consumed..], &mut out, flate2::FlushDecompress::Sync)
            .map_err(|error| format!("a compressed message did not inflate: {error}"))?;
        consumed += (inflater.total_in() - before_in) as usize;
        // A peer's final deflate block ends the stream before the appended sync marker is
        // consumed; without this the loop would wait for input that can never be read.
        if matches!(status, flate2::Status::StreamEnd) {
            // The stream is finished, so the next message needs a fresh inflater.
            inflater.reset(false);
            return Ok(out);
        }
        if consumed >= input.len() && out.len() < out.capacity() {
            return Ok(out);
        }
        if consumed == before_consumed && out.len() == before_out {
            return Err("a compressed message stopped inflating".into());
        }
    }
}

pub fn is_upgrade(head: &str) -> bool {
    let upgrade = crate::format::header_value(head, "upgrade")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("websocket"));
    let connection = crate::format::header_value(head, "connection").is_some_and(|value| {
        value
            .split(',')
            .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
    });
    upgrade && connection
}

pub fn accept_for(key: &str) -> String {
    let mut input = key.trim().as_bytes().to_vec();
    input.extend_from_slice(ACCEPT_GUID.as_bytes());
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &input);
    base64::engine::general_purpose::STANDARD.encode(digest.as_ref())
}

pub fn new_key() -> String {
    let mut bytes = [0u8; 16];
    crate::net::fill_random(&mut bytes);
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn new_mask() -> [u8; 4] {
    let mut bytes = [0u8; 4];
    crate::net::fill_random(&mut bytes);
    bytes
}

pub fn hex_dump(payload: &[u8]) -> String {
    let mut out = String::new();
    for (row, chunk) in payload.chunks(16).enumerate() {
        out.push_str(&format!("{:08x}  ", row * 16));
        for index in 0..16 {
            match chunk.get(index) {
                Some(byte) => out.push_str(&format!("{byte:02x} ")),
                None => out.push_str("   "),
            }
            if index == 7 {
                out.push(' ');
            }
        }
        out.push(' ');
        for byte in chunk {
            out.push(if byte.is_ascii_graphic() || *byte == b' ' {
                *byte as char
            } else {
                '.'
            });
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_message_that_ends_its_deflate_stream_inflates_instead_of_hanging() {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"hello").unwrap();
        let mut input = encoder.finish().unwrap();
        input.extend_from_slice(&[0x00, 0x00, 0xFF, 0xFF]);
        let mut inflater = flate2::Decompress::new(false);
        assert_eq!(inflate_with(&mut inflater, &input).unwrap(), b"hello");
    }
}
