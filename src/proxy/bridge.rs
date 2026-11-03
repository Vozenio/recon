use crate::proxy::{Decision, Direction};
use tokio::sync::{mpsc, oneshot};
pub enum Command {
    Record {
        request: String,
        response: String,
        host: String,
        status: Option<u16>,
        bytes: usize,
        millis: u64,
        error: String,
        edited: bool,
        secure: bool,
        notes: Vec<String>,
    },
    SocketOpened {
        socket: u64,
        url: String,
        host: String,
        request: String,
        response: String,
        secure: bool,
    },
    SocketMessage {
        socket: u64,
        from_client: bool,
        message: crate::websocket::Message,
        real_len: usize,
    },
    SocketClosed {
        socket: u64,
        reason: String,
    },
    Hold {
        direction: Direction,
        host: String,
        raw: String,
        request: String,
        secure: bool,
        reply: oneshot::Sender<Decision>,
    },
}
#[derive(Clone)]
pub struct Bridge {
    commands: mpsc::UnboundedSender<Command>,
}
impl Bridge {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (commands, receiver) = mpsc::unbounded_channel();
        (Self { commands }, receiver)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        request: String,
        response: String,
        host: String,
        status: Option<u16>,
        bytes: usize,
        millis: u64,
        error: String,
        edited: bool,
        secure: bool,
        notes: Vec<String>,
    ) {
        let _ = self.commands.send(Command::Record {
            request,
            response,
            host,
            status,
            bytes,
            millis,
            error,
            edited,
            secure,
            notes,
        });
    }
    pub fn socket_opened(
        &self,
        socket: u64,
        url: String,
        host: String,
        request: String,
        response: String,
        secure: bool,
    ) {
        let _ = self.commands.send(Command::SocketOpened {
            socket,
            url,
            host,
            request,
            response,
            secure,
        });
    }
    pub fn socket_message(
        &self,
        socket: u64,
        from_client: bool,
        mut message: crate::websocket::Message,
    ) {
        let real_len = message.payload.len();
        message
            .payload
            .truncate(crate::socket_log::MAX_PAYLOAD_KEPT);
        let _ = self.commands.send(Command::SocketMessage {
            socket,
            from_client,
            message,
            real_len,
        });
    }
    pub fn socket_closed(&self, socket: u64, reason: String) {
        let _ = self.commands.send(Command::SocketClosed { socket, reason });
    }
    pub async fn hold(
        &self,
        direction: Direction,
        host: String,
        raw: String,
        request: String,
        secure: bool,
    ) -> Decision {
        let unchanged = raw.clone();
        let (reply, answer) = oneshot::channel();
        if self
            .commands
            .send(Command::Hold {
                direction,
                host,
                raw,
                request,
                secure,
                reply,
            })
            .is_err()
        {
            return Decision::Forward(unchanged);
        }
        answer.await.unwrap_or(Decision::Forward(unchanged))
    }
}
