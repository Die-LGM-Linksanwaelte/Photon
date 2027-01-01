use std::io;
use std::io::{ErrorKind, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::thread;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::mpsc::{Receiver,Sender};
use std::time::Duration;
use rand::{RngExt};
use common::{r_log, r_debug_log};
use common::logging::LogLevel::*;
use common::networking::fetch_objects::{FetchPayload, FetchTopic};
use common::networking::import_objects::{ImportRequest, ImportResult};
use common::networking::messages::{HandshakeRequest, HandshakeResponse, SessionID, TcpClientMessage, TcpServerMessage};
use common::networking::messages::TcpServerMessage::{CommandOutput, ImplicitCommandOutput, LogoutOk};
use common::networking::subscription_objects::{SubscribeTopic, UpdateMode};
use crate::networking::connection_engine::{ClientSession, ConnectionID, NEXT_CONNECTION_ID, SERVER_STATE};
use crate::networking::message_reader::{read_message, MAX_MESSAGE_SIZE_LOGGED_IN, MAX_MESSAGE_SIZE_LOGGED_OUT};
use crate::networking::subscriptions::{add_subscription, current_payload, notify_changed, remove_subscription, resend_subscriptions};
use crate::fixture::{end_programmer, get_feature_catalog};
use crate::user::User;
use crate::gdtf::{gdtf_details, import_gdtf};
use crate::cli::run_command;
use crate::cli::execute_implicit_cli_action;

/// Binds the TCP server socket to the specified port and spawns the main incoming connection listener loop.
///
/// If binding fails (e.g., because another instance is already running), an error is logged and the process exits.
/// Every accepted connection is assigned a unique [`ConnectionID`] and dispatched to its own dedicated worker thread.
///
/// # Arguments
///
/// * `port` - The network port number on which the server should listen for incoming client connections.
pub fn activate_socket(port: u16) {
    let address = format!("0.0.0.0:{}", port);
    let listener = match TcpListener::bind(&address) {
        Ok(l) => l,
        Err(e) => {
            r_log!(Error,"CRITICAL: Failed to bind TCP socket on address {}. Is another kernel instance already \
                    running? To change port, use --port [port]. OS Error: {}",address, e);
            // Give the Logger time to do its thing
            thread::sleep(Duration::from_millis(50));
            std::process::exit(1);
        }
    };

    r_log!(Info,"Listening on {} for Clients", listener.local_addr().unwrap());

    thread::spawn(move|| {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let connection_id = NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed);
                    r_log!(SuccessEvent,"[Conn {}] New client connected: {}",
                        connection_id, stream.peer_addr().unwrap());

                    thread::spawn(move || {
                        handle_client(stream, connection_id);
                    });
                }
                Err(e) => {
                    r_log!(Error,"Got error trying to establish connection : {}", e);
                }
            }
        }
    });
}

/// Orchestrates the lifecycle of an individual client connection.
///
/// Performs the initial protocol handshake and version compatibility check, establishes
/// independent channels for asynchronous communication, and spawns parallel reader and writer
/// threads for the stream.
///
/// # Arguments
///
/// * `stream`        - The active `TcpStream` associated with the connected client.
/// * `connection_id` - The unique identifier assigned to this physical connection.
fn handle_client(mut stream: TcpStream, connection_id: ConnectionID) {
    // Otherwise TCP holds back small messages until the client has confirmed the previous one, which can take 40 ms
    if let Err(e) = stream.set_nodelay(true) {
        r_log!(Warning,"[Conn {}] Messages can be delayed, because TCP_NODELAY can't be set: {}", connection_id, e);
    }

    match check_version_compatibility(&mut stream) {
        Err(HandshakeError::InvalidData(e)) => {
            r_log!(Error,"[Conn {}] Handshake Error: {}. Connection Closed.", connection_id, e);
            return;
        }

        Err(HandshakeError::VersionMismatch {client_version, server_version}) => {
            r_log!(Warning,"[Conn {}] Version Mismatch: Client: {}, Server: {}. Connection Closed",
                     connection_id, client_version, server_version);
            return;
        }

        Ok(()) => {
            r_log!(Info,"[Conn {}] Versions match. Handshake completed.", connection_id);
        }
    }

    let (tx_channel, rx_channel) = mpsc::channel::<TcpServerMessage>();
    let write_stream = stream.try_clone().unwrap();

    thread::spawn(move|| {
        write_thread(rx_channel, write_stream, connection_id);
    });


    read_thread(&mut stream, connection_id, &tx_channel);

}

