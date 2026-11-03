use crate::websocket::{Deflate, Message, Opcode, Watcher, encode_frame, new_key, new_mask};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

pub const MAX_COLLECTED: usize = 500;

#[derive(Clone, Debug)]
pub struct Replay {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub messages: Vec<(Opcode, Vec<u8>)>,
    pub listen: Duration,
    pub verify_tls: bool,
    pub proxy: Option<crate::wire::Proxy>,
}
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    pub request: String,
    pub response: String,
    pub messages: Vec<(bool, Message)>,
    pub ended: String,
}

pub fn http_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = url.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        url.to_string()
    }
}

pub fn carried_headers(handshake: &str) -> Vec<(String, String)> {
    const FRESH: [&str; 8] = [
        "host",
        "upgrade",
        "connection",
        "sec-websocket-key",
        "sec-websocket-version",
        "sec-websocket-extensions",
        "proxy-connection",
        "content-length",
    ];
    handshake
        .lines()
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(crate::format::parse_header_field)
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .filter(|(name, _)| !FRESH.contains(&name.to_ascii_lowercase().as_str()))
        .collect()
}

pub async fn replay(replay: Replay) -> Result<Transcript, String> {
    let url = http_url(&replay.url);
    let endpoint = crate::wire::Endpoint::from_url(&url)?;
    let target = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .and_then(|rest| rest.find('/').map(|at| rest[at..].to_string()))
        .unwrap_or_else(|| "/".into());
    let default_port = if endpoint.tls { 443 } else { 80 };
    let authority = if endpoint.port == default_port {
        endpoint.host.clone()
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    };
    let key = new_key();
    let mut request = format!(
        "GET {target} HTTP/1.1\r\nHost: {authority}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
    );
    for (name, value) in &replay.headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    let mut stream = crate::wire::open(&endpoint, replay.verify_tls, replay.proxy.as_ref())
        .await
        .map_err(|error| {
            crate::net::describe_failure_at(
                &error,
                endpoint.host.trim_matches(['[', ']']),
                endpoint.port,
            )
        })?;
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    let mut buffered = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    let head_end = loop {
        if let Some(end) = find_head_end(&buffered) {
            break end;
        }
        if buffered.len() > 64 * 1024 {
            return Err("the handshake answer's head is larger than 64 KiB".into());
        }
        let read = tokio::time::timeout(Duration::from_secs(30), stream.read(&mut chunk))
            .await
            .map_err(|_| "the server did not answer the upgrade within 30 seconds".to_string())?
            .map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("the server closed the connection without answering the upgrade".into());
        }
        buffered.extend_from_slice(&chunk[..read]);
    };
    let response = String::from_utf8_lossy(&buffered[..head_end]).into_owned();
    let mut transcript = Transcript {
        request,
        response: response.clone(),
        ..Transcript::default()
    };
    let status = response.split_whitespace().nth(1).unwrap_or_default();
    if status != "101" {
        transcript.ended = format!("The server answered {status} instead of switching protocols");
        return Ok(transcript);
    }
    let expected = crate::websocket::accept_for(&key);
    let accepted = crate::format::header_value(&response, "sec-websocket-accept")
        .map(str::trim)
        .unwrap_or_default();
    if accepted != expected {
        transcript.ended = "The server's Sec-WebSocket-Accept does not match the key".into();
        return Ok(transcript);
    }
    let mut watcher = Watcher::new(Deflate::negotiated(&response), false);
    let mut closed = false;
    for message in watcher.push(&buffered[head_end..]) {
        closed |= message.opcode == Opcode::Close;
        transcript.messages.push((false, message));
    }
    for (opcode, payload) in &replay.messages {
        if closed {
            break;
        }
        let frame = encode_frame(*opcode, payload, true, false, Some(new_mask()));
        stream
            .write_all(&frame)
            .await
            .map_err(|error| error.to_string())?;
        transcript.messages.push((
            true,
            Message {
                opcode: *opcode,
                payload: payload.clone(),
                compressed: false,
                frames: 1,
            },
        ));
    }
    let deadline = tokio::time::Instant::now() + replay.listen;
    while !closed && transcript.messages.len() < MAX_COLLECTED {
        let read = match tokio::time::timeout_at(deadline, stream.read(&mut chunk)).await {
            Err(_) => break,
            Ok(Err(error)) => {
                transcript.ended = format!("The connection failed: {error}");
                break;
            }
            Ok(Ok(0)) => {
                transcript.ended = "The server closed the connection".into();
                break;
            }
            Ok(Ok(read)) => read,
        };
        for message in watcher.push(&chunk[..read]) {
            if message.opcode == Opcode::Ping {
                let pong = encode_frame(
                    Opcode::Pong,
                    &message.payload,
                    true,
                    false,
                    Some(new_mask()),
                );
                let _ = stream.write_all(&pong).await;
            }
            closed |= message.opcode == Opcode::Close;
            transcript.messages.push((false, message));
        }
    }
    if !closed {
        let close = encode_frame(
            Opcode::Close,
            &1000u16.to_be_bytes(),
            true,
            false,
            Some(new_mask()),
        );
        let _ = stream.write_all(&close).await;
    }
    let _ = stream.shutdown().await;
    Ok(transcript)
}
fn find_head_end(buffered: &[u8]) -> Option<usize> {
    buffered
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| at + 4)
}
