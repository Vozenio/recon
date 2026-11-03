use std::collections::VecDeque;

pub const MAX_EVENTS: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warn,
    Error,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub at: u64,
    pub level: Level,
    pub message: String,
}

#[derive(Default)]
pub struct EventLog {
    events: VecDeque<Event>,
}
impl EventLog {
    pub fn record(&mut self, level: Level, message: impl Into<String>, at: u64) {
        if self.events.len() >= MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            at,
            level,
            message: message.into(),
        });
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Event> {
        self.events.iter()
    }
}