/// Represents possible errors that can occur during the client handshake phase.
enum HandshakeError {
    VersionMismatch {
        server_version: String,
        client_version: String,
    },
    InvalidData(String),
}

/// Validates the initial handshake packet sent by a newly connected client.
///
/// Verifies the custom magic string protocol identifier, deserializes the client's version details,
/// compares the protocol hash against the running server version, and transmits the appropriate
/// [`HandshakeResponse`] back across the stream.
///
/// # Arguments
///
/// * `stream` - A mutable reference to the client's `TcpStream`.
fn check_version_compatibility(stream: &mut TcpStream) -> Result<(), HandshakeError> {
    let bytes = read_message(stream, MAX_MESSAGE_SIZE_LOGGED_OUT)
        .map_err(|e| HandshakeError::InvalidData(format!("Read Error: {}", e)))?;

    match bincode::deserialize::<HandshakeRequest>(&bytes) {
        Ok(request) => {
            if request.magic_string != "PHOTON" {
                return Err(HandshakeError::InvalidData("Wrong magic string. Client is not a Photon client".into()));
            }

            let (server_hash, server_version) = common::networking::messages::get_protocol_version();

            if request.protocol_hash != server_hash {
                let response = HandshakeResponse::Mismatch {
                    server_version: server_version.clone(),
                };

                let payload = bincode::serialize(&response).unwrap();
                let len = payload.len() as u32;

                stream.write_all(&len.to_be_bytes()).unwrap();
                stream.write_all(&payload).unwrap();

                Err(HandshakeError::VersionMismatch {
                    server_version,
                    client_version: request.client_version
                })
            } else {
                let response = HandshakeResponse::Ok;
                let payload = bincode::serialize(&response).unwrap();
                let len = payload.len() as u32;
                stream.write_all(&len.to_be_bytes()).unwrap();
                stream.write_all(&payload).unwrap();

                Ok(())
            }

        }
        Err(_) => Err(HandshakeError::InvalidData("Couldnt deserialize handshake".into())),
    }

}

