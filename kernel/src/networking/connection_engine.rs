use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::sync::mpsc::Sender;
use common::logging::LogLevel::*;
use common::networking::messages::{SessionID, TcpServerMessage, UserRole};
use common::networking::subscription_objects::SubscribeTopic;
use common::{r_debug_log, r_log};
use crate::fixture::TakenNotice;
use crate::user::User;

/// Unique identifier for an active physical TCP connection.
pub type ConnectionID = u64;

/// A physical TCP connection to a client.
#[derive(Debug, Clone)]
pub struct Connection {
    pub id: ConnectionID,
    /// Queues messages for the write thread of the connection.
    pub sender: Sender<TcpServerMessage>,
}

impl Connection {
    /// Sends a message to the client. It is lost if the connection has just ended, which can happen at any time.
    pub fn send(&self, message: TcpServerMessage) {
        if let Err(e) = self.sender.send(message) {
            r_debug_log!(Warning, "[Conn {}] Message is lost, because the connection has ended: {}", self.id, e);
        }
    }
}

/// All sessions by their token, also those without a connection
pub type Sessions = HashMap<SessionID, ClientSession>;

/// The central, globally accessible repository of all authenticated client sessions.
/// Maps a unique [`SessionID`] to its corresponding [`ClientSession`].
static SESSIONS: LazyLock<RwLock<Sessions>> = LazyLock::new(RwLock::default);

/// Represents an authenticated user session within the server.
///
/// A session persists even if the physical connection drops, allowing clients to
/// seamlessly reconnect and resume their subscriptions and privileges without logging in again.
pub struct ClientSession {
    /// The display name of the authenticated user.
    pub user_name: String,
    /// The permission level and operational scope assigned to this user.
    pub user_role: UserRole,
    /// The connection to the client, if it is currently connected.
    pub active_connection: Option<Connection>,
    /// The topics this session is currently subscribed to.
    pub subscriptions: HashSet<SubscribeTopic>,
}

impl ClientSession {
    /// Creates a session without subscriptions.
    pub fn new(user_name: String, user_role: UserRole, connection: Connection) -> Self {
        Self { user_name, user_role, active_connection: Some(connection), subscriptions: HashSet::new() }
    }

    pub fn is_connected(&self) -> bool {
        self.active_connection.is_some()
    }

    /// Sends a message to the client if it is currently connected.
    pub fn send(&self, message: TcpServerMessage) {
        if let Some(connection) = &self.active_connection {
            connection.send(message);
        }
    }
}

#[cfg(test)]
impl ClientSession {
    /// Creates a session whose messages are lost.
    pub fn new_test(user_name: &str, user_role: UserRole, is_connected: bool) -> Self {
        let connection = Connection { id: 1, sender: std::sync::mpsc::channel().0 };
        let active_connection = is_connected.then_some(connection);

        Self { user_name: user_name.into(), user_role, active_connection, subscriptions: HashSet::new() }
    }
}

/// Returns all sessions. They can't be changed until the result is dropped.
pub fn sessions() -> RwLockReadGuard<'static, Sessions> {
    SESSIONS.read().unwrap()
}

/// Returns all sessions to change them. Nobody else can use them until the result is dropped.
pub(super) fn sessions_mut() -> RwLockWriteGuard<'static, Sessions> {
    SESSIONS.write().unwrap()
}

/// Tells a user that somebody else has taken channels from them. Users without a connection don't get the message.
pub fn notify_taken(notice: TakenNotice) {
    let sessions = sessions();
    let by = notice.by.display_name(&sessions);

    match notice.to {
        User::Console => {
            let scope = notice.scope.map_or(String::new(), |scope| format!("{scope} of "));
            r_log!(
                Warning, "{} has taken {}{} from the kernel console, its values are suppressed now",
                by, scope, notice.fixture
            );
        }
        User::Session(token) => {
            if let Some(session) = sessions.get(&token) {
                session.send(TcpServerMessage::ValuesTaken { fixture: notice.fixture, name: notice.scope, by });
            }
        }
    }
}

/// Tells all connected clients that the kernel is shutting down.
pub fn announce_shutdown() {
    for session in sessions().values() {
        session.send(TcpServerMessage::ShutdownAnnouncement);
    }
}
