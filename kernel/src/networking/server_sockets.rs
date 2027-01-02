use std::io;
use std::io::ErrorKind;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;
use common::{r_debug_log, r_log};
use common::logging::LogLevel::*;
use common::networking::message_io::{read_message, write_message};
use common::networking::messages::{SessionID, TcpClientMessage, TcpServerMessage};
use common::networking::subscription_objects::SubscribeTopic;
use crate::networking::connection_engine::{sessions_mut, Connection, ConnectionID};
use crate::networking::handshake::{check_version_compatibility, HandshakeError};
use crate::networking::request_handling::handle_message;
use crate::networking::subscriptions::notify_changed;

/// Maximum size in bytes of a message from a client that is not logged in, including the handshake.
pub(super) const MAX_MESSAGE_SIZE_LOGGED_OUT: usize = 4 * 1024;

/// Maximum size in bytes of a message from a logged-in client. Has to be large enough for a whole GDTF file.
const MAX_MESSAGE_SIZE_LOGGED_IN: usize = 256 * 1024 * 1024;

/// Thread-safe atomic counter used to generate unique [`ConnectionID`]s for incoming clients.
static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

/// Binds the TCP server socket to the specified port and spawns the main incoming connection listener loop.
///
/// If binding fails (e.g., because another instance is already running), an error is logged and the process exits.
///
/// # Arguments
///
/// * `port` - The network port number on which the server should listen for incoming client connections.
pub fn activate_socket(port: u16) {
    let address = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&address).unwrap_or_else(|e| {
        r_log!(
            Error,
            "CRITICAL: Failed to bind TCP socket on address {}. Is another kernel instance already running? \
            To change port, use --port [port]. OS Error: {}",
            address, e
        );
        // Give the Logger time to do its thing
        thread::sleep(Duration::from_millis(50));
        std::process::exit(1);
    });

    r_log!(Info, "Listening on {} for Clients", listener.local_addr().unwrap());
    thread::spawn(move || accept_clients(listener));
}

/// Gives every new client a unique [`ConnectionID`] and its own worker thread.
fn accept_clients(listener: TcpListener) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let connection_id = NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed);
                let address = stream.peer_addr().unwrap();
                r_log!(SuccessEvent, "[Conn {}] New client connected: {}", connection_id, address);

                thread::spawn(move || handle_client(stream, connection_id));
            }
            Err(e) => r_log!(Error, "Got error trying to establish connection : {}", e),
        }
    }
}

/// Orchestrates the lifecycle of an individual client connection.
///
/// Performs the initial protocol handshake and version compatibility check, and runs parallel reader and writer
/// threads for the stream.
///
/// # Arguments
///
/// * `stream`        - The active `TcpStream` associated with the connected client.
/// * `connection_id` - The unique identifier assigned to this physical connection.
fn handle_client(mut stream: TcpStream, connection_id: ConnectionID) {
    // Otherwise TCP holds back small messages until the client has confirmed the previous one, which can take 40 ms
    if let Err(e) = stream.set_nodelay(true) {
        r_log!(Warning, "[Conn {}] Messages can be delayed, because TCP_NODELAY can't be set: {}", connection_id, e);
    }

    match check_version_compatibility(&mut stream) {
        Ok(()) => r_log!(Info, "[Conn {}] Versions match. Handshake completed.", connection_id),
        Err(HandshakeError::InvalidData(e)) => {
            r_log!(Error, "[Conn {}] Handshake Error: {}. Connection Closed.", connection_id, e);
            return;
        }
        Err(HandshakeError::VersionMismatch { client_version, server_version }) => {
            r_log!(
                Warning, "[Conn {}] Version Mismatch: Client: {}, Server: {}. Connection Closed",
                connection_id, client_version, server_version
            );
            return;
        }
    }

    let (sender, receiver) = mpsc::channel();
    let write_stream = stream.try_clone().unwrap();
    thread::spawn(move || send_messages(receiver, write_stream, connection_id));

    receive_messages(&mut stream, &Connection { id: connection_id, sender });
}