/// Continuously reads, deserializes, and processes incoming messages from an active client connection.
///
/// Handles session authorization enforcement, delegates requests to appropriate message handlers,
/// and performs cleanup operations (updating session status to sleeping) when the client disconnects.
///
/// # Arguments
///
/// * `stream`        - A mutable reference to the client's `TcpStream`.
/// * `connection_id` - The unique identifier of this connection.
/// * `tx_channel`    - The message sender channel used to push asynchronous server responses to the tcp writer thread.
fn read_thread(stream: &mut TcpStream, connection_id: ConnectionID, tx_channel: &Sender<TcpServerMessage>) {
    let mut token: Option<SessionID> = None;

    loop {
        let max_size = if token.is_some() { MAX_MESSAGE_SIZE_LOGGED_IN } else { MAX_MESSAGE_SIZE_LOGGED_OUT };

        let bytes = match read_message(stream, max_size) {
            Ok(bytes) => bytes,
            Err(e) => {
                handle_read_error(e, connection_id, token.is_some(), tx_channel);
                break;
            }
        };

        let msg = match bincode::deserialize::<TcpClientMessage>(&bytes) {
            Ok(msg) => msg,
            Err(e) => {
                r_log!(Error, "[Conn {}] Ignoring invalid message: {}", connection_id, e);
                continue;
            }
        };
        r_debug_log!(Info,"[Conn {}] Received Enum: {:?}", connection_id, msg);

        token = update_login_status(&msg, token, &tx_channel, connection_id);

        let Some(_) = token else {
            if !matches!(msg, TcpClientMessage::Logout | TcpClientMessage::Relogin {..} | TcpClientMessage::Login {..}){
                r_log!(UserError,"[Conn {}] Message discarded: Client is not authorized.", connection_id);
                let _ = tx_channel.send(TcpServerMessage::Unauthenticated);
            }
            continue
        };

        match msg {
            TcpClientMessage::Login { .. } | TcpClientMessage::Relogin { .. } => {
                //Already got handled by update_login_status
            },
            TcpClientMessage::Logout => { unreachable!() },

            _ => {
                if let Some(response) = handle_messages(msg, connection_id, token.unwrap(), tx_channel) {
                    if let Err(e) = tx_channel.send(response) {
                        r_log!(Error,"[Conn {}] Got error while sending response to channel: {}", connection_id, e);
                    }
                }
            }
        }
    }

    //Clean Up
    if let Some(token) = token {
        let mut state = SERVER_STATE.write().unwrap();
        if let Some(session) = state.get_mut(&token) {
            match session.active_connection.as_ref().map(|tuple| tuple.1) {
                Some(active_id) if active_id == connection_id => {
                    session.active_connection = None;
                    // The locks of the user are gone
                    notify_changed(SubscribeTopic::Programmer);
                    r_log!(Info,"[Conn {}] Cleanup complete. Session {} is now sleeping", connection_id, token);
                }

                Some(active_id) => {
                    r_log!(Info,"[Conn {}] Cleanup for Session {} aborted. Session already has new Connection {}",
                             connection_id, token, active_id);
                }

                None => {
                    r_log!(Info,"[Conn {}] Cleanup for Session {} aborted. Session is already sleeping.",
                             connection_id, token);
                }
            }
        };
    }
    r_debug_log!(Info,"The Read-Thread  {} is dead! Long live the Read-Thread!", connection_id);
}

/// Logs why no further message could be read, and kicks the client if it sent a too large message.
///
/// # Arguments
///
/// * `error`         - The error that occurred while reading.
/// * `connection_id` - The unique identifier of this connection.
/// * `is_logged_in`  - Whether the client is currently logged in.
/// * `tx_channel`    - The message sender channel of this connection.
fn handle_read_error(
    error: io::Error, connection_id: ConnectionID, is_logged_in: bool, tx_channel: &Sender<TcpServerMessage>
) {
    match error.kind() {
        ErrorKind::UnexpectedEof if is_logged_in => {
            r_log!(Error, "[Conn {}] Client disconnected without logging out. Session is still active", connection_id);
        }
        ErrorKind::UnexpectedEof => {
            r_log!(SuccessEvent, "[Conn {}] Client disconnected successfully", connection_id);
        }
        ErrorKind::InvalidData => kick_client(error.to_string(), connection_id, tx_channel),
        _ => {
            r_log!(Error, "[Conn {}] Connection error: {}", connection_id, error);
        }
    }
}

/// Tells the client why it gets kicked. The write thread closes the connection afterwards.
///
/// # Arguments
///
/// * `reason`        - The reason shown to the client.
/// * `connection_id` - The unique identifier of this connection.
/// * `tx_channel`    - The message sender channel of this connection.
fn kick_client(reason: String, connection_id: ConnectionID, tx_channel: &Sender<TcpServerMessage>) {
    r_log!(Error, "[Conn {}] Kicking client: {}", connection_id, reason);
    let _ = tx_channel.send(TcpServerMessage::Kicked { reason });
}

