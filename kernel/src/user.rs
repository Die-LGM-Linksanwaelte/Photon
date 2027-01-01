use common::networking::messages::{SessionID, UserRole};
use crate::networking::{ClientSession, Sessions};

/// Somebody who can execute commands. The identity stays the same if a client reconnects with its token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum User {
    /// The kernel console, which has no login
    Console,
    Session(SessionID),
}

impl From<SessionID> for User {
    fn from(session: SessionID) -> Self {
        Self::Session(session)
    }
}

impl User {
    /// The only client that is connected, or `None` if there are none or multiple.
    pub fn single_client(sessions: &Sessions) -> Option<Self> {
        let mut connected = sessions.iter().filter(|(_, session)| session.active_connection.is_some());

        match (connected.next(), connected.next()) {
            (Some((token, _)), None) => Some(Self::Session(*token)),
            _ => None,
        }
    }

    /// The kernel console is always connected.
    pub fn is_connected(self, sessions: &Sessions) -> bool {
        self == Self::Console || self.session(sessions).is_some_and(|session| session.active_connection.is_some())
    }

    /// Whether the user must never change the output.
    pub fn is_always_blind(self, sessions: &Sessions) -> bool {
        self.session(sessions).is_some_and(|session| session.user_role == UserRole::BlindProgrammer)
    }

    /// Whether the user has logged in with this name, regardless of upper and lower case. Names don't have to be unique.
    pub fn has_name(self, name: &str, sessions: &Sessions) -> bool {
        self.session(sessions).is_some_and(|session| session.user_name.to_lowercase() == name.to_lowercase())
    }

    /// A name that can be displayed to other users
    pub fn display_name(self, sessions: &Sessions) -> String {
        match self {
            Self::Console => "the kernel console".to_string(),
            Self::Session(_) => self.session(sessions)
                .map_or("a former user".to_string(), |session| format!("\"{}\"", session.user_name)),
        }
    }

    fn session(self, sessions: &Sessions) -> Option<&ClientSession> {
        match self {
            Self::Console => None,
            Self::Session(token) => sessions.get(&token),
        }
    }
}
