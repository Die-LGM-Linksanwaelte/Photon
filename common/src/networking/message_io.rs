//! Every message consists of its length (4 bytes, big endian) and its content, which is serialized with `bincode`.

use std::io;
use std::io::ErrorKind::{ConnectionAborted, InvalidData};
use std::io::{Read, Write};
use serde::Serialize;

/// Reads the content of a single message.
///
/// The memory grows with the received bytes, so announcing a large message is not enough to reserve it.
///
/// # Arguments
///
/// * `stream`   - The stream to read from.
/// * `max_size` - The maximum allowed size of the content in bytes.
///
/// # Errors
///
/// * [`UnexpectedEof`](io::ErrorKind::UnexpectedEof) - if the stream ended before the message
/// * [`ConnectionAborted`] - if the stream ended in the middle of the content
/// * [`InvalidData`] - if the announced length exceeds `max_size`
/// * Every other error of the stream itself
pub fn read_message(stream: &mut impl Read, max_size: usize) -> io::Result<Vec<u8>> {
    let mut len_buffer = [0u8; 4];
    stream.read_exact(&mut len_buffer)?;
    let len = u32::from_be_bytes(len_buffer) as usize;

    if len > max_size {
        return Err(io::Error::new(
            InvalidData, format!("Message of {len} bytes exceeds the limit of {max_size} bytes")
        ));
    }

    let mut content = Vec::new();
    stream.take(len as u64).read_to_end(&mut content)?;

    if content.len() < len {
        return Err(io::Error::new(ConnectionAborted, "Connection closed in the middle of a message"));
    }

    Ok(content)
}

/// Serializes and sends a single message.
///
/// # Arguments
///
/// * `stream`  - The stream to write to.
/// * `message` - The message, for example a [`TcpClientMessage`](crate::networking::messages::TcpClientMessage).
///
/// # Errors
///
/// * [`InvalidData`] - if the message can't be serialized or is too large
/// * Every other error of the stream itself
pub fn write_message(stream: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let content = bincode::serialize(message).map_err(|e| io::Error::new(InvalidData, e))?;
    let len = u32::try_from(content.len()).map_err(|e| io::Error::new(InvalidData, e))?;

    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(&content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind::UnexpectedEof;

    fn message(announced_len: u32, content: &[u8]) -> Vec<u8> {
        [&announced_len.to_be_bytes(), content].concat()
    }

    fn error_kind(bytes: &[u8], max_size: usize) -> io::ErrorKind {
        read_message(&mut &bytes[..], max_size).unwrap_err().kind()
    }

    #[test]
    fn reads_messages_one_after_another() {
        let bytes = [message(3, b"abc"), message(0, b""), message(2, b"de")].concat();
        let mut stream = &bytes[..];

        assert_eq!(read_message(&mut stream, 3).unwrap(), b"abc");
        assert_eq!(read_message(&mut stream, 3).unwrap(), b"");
        assert_eq!(read_message(&mut stream, 3).unwrap(), b"de");
    }

    #[test]
    fn written_messages_can_be_read() {
        let mut stream = Vec::new();
        write_message(&mut stream, &"abc").unwrap();

        let content = read_message(&mut &stream[..], 1024).unwrap();
        assert_eq!(bincode::deserialize::<String>(&content).unwrap(), "abc");
    }

    #[test]
    fn too_large_messages_are_rejected() {
        assert_eq!(error_kind(&message(4, b"abcd"), 3), InvalidData);
        assert_eq!(error_kind(&message(u32::MAX, b""), 1024), InvalidData);
    }

    #[test]
    fn closed_connections_are_recognized() {
        assert_eq!(error_kind(b"", 3), UnexpectedEof);
        assert_eq!(error_kind(&message(3, b"ab"), 3), ConnectionAborted);
    }
}
