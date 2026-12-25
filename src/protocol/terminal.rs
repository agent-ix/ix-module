// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Terminal report shapes and lossless JSON payloads.

use ix_trace_rs::implements;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use super::codec::{bounded_json, check_depth, malformed};
use super::{ProtocolError, ProtocolErrorCode as Code, MAX_FRAME_BYTES};

/// Validated JSON text with its original number tokens and container contents.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "Box<RawValue>")]
pub struct JsonPayload(Box<RawValue>);

impl JsonPayload {
    /// Parses one JSON value without normalizing its tokens.
    pub fn try_parse(source: &str) -> Result<Self, ProtocolError> {
        check_text(source)?;
        let raw = serde_json::from_str(source).map_err(|_| malformed())?;
        Ok(Self(raw))
    }

    /// Encodes a typed value as bounded JSON.
    pub fn try_encode(value: &impl Serialize) -> Result<Self, ProtocolError> {
        let source = String::from_utf8(bounded_json(value)?).map_err(|_| malformed())?;
        RawValue::from_string(source)
            .map_err(|_| malformed())
            .and_then(Self::try_from)
    }

    /// Returns the JSON text for lossless forwarding to the caller.
    pub fn as_str(&self) -> &str {
        self.0.get()
    }
}

impl TryFrom<Box<RawValue>> for JsonPayload {
    type Error = ProtocolError;

    fn try_from(raw: Box<RawValue>) -> Result<Self, Self::Error> {
        check_text(raw.get())?;
        Ok(Self(raw))
    }
}

impl PartialEq for JsonPayload {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for JsonPayload {}

fn check_text(source: &str) -> Result<(), ProtocolError> {
    if source.len() >= MAX_FRAME_BYTES {
        return Err(ProtocolError::new(
            Code::FrameTooLarge,
            "JSON value exceeds the frame byte limit",
        ));
    }
    if source.contains(['\r', '\n']) {
        return Err(malformed());
    }
    check_depth(source.as_bytes())
}

/// Command outcome carried independently of the child's process exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalReport {
    /// Successful result.
    Ok {
        /// Complete command-specific JSON result.
        payload: JsonPayload,
    },
    /// A complete result with a qualified outcome.
    Partial {
        /// Complete command-specific JSON result.
        payload: JsonPayload,
    },
    /// Valid request refused by a rule.
    Refused {
        /// Untrusted display text.
        message: String,
    },
    /// Invalid arguments for the selected command.
    Invalid {
        /// Untrusted display text.
        message: String,
    },
    /// A failure in the command.
    Internal {
        /// Untrusted display text.
        message: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ok,
    Partial,
    Refused,
    Invalid,
    Internal,
}

#[derive(Serialize, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "P: Deserialize<'de>, M: Deserialize<'de>")
)]
struct WireReport<P, M> {
    status: Status,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    payload: Option<P>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    message: Option<M>,
}

// A present null is a payload. The default applies only to a missing field.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl Serialize for TerminalReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (status, payload, message) = match self {
            Self::Ok { payload } => (Status::Ok, Some(payload), None),
            Self::Partial { payload } => (Status::Partial, Some(payload), None),
            Self::Refused { message } => (Status::Refused, None, Some(message)),
            Self::Invalid { message } => (Status::Invalid, None, Some(message)),
            Self::Internal { message } => (Status::Internal, None, Some(message)),
        };
        WireReport {
            status,
            payload,
            message,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TerminalReport {
    #[implements("FR-002-AC-2")]
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let WireReport {
            status,
            payload,
            message,
        } = WireReport::deserialize(deserializer)?;
        match (status, payload, message) {
            (Status::Ok, Some(payload), None) => Ok(Self::Ok { payload }),
            (Status::Partial, Some(payload), None) => Ok(Self::Partial { payload }),
            (Status::Refused, None, Some(message)) => Ok(Self::Refused { message }),
            (Status::Invalid, None, Some(message)) => Ok(Self::Invalid { message }),
            (Status::Internal, None, Some(message)) => Ok(Self::Internal { message }),
            _ => Err(de::Error::custom("invalid fields for terminal status")),
        }
    }
}
