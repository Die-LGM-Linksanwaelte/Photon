use std::collections::HashMap;
use std::sync::{LazyLock, RwLock, RwLockReadGuard};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::Sender;
use common::logging::LogLevel::*;
use common::networking::messages::{TcpServerMessage, UserRole, SessionID};
use common::networking::messages::TcpServerMessage::ShutdownAnnouncement;
use common::networking::subscription_objects::{SubscribeTopic, UpdateMode};
use common::r_log;
use crate::fixture::TakenNotice;
use crate::user::User;

/// Unique identifier for an active physical TCP connection.
///
/// **Note:** If this type is changed (e.g., to `u32`), [`NEXT_CONNECTION_ID`]
/// must be updated to the corresponding atomic type (e.g., `AtomicU32`).
pub type ConnectionID = u64;
/// Thread-safe atomic counter used to generate unique [`ConnectionID`]s for incoming clients.
pub(super) static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

/// All sessions by their token, also those without a connection
pub type Sessions = HashMap<SessionID, ClientSession>;

/// The central, globally accessible repository of all authenticated client sessions.
/// Maps a unique [`SessionID`] to its corresponding [`ClientSession`].
pub(super) static SERVER_STATE: LazyLock<RwLock<Sessions>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Represents an authenticated user session within the server.
///
/// A session persists even if the physical connection drops, allowing clients to
/// seamlessly reconnect and resume their subscriptions and privileges without logging in again.
pub struct ClientSession {
    /// The display name of the authenticated user.
    pub user_name: String,
    /// The permission level and operational scope assigned to this user.
    pub user_role: UserRole,

    /// The active communication channel to the client, if currently connected.
    /// Stores the `mpsc::Sender` for dispatching network messages and the physical [`ConnectionID`].
    pub active_connection: Option<(Sender<TcpServerMessage>, ConnectionID)>,
    /// A list of engine state topics this session is currently subscribed to.
    pub subscriptions: Vec<(SubscribeTopic, UpdateMode)>,
    
}

#[cfg(test)]
impl ClientSession {
    pub fn new_test(user_name: &str, user_role: UserRole, is_connected: bool) -> Self {
        Self {
            user_name: user_name.into(),
            user_role,
            active_connection: is_connected.then(|| (std::sync::mpsc::channel().0, 1)),
            subscriptions: vec![],
        }
    }
}

/// Locks the sessions for reading. Nobody can log in or out until the returned guard is dropped.
pub fn sessions() -> RwLockReadGuard<'static, Sessions> {
    SERVER_STATE.read().unwrap()
}

/// Tells a user that somebody else has taken channels from them. Users without a connection don't get the message.
pub fn notify_taken(notice: TakenNotice) {
    let sessions = sessions();
    let by = notice.by.display_name(&sessions);

    match notice.to {
        User::Console => {
            let name = notice.name.map_or(String::new(), |name| format!("{name} of "));
            r_log!(Warning, "{} has taken {}{} from the kernel console, its values are suppressed now", by, name, notice.fixture);
        }
        User::Session(token) => {
            if let Some((channel, _)) = sessions.get(&token).and_then(|session| session.active_connection.as_ref()) {
                // The connection can end at any time
                let _ = channel.send(TcpServerMessage::ValuesTaken { fixture: notice.fixture, name: notice.name, by });
            }
        }
    }
}

/// Broadcasts a graceful shutdown announcement to all currently connected clients.
///
/// Iterates through the global [`SERVER_STATE`] and attempts to dispatch a
/// `ShutdownAnnouncement` message via every active connection channel.
pub fn announce_shutdown() {
    let server_state = SERVER_STATE.read().unwrap();
    for connection in server_state.values() {
        if let Some((channel,connection_id)) = connection.active_connection.as_ref() {
            if let Err(e) = channel.send(ShutdownAnnouncement) {
                r_log!(Error,"[Conn {}] Error sending Shutdown-Announcement to channel: {}", connection_id, e);
            }
        }
    }
}