/// Receives and handles the messages of a client until the connection ends. The session stays available afterwards, so
/// the client can resume it.
///
/// # Arguments
///
/// * `stream`     - A mutable reference to the client's `TcpStream`.
/// * `connection` - Used to answer the client.
fn receive_messages(stream: &mut TcpStream, connection: &Connection) {
    let mut token: Option<SessionID> = None;

    loop {
        let max_size = if token.is_some() { MAX_MESSAGE_SIZE_LOGGED_IN } else { MAX_MESSAGE_SIZE_LOGGED_OUT };
        let bytes = match read_message(stream, max_size) {
            Ok(bytes) => bytes,
            Err(e) => {
                handle_read_error(e, token.is_some(), connection);
                break;
            }
        };

        match bincode::deserialize::<TcpClientMessage>(&bytes) {
            Ok(message) => {
                r_debug_log!(Info, "[Conn {}] Received Enum: {:?}", connection.id, message);
                token = handle_message(message, token, connection);
            }
            Err(e) => r_log!(Error, "[Conn {}] Ignoring invalid message: {}", connection.id, e),
        }
    }

    if let Some(token) = token {
        disconnect_session(token, connection.id);
    }
    r_debug_log!(Info, "The Read-Thread  {} is dead! Long live the Read-Thread!", connection.id);
}

/// Logs why no further message could be read, and kicks the client if it sent a too large message.
///
/// # Arguments
///
/// * `error`        - The error that occurred while reading.
/// * `is_logged_in` - Whether the client is currently logged in.
/// * `connection`   - The connection that has caused the error.
fn handle_read_error(error: io::Error, is_logged_in: bool, connection: &Connection) {
    match error.kind() {
        ErrorKind::UnexpectedEof if is_logged_in => {
            r_log!(Error, "[Conn {}] Client disconnected without logging out. Session is still active", connection.id);
        }
        ErrorKind::UnexpectedEof => {
            r_log!(SuccessEvent, "[Conn {}] Client disconnected successfully", connection.id);
        }
        ErrorKind::InvalidData => {
            r_log!(Error, "[Conn {}] Kicking client: {}", connection.id, error);
            // The write thread closes the connection afterwards
            connection.send(TcpServerMessage::Kicked { reason: error.to_string() });
        }
        _ => r_log!(Error, "[Conn {}] Connection error: {}", connection.id, error),
    }
}

/// Marks a session as disconnected, unless the client has already resumed it with a newer connection.
///
/// # Arguments
///
/// * `token`         - The session that has used the connection.
/// * `connection_id` - The connection that has ended.
fn disconnect_session(token: SessionID, connection_id: ConnectionID) {
    let mut sessions = sessions_mut();
    let Some(session) = sessions.get_mut(&token) else { return };

    match session.active_connection.as_ref().map(|connection| connection.id) {
        Some(active_id) if active_id == connection_id => {
            session.active_connection = None;
            // The locks of the user are gone
            notify_changed(SubscribeTopic::Programmer);
            r_log!(Info, "[Conn {}] Cleanup complete. Session {} is now sleeping", connection_id, token);
        }
        Some(active_id) => r_log!(
            Info, "[Conn {}] Cleanup for Session {} aborted. Session already has new Connection {}",
            connection_id, token, active_id
        ),
        None => r_log!(
            Info, "[Conn {}] Cleanup for Session {} aborted. Session is already sleeping.", connection_id, token
        ),
    }
}

