use crate::format::split_message as split;
use serde::{Deserialize, Serialize};

const PREFIX: &str = "reconoob";
/// A canary reflected in common traffic stops recording after this many hits, so its file stays savable.
const MAX_HITS: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Canary {
    pub token: String,
    pub note: String,
    pub created: u64,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hit {
    pub exchange_id: u64,
    pub at: u64,
    pub host: String,
    pub place: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Canaries {
    pub canaries: Vec<Canary>,
}
impl Canaries {
    pub fn is_empty(&self) -> bool {
        self.canaries.is_empty()
    }
    pub fn len(&self) -> usize {
        self.canaries.len()
    }
    pub fn mint(&mut self, note: String, now: u64) -> Option<String> {
        let token = new_token()?;
        self.canaries.push(Canary {
            token: token.clone(),
            note,
            created: now,
            hits: Vec::new(),
        });
        Some(token)
    }
    pub fn get(&self, token: &str) -> Option<&Canary> {
        self.canaries.iter().find(|c| c.token == token)
    }
    pub fn observe(
        &mut self,
        exchange_id: u64,
        at: u64,
        host: &str,
        request: &str,
        response: &str,
    ) -> usize {
        let mut new = 0;
        for canary in &mut self.canaries {
            if let Some(place) = locate(&canary.token, request, response)
                && canary.hits.len() < MAX_HITS
                && !canary.hits.iter().any(|hit| hit.exchange_id == exchange_id)
            {
                canary.hits.push(Hit {
                    exchange_id,
                    at,
                    host: host.to_string(),
                    place: place.to_string(),
                });
                new += 1;
            }
        }
        new
    }
    pub fn load(dir: &std::path::Path) -> Self {
        Self::load_checked(dir).unwrap_or_default()
    }
    pub fn load_checked(dir: &std::path::Path) -> std::io::Result<Self> {
        let Some(text) =
            crate::paths::read_bounded_checked(&dir.join("canaries.json"), 4 * 1024 * 1024)?
        else {
            return Ok(Self::default());
        };
        serde_json::from_str(&text).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Could not read canaries: {error}"),
            )
        })
    }
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        // Refuse to replace an unreadable original with a fresh empty collection.
        Self::load_checked(dir)?;
        crate::paths::write_json_bounded_io(
            &dir.join("canaries.json"),
            self,
            true,
            4 * 1024 * 1024,
            "Canaries exceed the storage limit",
        )
    }
}

pub fn new_token() -> Option<String> {
    let mut bytes = [0u8; 10];
    if !crate::net::try_fill_random(&mut bytes) {
        return None;
    }
    let mut token = String::from(PREFIX);
    token.push_str(&crate::codec::hex_encode(&bytes));
    Some(token)
}

fn locate<'a>(token: &str, request: &str, response: &str) -> Option<&'a str> {
    let (req_head, req_body) = split(request);
    let (_, resp_body) = split(response);
    let first_line = req_head.lines().next().unwrap_or_default();
    if first_line.contains(token) {
        return Some("request URL");
    }
    if req_head.contains(token) {
        return Some("request header");
    }
    if req_body.contains(token) {
        return Some("request body");
    }
    if resp_body.contains(token) {
        return Some("response body");
    }
    None
}