/// Manages outgoing data serialization and transmission to the client on a dedicated background thread.
///
/// Listens on the receive channel for outbound [`TcpServerMessage`] objects, serializes them,
/// writes their length-prefixed binary representations to the TCP stream, and terminates upon
/// encountering transmission errors or a kick notification.
///
/// # Arguments
///
/// * `rx_channel`    - The receiver channel for pulling queued server-to-client messages.
/// * `write_stream`  - The isolated `TcpStream` clone dedicated to writing data.
/// * `connection_id` - The unique identifier of this connection.
fn write_thread(rx_channel: Receiver<TcpServerMessage>, mut write_stream: TcpStream, connection_id: ConnectionID) {
    while let Ok(message) = rx_channel.recv() {
        match bincode::serialize(&message) {
            Ok(serialized_response) => {
                let len = serialized_response.len() as u32;

                if let Err(e) = write_stream.write_all(&len.to_be_bytes()) {
                    r_log!(Warning,"[Conn {}] Got error while sending len to Client: {} Stopped write-Thread",
                             connection_id, e);
                    break;
                }

                if let Err(e) = write_stream.write_all(&serialized_response) {
                    r_log!(Warning,"[Conn {}] Got error while sending to Client: {} Stopped write-Thread",
                             connection_id, e);
                    break;
                }
            }

            Err(e) => {
                r_log!(Error,"[Conn {}] Got error while serializing response: {}", connection_id, e);
                break;
            }
        }

        if let TcpServerMessage::Kicked { reason } = message {
            r_log!(Info,"[Conn {}] Write thread terminating because client was kicked: {}", connection_id, reason);

            break;
        }
    }

    //Thread the Ripper, we kill the read-thread with us
    let _ = write_stream.shutdown(Shutdown::Both);
    r_debug_log!(Info,"The Write-Thread {} is dead! Long live the Write-Thread!", connection_id);
}