/// Sends all queued messages to the client, until an error occurs or the client gets kicked.
///
/// # Arguments
///
/// * `messages`      - The receiver channel for pulling queued server-to-client messages.
/// * `stream`        - The isolated `TcpStream` clone dedicated to writing data.
/// * `connection_id` - The unique identifier of this connection.
fn send_messages(messages: Receiver<TcpServerMessage>, mut stream: TcpStream, connection_id: ConnectionID) {
    for message in messages {
        if let Err(e) = write_message(&mut stream, &message) {
            r_log!(Warning, "[Conn {}] Got error while sending to Client: {} Stopped write-Thread", connection_id, e);
            break;
        }
        if let TcpServerMessage::Kicked { reason } = message {
            r_log!(Info, "[Conn {}] Write thread terminating because client was kicked: {}", connection_id, reason);
            break;
        }
    }

    //Thread the Ripper, we kill the read-thread with us
    let _ = stream.shutdown(Shutdown::Both);
    r_debug_log!(Info, "The Write-Thread {} is dead! Long live the Write-Thread!", connection_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use common::networking::fetch_objects::{FetchPayload, FetchTopic};
    use common::networking::import_objects::{FileContent, GdtfSource, ImportRequest, ImportResult};
    use common::networking::messages::{get_protocol_version, HandshakeRequest, HandshakeResponse, UserRole};
    use common::networking::messages::TcpServerMessage::CommandOutput;
    use common::networking::subscription_objects::{TopicPayload, UpdateMode};
    use crate::gdtf::{init_storage, test_gdtf, GdtfStorage};
    use common::fixture::{FixtureSummary, FixtureTypeId};
    use crate::networking::{on_dmx_config_update, on_fixtures_update};
    use crate::networking::update_schedule::MIN_UPDATE_INTERVAL;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    fn send(stream: &mut TcpStream, message: &impl Serialize) {
        write_message(stream, message).unwrap();
    }

    fn send_bytes(stream: &mut TcpStream, bytes: &[u8]) {
        stream.write_all(&(bytes.len() as u32).to_be_bytes()).unwrap();
        stream.write_all(bytes).unwrap();
    }

    fn receive<T: DeserializeOwned>(stream: &mut TcpStream) -> T {
        bincode::deserialize(&read_message(stream, MAX_MESSAGE_SIZE_LOGGED_IN).unwrap()).unwrap()
    }

    /// Starts the handling of a single client and completes its handshake
    fn connect() -> TcpStream {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (server, _) = listener.accept().unwrap();
        thread::spawn(move || handle_client(server, NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed)));

        let (protocol_hash, client_version) = get_protocol_version();
        send(&mut client, &HandshakeRequest { magic_string: "PHOTON".into(), protocol_hash, client_version });
        assert!(matches!(receive(&mut client), HandshakeResponse::Ok));
        client
    }

    /// Uses a new name each time, because all tests share the same sessions.
    fn login(client: &mut TcpStream) {
        let user_name = format!("user {}", client.local_addr().unwrap());
        send(client, &TcpClientMessage::Login {
            password: String::new(), user_name, user_role: UserRole::Programmer
        });
        assert!(matches!(receive(client), TcpServerMessage::LoginOk { .. }));
    }

    fn assert_kicked(client: &mut TcpStream, expected_reason: &str) {
        match receive(client) {
            TcpServerMessage::Kicked { reason } => assert!(reason.contains(expected_reason), "{reason}"),
            other => panic!("Expected Kicked, got {other:?}"),
        }
        assert_eq!(read_message(client, 1).unwrap_err().kind(), ErrorKind::UnexpectedEof);
    }

    #[test]
    fn invalid_messages_are_ignored() {
        let mut client = connect();
        send_bytes(&mut client, &[255; 8]);
        login(&mut client);

        send_bytes(&mut client, &[255; 8]);
        send(&mut client, &TcpClientMessage::ExecuteCommand { command: "help".into(), response_id: 7 });
        assert!(matches!(receive(&mut client), CommandOutput { response_id: 7, .. }));
    }

    #[test]
    fn user_names_are_unique() {
        let login_as = |client: &mut TcpStream, name: &str| {
            send(client, &TcpClientMessage::Login {
                password: String::new(), user_name: name.into(), user_role: UserRole::Programmer
            });
            match receive(client) {
                TcpServerMessage::LoginOk { .. } => None,
                TcpServerMessage::LoginFailed { reason } => Some(reason),
                other => panic!("Expected an answer to the login, got {other:?}"),
            }
        };
        let (mut first, mut second) = (connect(), connect());

        assert_eq!(login_as(&mut first, "Unique"), None);
        assert_eq!(login_as(&mut second, "unique"), Some("User name already in use".into()));

        // The session still exists without its connection
        drop(first);
        assert_eq!(login_as(&mut second, "Unique"), Some("User name already in use".into()));
        assert_eq!(login_as(&mut second, "Unique2"), None);
    }

    #[test]
    fn rejected_logins_are_answered_once_and_keep_the_session() {
        let mut client = connect();
        let try_login = |client: &mut TcpStream, password: &str| {
            send(client, &TcpClientMessage::Login {
                password: password.into(), user_name: "test".into(), user_role: UserRole::Programmer
            });
            match receive(client) {
                TcpServerMessage::LoginFailed { reason } => reason,
                other => panic!("Expected LoginFailed, got {other:?}"),
            }
        };

        assert_eq!(try_login(&mut client, "wrong"), "Wrong password");
        login(&mut client);
        assert_eq!(try_login(&mut client, ""), "Already logged in");
        assert_eq!(try_login(&mut client, "wrong"), "Already logged in");

        send(&mut client, &TcpClientMessage::ExecuteCommand { command: "help".into(), response_id: 7 });
        assert!(matches!(receive(&mut client), CommandOutput { response_id: 7, .. }));
    }

    #[test]
    fn unsubscribed_clients_get_no_updates() {
        let mut client = connect();
        login(&mut client);
        let run_command = |client: &mut TcpStream| {
            send(client, &TcpClientMessage::ExecuteCommand { command: "help".into(), response_id: 7 });
        };

        send(&mut client, &TcpClientMessage::Subscribe {
            topic: SubscribeTopic::DMXConfiguration, update_mode: UpdateMode::OnChange
        });
        assert!(matches!(receive(&mut client), TcpServerMessage::TopicUpdate { .. }));
        on_dmx_config_update(vec![]);
        assert!(matches!(receive(&mut client), TcpServerMessage::TopicUpdate { .. }));

        send(&mut client, &TcpClientMessage::Unsubscribe { topic: SubscribeTopic::DMXConfiguration });
        // Its answer proves that the kernel has handled the message before
        run_command(&mut client);
        assert!(matches!(receive(&mut client), CommandOutput { .. }));

        on_dmx_config_update(vec![]);
        // The update would be delayed, because the last one was just sent
        thread::sleep(MIN_UPDATE_INTERVAL * 2);
        run_command(&mut client);
        assert!(matches!(receive(&mut client), CommandOutput { .. }));
    }

    #[test]
    fn subscribers_get_all_fixtures() {
        let mut client = connect();
        login(&mut client);
        let receive_fixtures = |client: &mut TcpStream| match receive(client) {
            TcpServerMessage::TopicUpdate { data: TopicPayload::Fixtures(fixtures) } => fixtures,
            other => panic!("Expected the fixtures, got {other:?}"),
        };

        send(&mut client, &TcpClientMessage::Subscribe {
            topic: SubscribeTopic::Fixtures, update_mode: UpdateMode::OnChange
        });
        assert!(receive_fixtures(&mut client).is_empty());

        let fixtures = vec![FixtureSummary {
            name: "A".into(),
            fixture_type: "Head".into(),
            type_id: FixtureTypeId(0),
            addresses: vec![(0, 0)],
            parent: None,
        }];
        on_fixtures_update(fixtures.clone());
        assert_eq!(receive_fixtures(&mut client), fixtures);
    }

    #[test]
    fn resumed_sessions_get_their_topics_again() {
        let mut client = connect();
        send(&mut client, &TcpClientMessage::Login {
            password: String::new(), user_name: "test".into(), user_role: UserRole::Programmer
        });
        let TcpServerMessage::LoginOk { token } = receive(&mut client) else { panic!("Expected LoginOk") };
        send(&mut client, &TcpClientMessage::Subscribe {
            topic: SubscribeTopic::DMXConfiguration, update_mode: UpdateMode::OnChange
        });
        assert!(matches!(receive(&mut client), TcpServerMessage::TopicUpdate { .. }));
        drop(client);

        let mut client = connect();
        send(&mut client, &TcpClientMessage::Relogin { user_id: token, clear_subscriptions: false });
        assert!(matches!(receive(&mut client), TcpServerMessage::ReloginOk { .. }));
        assert!(matches!(receive(&mut client), TcpServerMessage::TopicUpdate { .. }));
        drop(client);

        let mut client = connect();
        send(&mut client, &TcpClientMessage::Relogin { user_id: token, clear_subscriptions: true });
        assert!(matches!(receive(&mut client), TcpServerMessage::ReloginOk { .. }));
        send(&mut client, &TcpClientMessage::ExecuteCommand { command: "help".into(), response_id: 7 });
        assert!(matches!(receive(&mut client), CommandOutput { .. }));
    }

    #[test]
    fn large_messages_are_only_allowed_after_the_login() {
        let large_message = TcpClientMessage::ExecuteCommand { command: "x".repeat(10_000), response_id: 7 };
        let announced_len = (bincode::serialized_size(&large_message).unwrap() as u32).to_be_bytes();

        let mut client = connect();
        client.write_all(&announced_len).unwrap();
        assert_kicked(&mut client, "exceeds the limit");

        let mut client = connect();
        login(&mut client);
        send(&mut client, &large_message);
        assert!(matches!(receive(&mut client), CommandOutput { response_id: 7, .. }));
    }

    fn fetch_from_kernel(client: &mut TcpStream, topic: FetchTopic) -> Result<FetchPayload, String> {
        send(client, &TcpClientMessage::Fetch { topic, response_id: 5 });
        match receive(client) {
            TcpServerMessage::FetchResult { result, response_id: 5 } => result,
            other => panic!("Expected FetchResult, got {other:?}"),
        }
    }

    fn fetch_gdtf_names(client: &mut TcpStream) -> Vec<String> {
        match fetch_from_kernel(client, FetchTopic::Current(SubscribeTopic::Gdtfs)) {
            Ok(FetchPayload::Current(payload)) => gdtf_names(payload),
            other => panic!("Expected the GDTFs, got {other:?}"),
        }
    }

    fn receive_gdtf_names(client: &mut TcpStream) -> Vec<String> {
        match receive(client) {
            TcpServerMessage::TopicUpdate { data } => gdtf_names(data),
            other => panic!("Expected TopicUpdate, got {other:?}"),
        }
    }

    fn gdtf_names(payload: TopicPayload) -> Vec<String> {
        match payload {
            TopicPayload::Gdtfs(gdtfs) => gdtfs.into_iter().map(|(_, info)| info.name).collect(),
            other => panic!("Expected the GDTFs, got {other:?}"),
        }
    }

    fn import(client: &mut TcpStream, bytes: Vec<u8>) {
        let request = ImportRequest::Gdtf(GdtfSource::File(FileContent(bytes)));
        send(client, &TcpClientMessage::Import { request, response_id: 3 });
    }

    fn receive_import_result(client: &mut TcpStream) -> Result<ImportResult, String> {
        match receive(client) {
            TcpServerMessage::ImportFinished { result, response_id: 3 } => result,
            other => panic!("Expected ImportFinished, got {other:?}"),
        }
    }

    #[test]
    fn gdtfs_can_be_imported_and_fetched() {
        let folder = std::env::temp_dir().join(format!("photon-{}-import", std::process::id()));
        init_storage(GdtfStorage::open(folder.clone()));
        let mut client = connect();
        login(&mut client);
        let mut subscriber = connect();
        login(&mut subscriber);
        send(&mut subscriber, &TcpClientMessage::Subscribe {
            topic: SubscribeTopic::Gdtfs, update_mode: UpdateMode::OnChange
        });
        assert!(receive_gdtf_names(&mut subscriber).is_empty());

        import(&mut client, b"no gdtf".to_vec());
        assert!(receive_import_result(&mut client).unwrap_err().contains("Invalid GDTF"));
        assert!(fetch_gdtf_names(&mut client).is_empty());

        import(&mut client, test_gdtf("Spot"));
        let ImportResult::Gdtf(details) = receive_import_result(&mut client).unwrap();
        assert_eq!(details.info.name, "Spot");
        assert_eq!(fetch_gdtf_names(&mut client), ["Spot"]);
        assert_eq!(receive_gdtf_names(&mut subscriber), ["Spot"]);

        match fetch_from_kernel(&mut client, FetchTopic::GdtfDetails { hash: details.hash.clone() }) {
            Ok(FetchPayload::GdtfDetails(fetched)) => assert_eq!(fetched, details),
            other => panic!("Expected the details, got {other:?}"),
        }
        let unknown_hash = "0".repeat(64).try_into().unwrap();
        let error = fetch_from_kernel(&mut client, FetchTopic::GdtfDetails { hash: unknown_hash }).unwrap_err();
        assert!(error.contains("There is no GDTF"));

        std::fs::remove_dir_all(folder).unwrap();
    }
}
