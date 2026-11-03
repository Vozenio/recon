pub mod bridge;
pub mod ca;
pub mod server;
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Forward(String),
    Drop,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Request,
    Response,
}
pub const DEFAULT_PORT: u16 = if crate::paths::DEVELOPMENT {
    18080
} else {
    8080
};