/// Evaluates authentication-related client messages (`Login`, `Relogin`, `Logout`) and updates global session states
/// (via return).
///
/// # Arguments
///
/// * `message`       - The incoming client message payload.
/// * `old_token`     - The existing session token associated with this connection context, if any.
/// * `tx_channel`    - The transmission channel to send immediate auth feedback.
/// * `connection_id` - The unique identifier of the connection.
fn update_login_status(
    message: &TcpClientMessage, old_token: Option<SessionID>, tx_channel: &Sender<TcpServerMessage>,
    connection_id:ConnectionID
) -> Option<SessionID> {
    let (new_token, response) = match message {
        TcpClientMessage::Login {password, user_name, user_role }  => {
            if let Some(real_old_token) = old_token {
                r_log!(UserError,
                    "[Conn {}] User '{}' tried to login, but connection is already logged in with token {}. Ignored.",
                    connection_id, user_name, real_old_token);
            }

            if password == "" {//TODO Save password somewhere and read it here
                let mut state = SERVER_STATE.write().unwrap();

                let mut rng = rand::rng();
                let new_token = loop {
                    let token:SessionID = rng.random();

                    if !state.contains_key(&token) {
                        break token;
                    }

                };

                state.insert(new_token, ClientSession {
                    user_name: user_name.clone(),
                    user_role: *user_role,
                    active_connection: Some((tx_channel.clone(), connection_id)),
                    subscriptions: vec![]
                });

                r_log!(SuccessEvent,"[Conn {}] Logged in with Session-Token {}", connection_id, new_token);

                (Some(new_token), Some(TcpServerMessage::LoginOk { token: new_token }))
            } else {
                r_log!(UserError,"[Conn {}] User {} wanted to login with wrong password",
                         connection_id, user_name);
                let _ = tx_channel.send(TcpServerMessage::LoginFailed {
                    reason: String::from("Wrong password")
                });

                (None, Some(TcpServerMessage::LoginFailed { reason: "Wrong password".into() }))
            }
        }

        TcpClientMessage::Relogin {user_id, clear_subscriptions} => {
            if let Some(old_token) = old_token {
                r_log!(UserError,"[Conn {}] User with ID {} wanted to relog with ID {}, but he was logged \
                in. Relogin ignored", connection_id, old_token, user_id);
                (Some(old_token), Some(TcpServerMessage::ReloginFailed { reason: "Already logged in".into()}))

            }else if let Some(session) = SERVER_STATE.write().unwrap().get_mut(&user_id) {

                if let Some((old_user_channel,old_connection_id)) = session.active_connection.take() {
                    let _ = old_user_channel.send(TcpServerMessage::Kicked {
                        reason: "Newer Connection relogged in with same token".into()
                    });
                    r_log!(Warning,"[Conn {}] User was kicked due to newer Connection with same token {}. \
                    Killed old Connection {}", connection_id, user_id, old_connection_id);
                }

                session.active_connection = Some((tx_channel.clone(), connection_id));

                if *clear_subscriptions {
                    session.subscriptions.clear();
                }

                r_log!(SuccessEvent,"[Conn {}] User with ID {} relogged in  successfully", connection_id, user_id);
                (Some(*user_id), Some(TcpServerMessage::ReloginOk { token: *user_id}))
            } else {
                r_log!(Warning,"[Conn {}] User wanted to relogin with ID {}, wich doesnt exist",
                         connection_id, user_id);
                (None, Some(TcpServerMessage::ReloginFailed { reason: "User doesnt exist".into() }))
            }
        }

        TcpClientMessage::Logout => {
            if let Some(old_token) = old_token {
                SERVER_STATE.write().unwrap().remove(&old_token);
                let _ = end_programmer(old_token.into());
                r_log!(SuccessEvent,"[Conn {}] Client logged out successfully", connection_id);
            } else {
                //User wanted to log out, but wasn't logged in in the first place
                //No log message here, because everyone is happy
            }
            (None, Some(LogoutOk))
        }

        _ => (old_token, None)
    };

    let resumed_session = match &response {
        Some(TcpServerMessage::ReloginOk { token }) => Some(*token),
        _ => None,
    };

    if let Some(response) = response {
        if let Err(e) = tx_channel.send(response) {
            r_log!(Error,"[Conn {}] Error sending the auth response to the channel: {}", connection_id, e);
        }
    }

    // After the response, so the client already knows that it is logged in
    if let Some(token) = resumed_session {
        resend_subscriptions(token);
        // The user has their locks again
        notify_changed(SubscribeTopic::Programmer);
    }

    new_token
}

