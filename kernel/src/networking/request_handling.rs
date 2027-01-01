use std::thread;
use common::logging::LogLevel::{Info, UserError, UserSuccess};
use common::networking::fetch_objects::{FetchPayload, FetchTopic};
use common::networking::import_objects::{ImportRequest, ImportResult};
use common::networking::messages::{ResponseID, SessionID, TcpClientMessage, TcpServerMessage};
use common::networking::subscription_objects::UpdateMode;
use common::r_log;
use crate::cli::{execute_implicit_cli_action, run_command};
use crate::fixture::get_feature_catalog;
use crate::gdtf::{gdtf_details, import_gdtf};
use crate::networking::authentication::{login, logout, relogin};
use crate::networking::connection_engine::{ClientSession, Connection, ConnectionID};
use crate::networking::subscriptions::{add_subscription, current_payload, remove_subscription};
use crate::user::User;

/// Handles a single message of a client. Everything except for the login is only allowed with a session.
///
/// # Arguments
///
/// * `message`    - The received message.
/// * `token`      - The session that uses this connection, if the client is logged in.
/// * `connection` - The connection of the client, which also gets the answer.
///
/// Returns the session that uses the connection afterwards.
pub(super) fn handle_message(
    message: TcpClientMessage, token: Option<SessionID>, connection: &Connection
) -> Option<SessionID> {
    match (message, token) {
        (TcpClientMessage::Login { password, user_name, user_role }, _) => {
            login(&password, ClientSession::new(user_name, user_role, connection.clone()), token, connection)
        }
        (TcpClientMessage::Relogin { user_id, clear_subscriptions }, _) => {
            relogin(user_id, clear_subscriptions, token, connection)
        }
        (TcpClientMessage::Logout, _) => {
            logout(token, connection);
            None
        }
        (request, Some(token)) => {
            if let Some(answer) = answer_request(request, token, connection) {
                connection.send(answer);
            }
            Some(token)
        }
        (_, None) => {
            r_log!(UserError, "[Conn {}] Message discarded: Client is not authorized.", connection.id);
            connection.send(TcpServerMessage::Unauthenticated);
            None
        }
    }
}

/// Routes the request of a logged-in client to the responsible part of the kernel.
///
/// Returns the answer, or `None` if there is none, or if it is sent later.
fn answer_request(
    request: TcpClientMessage, token: SessionID, connection: &Connection
) -> Option<TcpServerMessage> {
    match request {
        TcpClientMessage::Login { .. } | TcpClientMessage::Logout | TcpClientMessage::Relogin { .. } => {
            unreachable!("Already handled by handle_message")
        }

        TcpClientMessage::Subscribe { topic, update_mode } => {
            add_subscription(token, topic);
            r_log!(Info, "[Conn {}] {}", connection.id, match update_mode {
                UpdateMode::OnChange => format!("Client requested updates on changes for {topic}!"),
                UpdateMode::Continuous => format!("Client requested continuous updates for {topic}"),
            }); //TODO Normally we always should respond to this
            None
        }
        TcpClientMessage::Unsubscribe { topic } => {
            remove_subscription(token, topic);
            r_log!(Info, "[Conn {}] Client unsubscribed from {}.", connection.id, topic);
            None
        }

        TcpClientMessage::Fetch { topic, response_id } => {
            Some(TcpServerMessage::FetchResult { result: fetch(&topic, token.into()), response_id })
        }
        TcpClientMessage::Import { request, response_id } => {
            start_import(request, response_id, connection.clone());
            None
        }

        TcpClientMessage::ExecuteCommand { command, response_id } => {
            let answer = run_command(token.into(), &command);
            r_log!(answer.0, "[Conn {}] {}", connection.id, answer.1);
            Some(TcpServerMessage::CommandOutput { answer, response_id })
        }
        TcpClientMessage::ExecuteImplicitCommand { command, response_id } => {
            //TODO Add logging for this
            let answer = execute_implicit_cli_action(token.into(), command);
            Some(TcpServerMessage::ImplicitCommandOutput { answer, response_id })
        }

        TcpClientMessage::RequestEdit(_) => {
            r_log!(Info, "[Conn {}] Client requested resource edit lock", connection.id);
            None
        }
        TcpClientMessage::SubmitEdit { .. } => {
            r_log!(Info, "[Conn {}] User submitted change to resource", connection.id);
            None
        }
        TcpClientMessage::DropEditLock(_) => {
            r_log!(Info, "[Conn {}] User dropped resource edit lock", connection.id);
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

/// Imports something in its own thread, because it can take a while. The client gets the answer afterwards.
fn start_import(request: ImportRequest, response_id: ResponseID, connection: Connection) {
    thread::spawn(move || {
        let result = run_import(request, connection.id);
        connection.send(TcpServerMessage::ImportFinished { result, response_id });
    });
}

/// Executes an import and logs its result.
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
