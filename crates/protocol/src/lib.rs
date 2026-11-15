//! Wire protocol types and serialization boundaries.
//!
//! The MVP uses JSON, but messages are defined independently of the encoding so
//! a binary codec can be added without changing simulation or call sites.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Version of the logical message protocol.
pub const PROTOCOL_VERSION: u16 = 1;

/// Serialization formats supported by the protocol boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodecId {
    /// Human-readable JSON text frames.
    Json,
    /// Compact binary frames. Reserved for a future codec implementation.
    Postcard,
}

/// WebSocket frame type used by a codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// UTF-8 text frame.
    Text,
    /// Binary frame.
    Binary,
}

/// Failure while encoding or decoding a protocol message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// The message could not be encoded.
    Encode(String),
    /// The frame could not be decoded.
    Decode(String),
}

impl CodecError {
    /// Creates an encoding error.
    #[must_use]
    pub fn encode(message: impl Into<String>) -> Self {
        Self::Encode(message.into())
    }

    /// Creates a decoding error.
    #[must_use]
    pub fn decode(message: impl Into<String>) -> Self {
        Self::Decode(message.into())
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(message) => write!(formatter, "encode error: {message}"),
            Self::Decode(message) => write!(formatter, "decode error: {message}"),
        }
    }
}

impl Error for CodecError {}

/// Server-side encoding and decoding boundary.
pub trait ServerCodec: Send + Sync {
    /// Codec identifier negotiated during the handshake.
    fn id(&self) -> CodecId;

    /// WebSocket frame kind produced by this codec.
    fn frame_kind(&self) -> FrameKind;

    /// Encodes a server message.
    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError>;

    /// Decodes a client message.
    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError>;
}

/// Client-side encoding and decoding boundary.
pub trait ClientCodec: Send + Sync {
    /// Codec identifier negotiated during the handshake.
    fn id(&self) -> CodecId;

    /// WebSocket frame kind produced by this codec.
    fn frame_kind(&self) -> FrameKind;

    /// Encodes a client message.
    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError>;

    /// Decodes a server message.
    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError>;
}

/// Messages sent by a client.
///
/// This starts with the heartbeat message used to validate the codec boundary.
/// Phase 2 adds handshake, join, input, and lobby messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMessage {
    /// Application-level heartbeat.
    Ping {
        /// Client send time in milliseconds.
        client_time_ms: u64,
    },
}

/// Messages sent by the server.
///
/// This starts with the heartbeat response used to validate the codec boundary.
/// Phase 2 adds welcome, world initialization, snapshots, and lobby messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// Application-level heartbeat response.
    Pong {
        /// Client send time echoed back.
        client_time_ms: u64,
        /// Server time in milliseconds.
        server_time_ms: u64,
    },
}

/// JSON implementation of the protocol codecs.
#[derive(Debug, Default, Clone, Copy)]
pub struct JsonCodec;

impl ServerCodec for JsonCodec {
    fn id(&self) -> CodecId {
        CodecId::Json
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Text
    }

    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError> {
        serde_json::to_vec(message).map_err(|error| CodecError::encode(error.to_string()))
    }

    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError> {
        serde_json::from_slice(bytes).map_err(|error| CodecError::decode(error.to_string()))
    }
}

impl ClientCodec for JsonCodec {
    fn id(&self) -> CodecId {
        CodecId::Json
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Text
    }

    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError> {
        serde_json::to_vec(message).map_err(|error| CodecError::encode(error.to_string()))
    }

    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError> {
        serde_json::from_slice(bytes).map_err(|error| CodecError::decode(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ClientCodec, ClientMessage, CodecError, CodecId, FrameKind, JsonCodec, ServerCodec,
        ServerMessage,
    };

    #[test]
    fn server_encodes_pong() {
        let codec = JsonCodec;
        let message = ServerMessage::Pong {
            client_time_ms: 42,
            server_time_ms: 99,
        };

        let bytes = ServerCodec::encode(&codec, &message).expect("pong should encode");
        let decoded: ServerMessage =
            serde_json::from_slice(&bytes).expect("encoded pong should be valid JSON");

        assert_eq!(decoded, message);
    }

    #[test]
    fn server_decodes_ping() {
        let codec = JsonCodec;
        let message = ClientMessage::Ping { client_time_ms: 7 };
        let bytes = serde_json::to_vec(&message).expect("ping should encode");

        assert_eq!(
            ServerCodec::decode(&codec, &bytes).expect("ping should decode"),
            message
        );
    }

    #[test]
    fn client_encodes_ping() {
        let codec = JsonCodec;
        let message = ClientMessage::Ping { client_time_ms: 7 };

        let bytes = ClientCodec::encode(&codec, &message).expect("ping should encode");

        assert_eq!(bytes, br#"{"Ping":{"client_time_ms":7}}"#);
    }

    #[test]
    fn client_decodes_pong() {
        let codec = JsonCodec;
        let message = ServerMessage::Pong {
            client_time_ms: 7,
            server_time_ms: 11,
        };
        let bytes = serde_json::to_vec(&message).expect("pong should encode");

        assert_eq!(
            ClientCodec::decode(&codec, &bytes).expect("pong should decode"),
            message
        );
    }

    #[test]
    fn codec_metadata_is_stable() {
        let codec = JsonCodec;
        assert_eq!(ServerCodec::id(&codec), CodecId::Json);
        assert_eq!(ServerCodec::frame_kind(&codec), FrameKind::Text);
        assert_eq!(ClientCodec::id(&codec), CodecId::Json);
        assert_eq!(ClientCodec::frame_kind(&codec), FrameKind::Text);
    }

    #[test]
    fn malformed_json_is_rejected() {
        let codec = JsonCodec;
        let error = ServerCodec::decode(&codec, b"{not json}").expect_err("json should fail");
        assert!(matches!(error, CodecError::Decode(_)));
    }
}