/// Routes general, authorized client messages to appropriate engine functions or command handlers.
///
/// # Arguments
///
/// * `msg`           - The deserialized command.
/// * `connection_id` - The unique identifier of the active connection.
/// * `token`         - The verified session identifier of the caller.
/// * `tx_channel`    - The message sender channel for answers that take longer.
fn handle_messages(
    msg: TcpClientMessage, connection_id: ConnectionID, token: SessionID, tx_channel: &Sender<TcpServerMessage>
) -> Option<TcpServerMessage> {
    match msg {
        TcpClientMessage::Login {..} | TcpClientMessage::Logout | TcpClientMessage::Relogin {..} => unreachable!(),


        TcpClientMessage::Subscribe {topic, update_mode} => {
            add_subscription(token, topic);
            r_log!(Info,"[Conn {}] {}", connection_id, match update_mode {
                UpdateMode::OnChange => format!("Client requested updates on changes for {}!", topic),
                UpdateMode::Continuous => format!("Client requested continuous updates for {}", topic),
            }); //TODO Normally we always should respond to this
            None
        }

        TcpClientMessage::Unsubscribe { topic } => {
            remove_subscription(token, topic);
            r_log!(Info, "[Conn {}] Client unsubscribed from {}.", connection_id, topic);
            None
        }

        TcpClientMessage::Fetch { topic, response_id } => {
            Some(TcpServerMessage::FetchResult { result: fetch(&topic, token.into()), response_id })
        }

        TcpClientMessage::Import { request, response_id } => {
            let tx_channel = tx_channel.clone();
            thread::spawn(move || {
                let result = run_import(request, connection_id);
                let _ = tx_channel.send(TcpServerMessage::ImportFinished { result, response_id });
            });
            None
        }

        TcpClientMessage::ExecuteCommand{ command, response_id} => {
            let answer = run_command(token.into(), command);
            r_log!(answer.0, "[Conn {}] {}", connection_id, answer.1);
            Some(CommandOutput{
                answer,
                response_id
            })
        }

        TcpClientMessage::ExecuteImplicitCommand { command, response_id} => {
            let answer = execute_implicit_cli_action(token.into(), &command);
            //TODO Add logging for this
            Some(ImplicitCommandOutput {
                answer,
                response_id
            })
        }

        TcpClientMessage::RequestEdit(_) => {
            r_log!(Info, "[Conn {}] Client requested resource edit lock", connection_id);
            None
        }

        TcpClientMessage::SubmitEdit {resource:_, new_data:_} => {
            r_log!(Info,"[Conn {}] User submitted change to resource", connection_id);
            None
        },
        TcpClientMessage::DropEditLock(_) => {
            r_log!(Info, "[Conn {}] User dropped resource edit lock", connection_id);
            None
        }
    }
}

/// Collects the data a client requested once.
///
/// # Arguments
///
/// * `topic` - The requested data.
/// * `user`  - Who has requested it.
fn fetch(topic: &FetchTopic, user: User) -> Result<FetchPayload, String> {
    match topic {
        FetchTopic::Current(topic) => Ok(FetchPayload::Current(current_payload(*topic, user))),
        FetchTopic::GdtfDetails { hash } => gdtf_details(hash).map(FetchPayload::GdtfDetails),
        FetchTopic::FeatureCatalog { type_id } => get_feature_catalog(*type_id)
            .map(FetchPayload::FeatureCatalog)
            .ok_or_else(|| format!("There is no fixture type with the ID {}", type_id.0)),
    }
}

/// Executes an import and logs its result. Can take a while, so it must not run in the read thread.
///
/// # Arguments
///
/// * `request`       - What should be imported.
/// * `connection_id` - The unique identifier of the active connection.
fn run_import(request: ImportRequest, connection_id: ConnectionID) -> Result<ImportResult, String> {
    let result = match request {
        ImportRequest::Gdtf(source) => import_gdtf(source).map(ImportResult::Gdtf),
    };

    match &result {
        Ok(ImportResult::Gdtf(gdtf)) => {
            r_log!(UserSuccess, "[Conn {}] Imported {} {}", connection_id, gdtf.info.manufacturer, gdtf.info.name);
        }
        Err(e) => r_log!(UserError, "[Conn {}] Import failed: {}", connection_id, e),
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::networking::import_objects::{FileContent, GdtfSource};
    use common::networking::messages::{get_protocol_version, UserRole};
    use common::networking::subscription_objects::TopicPayload;
    use crate::gdtf::{init_storage, test_gdtf, GdtfStorage};
    use common::fixture::{FixtureSummary, FixtureTypeId};
    use crate::networking::{on_dmx_config_update, on_fixtures_update};
    use crate::networking::update_schedule::MIN_UPDATE_INTERVAL;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    fn send(stream: &mut TcpStream, message: &impl Serialize) {
        send_bytes(stream, &bincode::serialize(message).unwrap());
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

    fn login(client: &mut TcpStream) {
        send(client, &TcpClientMessage::Login {
            password: String::new(), user_name: "test".into(), user_role: UserRole::Programmer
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
            name: "A".into(), fixture_type: "Head".into(), type_id: FixtureTypeId(0), addresses: vec![(0, 0)], parent: None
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
