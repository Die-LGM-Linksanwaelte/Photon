use std::io;
use std::net::TcpStream;
use common::networking::message_io::{read_message, write_message};
use common::networking::messages::{get_protocol_version, HandshakeRequest, HandshakeResponse};
use crate::networking::server_sockets::MAX_MESSAGE_SIZE_LOGGED_OUT;

/// Represents possible errors that can occur during the client handshake phase.
pub(super) enum HandshakeError {
    VersionMismatch {
        server_version: String,
        client_version: String,
    },
    InvalidData(String),
}

impl From<io::Error> for HandshakeError {
    fn from(e: io::Error) -> Self {
        Self::InvalidData(format!("Connection error: {e}"))
    }
}

/// Validates the initial handshake packet sent by a newly connected client, and tells the client the result.
///
/// # Arguments
///
/// * `stream` - A mutable reference to the client's `TcpStream`.
///
/// # Errors
///
/// * [`InvalidData`](HandshakeError::InvalidData) – if the client is no Photon client, or the connection is lost
/// * [`VersionMismatch`](HandshakeError::VersionMismatch) – if the client uses another version of the protocol
pub(super) fn check_version_compatibility(stream: &mut TcpStream) -> Result<(), HandshakeError> {
    let bytes = read_message(stream, MAX_MESSAGE_SIZE_LOGGED_OUT)?;
    let request: HandshakeRequest = bincode::deserialize(&bytes)
        .map_err(|_| HandshakeError::InvalidData("Couldnt deserialize handshake".into()))?;

    if request.magic_string != "PHOTON" {
        return Err(HandshakeError::InvalidData("Wrong magic string. Client is not a Photon client".into()));
    }

    let (server_hash, server_version) = get_protocol_version();
    if request.protocol_hash != server_hash {
        write_message(stream, &HandshakeResponse::Mismatch { server_version: server_version.clone() })?;
        return Err(HandshakeError::VersionMismatch { server_version, client_version: request.client_version });
    }

    write_message(stream, &HandshakeResponse::Ok)?;
    Ok(())
}
