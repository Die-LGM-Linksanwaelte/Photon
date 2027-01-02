use rand::RngExt;
use common::logging::LogLevel::{SuccessEvent, UserError, Warning};
use common::networking::messages::{SessionID, TcpServerMessage};
use common::networking::subscription_objects::SubscribeTopic;
use common::r_log;
use crate::fixture::end_programmer;
use crate::names::is_same_name;
use crate::networking::connection_engine::{sessions_mut, ClientSession, Connection, Sessions};
use crate::networking::subscriptions::{notify_changed, resend_subscriptions};

/// Starts a new session and tells the client its token. Clients that are already logged in keep their session.
///
/// # Arguments
///
/// * `password`      - Has to be empty, because there are no passwords yet.
/// * `new_session`   - The session that is added if the login is successful.
/// * `current_token` - The session that already uses this connection, if any.
/// * `connection`    - The connection of the client.
///
/// Returns the session that uses the connection now, or `None` if the client isn't logged in.
pub(super) fn login(
    password: &str, new_session: ClientSession, current_token: Option<SessionID>, connection: &Connection
) -> Option<SessionID> {
    if let Some(current_token) = current_token {
        r_log!(
            UserError,
            "[Conn {}] User '{}' tried to login, but connection is already logged in with token {}. Ignored.",
            connection.id, new_session.user_name, current_token
        );
        connection.send(TcpServerMessage::LoginFailed { reason: "Already logged in".into() });
        return Some(current_token);
    }

    if !password.is_empty() { //TODO Save password somewhere and read it here
        r_log!(
            UserError, "[Conn {}] User {} wanted to login with wrong password", connection.id, new_session.user_name
        );
        connection.send(TcpServerMessage::LoginFailed { reason: "Wrong password".into() });
        return None;
    }

    let user_name = new_session.user_name.clone();
    let Some(token) = add_session(new_session) else {
        r_log!(UserError, "[Conn {}] User name \"{}\" is already in use", connection.id, user_name);
        connection.send(TcpServerMessage::LoginFailed { reason: "User name already in use".into() });
        return None;
    };

    r_log!(SuccessEvent, "[Conn {}] Logged in with Session-Token {}", connection.id, token);
    connection.send(TcpServerMessage::LoginOk { token });
    Some(token)
}

/// Returns the token of the new session, or `None` if another session has the same user name. Sessions without a
/// connection keep their names too.
fn add_session(session: ClientSession) -> Option<SessionID> {
    let mut sessions = sessions_mut();
    if sessions.values().any(|other| is_same_name(&other.user_name, &session.user_name)) {
        return None;
    }

    let token = unused_token(&sessions);
    sessions.insert(token, session);
    Some(token)
}

fn unused_token(sessions: &Sessions) -> SessionID {
    let mut rng = rand::rng();
    loop {
        let token = rng.random();
        if !sessions.contains_key(&token) {
            return token;
        }
    }
}

/// Resumes an existing session and sends its topics again. An older connection of the session gets kicked.
///
/// # Arguments
///
/// * `token`               - The session that should be resumed.
/// * `clear_subscriptions` - Whether the client doesn't need the topics of the session anymore.
/// * `current_token`       - The session that already uses this connection, if any.
/// * `connection`          - The new connection of the client.
///
/// Returns the session that uses the connection now, or `None` if the client isn't logged in.
pub(super) fn relogin(
    token: SessionID, clear_subscriptions: bool, current_token: Option<SessionID>, connection: &Connection
) -> Option<SessionID> {
    if let Some(current_token) = current_token {
        r_log!(
            UserError, "[Conn {}] User with ID {} wanted to relog with ID {}, but he was logged in. Relogin ignored",
            connection.id, current_token, token
        );
        connection.send(TcpServerMessage::ReloginFailed { reason: "Already logged in".into() });
        return Some(current_token);
    }

    if !resume_session(token, clear_subscriptions, connection) {
        r_log!(Warning, "[Conn {}] User wanted to relogin with ID {}, wich doesnt exist", connection.id, token);
        connection.send(TcpServerMessage::ReloginFailed { reason: "User doesnt exist".into() });
        return None;
    }

    r_log!(SuccessEvent, "[Conn {}] User with ID {} relogged in successfully", connection.id, token);
    connection.send(TcpServerMessage::ReloginOk { token });
    // After the response, so the client already knows that it is logged in
    resend_subscriptions(token);
    // The user has their locks again
    notify_changed(SubscribeTopic::Programmer);
    Some(token)
}

/// Returns whether the session exists.
fn resume_session(token: SessionID, clear_subscriptions: bool, connection: &Connection) -> bool {
    let mut sessions = sessions_mut();
    let Some(session) = sessions.get_mut(&token) else { return false };

    if let Some(old_connection) = session.active_connection.replace(connection.clone()) {
        old_connection.send(TcpServerMessage::Kicked {
            reason: "Newer Connection relogged in with same token".into()
        });
        r_log!(
            Warning,
            "[Conn {}] User was kicked due to newer Connection with same token {}. Killed old Connection {}",
            connection.id, token, old_connection.id
        );
    }
    if clear_subscriptions {
        session.subscriptions.clear();
    }
    true
}

/// Ends a session together with its programmer. Also confirmed if the client wasn't logged in.
///
/// # Arguments
///
/// * `current_token` - The session that uses this connection, if any.
/// * `connection`    - The connection of the client.
pub(super) fn logout(current_token: Option<SessionID>, connection: &Connection) {
    if let Some(token) = current_token {
        sessions_mut().remove(&token);
        let _ = end_programmer(token.into());
        r_log!(SuccessEvent, "[Conn {}] Client logged out successfully", connection.id);
    }

    connection.send(TcpServerMessage::LogoutOk);
}
