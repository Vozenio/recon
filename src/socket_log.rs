use crate::websocket::{Message, Opcode};
use serde::Serialize;
use std::collections::VecDeque;

pub const MAX_SOCKETS: usize = 200;
pub const MAX_MESSAGES: usize = 5000;
pub const MAX_PAYLOAD_KEPT: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub index: usize,
    pub at: u64,
    pub from_client: bool,
    pub opcode: Opcode,
    pub length: usize,
    pub compressed: bool,
    #[serde(skip)]
    pub payload: Vec<u8>,
    pub truncated: bool,
}
impl Frame {
    pub fn direction(&self) -> &'static str {
        if self.from_client {
            "→ To server"
        } else {
            "← To client"
        }
    }
    pub fn shown(&self) -> String {
        match self.opcode {
            Opcode::Binary => crate::websocket::hex_dump(&self.payload),
            _ => Message {
                opcode: self.opcode,
                payload: self.payload.clone(),
                compressed: self.compressed,
                frames: 1,
            }
            .text(),
        }
    }
    pub fn preview(&self) -> String {
        let shown = match self.opcode {
            Opcode::Binary => format!("{} bytes of binary", self.length),
            _ => self.shown(),
        };
        let line: String = shown
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .take(200)
            .collect();
        line
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Socket {
    pub id: u64,
    pub url: String,
    pub host: String,
    pub opened_at: u64,
    pub closed_at: Option<u64>,
    pub close_reason: String,
    #[serde(skip)]
    pub request: String,
    #[serde(skip)]
    pub response: String,
    pub tls: bool,
    #[serde(skip)]
    pub frames: VecDeque<Frame>,
    pub next_index: usize,
    pub dropped: usize,
}
impl Socket {
    pub fn is_open(&self) -> bool {
        self.closed_at.is_none()
    }
    pub fn state(&self) -> String {
        match (&self.closed_at, self.close_reason.is_empty()) {
            (None, _) => "Open".into(),
            (Some(_), true) => "Closed".into(),
            (Some(_), false) => "Ended".into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Sockets {
    sockets: VecDeque<Socket>,
}
impl Sockets {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Socket> {
        self.sockets.iter()
    }
    pub fn len(&self) -> usize {
        self.sockets.len()
    }
    pub fn is_empty(&self) -> bool {
        self.sockets.is_empty()
    }
    pub fn get(&self, id: u64) -> Option<&Socket> {
        self.sockets.iter().find(|socket| socket.id == id)
    }
    pub fn clear(&mut self) {
        self.sockets.clear();
    }
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        socket: u64,
        url: String,
        host: String,
        request: String,
        response: String,
        tls: bool,
        at: u64,
    ) {
        while self.sockets.len() >= MAX_SOCKETS {
            let at = self
                .sockets
                .iter()
                .position(|socket| !socket.is_open())
                .unwrap_or(0);
            self.sockets.remove(at);
        }
        self.sockets.push_back(Socket {
            id: socket,
            url,
            host,
            opened_at: at,
            closed_at: None,
            close_reason: String::new(),
            request,
            response,
            tls,
            frames: VecDeque::new(),
            next_index: 0,
            dropped: 0,
        });
    }
    pub fn message(
        &mut self,
        socket: u64,
        from_client: bool,
        message: Message,
        real_len: usize,
        at: u64,
    ) -> Option<usize> {
        let entry = self.sockets.iter_mut().find(|entry| entry.id == socket)?;
        let length = real_len;
        let truncated = length > MAX_PAYLOAD_KEPT;
        let mut payload = message.payload;
        payload.truncate(MAX_PAYLOAD_KEPT);
        let index = entry.next_index;
        entry.next_index += 1;
        if entry.frames.len() >= MAX_MESSAGES {
            entry.frames.pop_front();
            entry.dropped += 1;
        }
        entry.frames.push_back(Frame {
            index,
            at,
            from_client,
            opcode: message.opcode,
            length,
            compressed: message.compressed,
            payload,
            truncated,
        });
        Some(index)
    }
    pub fn close(&mut self, socket: u64, reason: String, at: u64) {
        if let Some(entry) = self.sockets.iter_mut().find(|entry| entry.id == socket) {
            entry.closed_at = Some(at);
            entry.close_reason = reason;
        }
    }
}
