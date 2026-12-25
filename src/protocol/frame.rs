// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Directional v1 wire payloads and validated correlation identifiers.

use std::num::NonZeroU32;

use ix_trace_rs::implements;
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use super::codec::{deserialize_object, malformed};
use super::{
    JsonPayload, ProtocolError, ProtocolErrorCode as Code, TerminalReport, PROTOCOL_VERSION,
};

/// Host-assigned, invocation-local correlation identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct RequestId(Box<str>);

impl RequestId {
    /// Validates an identifier of 1 to 64 ASCII letters, digits, underscores or hyphens.
    pub fn try_new(value: &str) -> Result<Self, ProtocolError> {
        if value.is_empty()
            || value.len() > 64
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(ProtocolError::new(
                Code::MalformedFrame,
                "invalid request ID",
            ));
        }
        Ok(Self(value.into()))
    }

    /// Returns the identifier as transmitted on the wire.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RequestId {
    type Error = ProtocolError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(&value)
    }
}

/// Envelope shared by the producer and consumer of a directional message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame<M> {
    protocol_version: u32,
    request_id: RequestId,
    message: M,
}

impl<M> Frame<M> {
    /// Wraps a typed directional message in a v1 envelope.
    pub fn v1(request_id: RequestId, message: M) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            request_id,
            message,
        }
    }

    /// Returns the advertised protocol major.
    pub fn protocol_version(&self) -> u32 {
        self.protocol_version
    }

    /// Returns the invocation correlation ID.
    pub fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    pub(super) fn message(&self) -> &M {
        &self.message
    }

    /// Consumes the envelope and returns its directional payload.
    pub fn into_message(self) -> M {
        self.message
    }
}

/// Frames sent from the host to the executable's stdin.
pub type HostFrame = Frame<HostMessage>;
/// Frames emitted on the executable's stdout.
pub type ModuleFrame = Frame<ModuleMessage>;

/// Input messages accepted by a structured executable.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum HostMessage {
    /// The first frame starts a single invocation.
    Invoke(#[serde(deserialize_with = "deserialize_object")] Invocation),
    /// The host is cancelling the exchange and will clean up the child.
    Cancel(#[serde(deserialize_with = "deserialize_object")] Empty),
    /// A reply from the broker for the one outstanding request.
    BrokerReply(#[serde(deserialize_with = "deserialize_object")] BrokerResponse),
}

/// Output messages accepted by the host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ModuleMessage {
    /// The executable accepts the invocation and starts work.
    Ready(#[serde(deserialize_with = "deserialize_object")] Empty),
    /// An update for the host's progress renderer.
    Progress(#[serde(deserialize_with = "deserialize_object")] Progress),
    /// A diagnostic for the host's stderr renderer.
    Diagnostic(#[serde(deserialize_with = "deserialize_object")] Diagnostic),
    /// A request to start a host-mediated provider operation.
    BrokerRequest(#[serde(deserialize_with = "deserialize_object")] BrokerRequest),
    /// The command's report, subject to transport completion.
    Terminal(#[serde(deserialize_with = "deserialize_object")] TerminalReport),
}

/// Empty object carried by readiness and cancellation messages.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// Streaming progress text for the host's renderer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    /// Untrusted display text.
    pub message: String,
}

/// Streaming diagnostic text and its severity.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    /// Semantic severity for rendering.
    pub severity: DiagnosticSeverity,
    /// Untrusted display text.
    pub message: String,
}

/// Route and UTF-8 arguments delivered after readiness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    #[serde(deserialize_with = "deserialize_command_path")]
    command_path: Vec<String>,
    #[serde(deserialize_with = "deserialize_argv")]
    argv: Vec<String>,
}

impl Invocation {
    /// Validates a nonempty canonical command path and NUL-free arguments.
    pub fn try_new(command_path: Vec<String>, argv: Vec<String>) -> Result<Self, ProtocolError> {
        validate_command_path(&command_path)?;
        validate_argv(&argv)?;
        Ok(Self { command_path, argv })
    }

    /// Returns the admitted route segments, beginning with the command root.
    pub fn command_path(&self) -> &[String] {
        &self.command_path
    }

    /// Returns the remaining arguments, preserving their order and values.
    pub fn argv(&self) -> &[String] {
        &self.argv
    }
}

fn validate_command_path(path: &[String]) -> Result<(), ProtocolError> {
    if path.is_empty()
        || !path
            .iter()
            .all(|segment| crate::manifest::identifier(segment))
    {
        return Err(ProtocolError::new(
            Code::MalformedFrame,
            "invalid command path",
        ));
    }
    Ok(())
}

fn validate_argv(argv: &[String]) -> Result<(), ProtocolError> {
    if argv.iter().any(|arg| arg.contains('\0')) {
        return Err(ProtocolError::new(
            Code::MalformedFrame,
            "argument contains NUL",
        ));
    }
    Ok(())
}

fn deserialize_command_path<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let path = Vec::deserialize(deserializer)?;
    validate_command_path(&path).map_err(de::Error::custom)?;
    Ok(path)
}

fn deserialize_argv<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let argv = Vec::deserialize(deserializer)?;
    validate_argv(&argv).map_err(de::Error::custom)?;
    Ok(argv)
}

/// Semantic severity of an executable diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    /// Informational detail.
    Info,
    /// Degraded behavior or a caveat.
    Warning,
    /// An error diagnostic.
    Error,
}

/// Positive call correlation ID within a single structured invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallId(NonZeroU32);

impl CallId {
    /// Wraps a nonzero sequence number.
    pub const fn new(value: NonZeroU32) -> Self {
        Self(value)
    }

    /// Returns the sequence number.
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Canonical provider operation name, independent of its schema version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct OperationName(Box<str>);

impl OperationName {
    /// Validates up to 64 dot-separated lowercase identifiers in at most 128 bytes.
    #[implements("FR-002-AC-6")]
    pub fn try_new(value: &str) -> Result<Self, ProtocolError> {
        if value.len() > 128 || !value.split('.').all(crate::manifest::identifier) {
            return Err(ProtocolError::new(
                Code::MalformedFrame,
                "invalid operation name",
            ));
        }
        Ok(Self(value.into()))
    }

    /// Returns the searchable operation name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for OperationName {
    type Error = ProtocolError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(&value)
    }
}

/// Identity of a provider-owned parameter and result schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    /// Canonical registered operation name.
    pub name: OperationName,
    /// Major version of this operation's schema, from 1 through 4,294,967,295.
    pub version: NonZeroU32,
}

/// A JSON object retained verbatim for decoding by its schema owner.
///
/// The schema owner decodes directly into the registered, closed request or result type.
/// Retaining the source preserves duplicate fields for that decoder to reject.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "JsonPayload")]
pub struct JsonObject(JsonPayload);

impl JsonObject {
    /// Encodes an object from its provider-owned types within the frame budget.
    pub fn try_encode(value: &impl Serialize) -> Result<Self, ProtocolError> {
        Self::try_from(JsonPayload::try_encode(value)?)
    }

    /// Decodes into the registered provider-owned type without normalizing the input.
    pub fn decode<'a, T: Deserialize<'a>>(&'a self) -> Result<T, ProtocolError> {
        serde_json::from_str(self.0.as_str()).map_err(|_| malformed())
    }
}

impl TryFrom<Box<RawValue>> for JsonObject {
    type Error = ProtocolError;

    fn try_from(raw: Box<RawValue>) -> Result<Self, Self::Error> {
        Self::try_from(JsonPayload::try_from(raw)?)
    }
}

impl TryFrom<JsonPayload> for JsonObject {
    type Error = ProtocolError;

    fn try_from(payload: JsonPayload) -> Result<Self, Self::Error> {
        if !payload.as_str().starts_with('{') {
            return Err(ProtocolError::new(
                Code::MalformedFrame,
                "expected a provider object",
            ));
        }
        Ok(Self(payload))
    }
}

/// Correlated request containing only the operation and its provider-defined parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrokerRequest {
    /// Next sequence number for this invocation.
    pub call_id: CallId,
    /// Registered operation and schema version.
    #[serde(deserialize_with = "deserialize_object")]
    pub operation: Operation,
    /// Object decoded by the registered operation's strict parameter type.
    pub parameters: JsonObject,
}

/// Host reply correlated with an invocation-local call.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrokerResponse {
    /// Correlation ID of the outstanding request.
    pub call_id: CallId,
    /// Projected result or typed refusal.
    pub reply: BrokerReply,
}

/// A broker reply is a projected object or a sanitized typed failure.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BrokerReply {
    /// The provider returned a projected result.
    Ok(#[serde(deserialize_with = "deserialize_object")] BrokerResult),
    /// The broker refused a request or the operation failed.
    Error(#[serde(deserialize_with = "deserialize_object")] BrokerDenial),
}

/// Projection from a successfully completed provider operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrokerResult {
    /// Object decoded by the registered operation's result type.
    pub result: JsonObject,
}

/// Sanitized failure returned by the broker.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrokerDenial {
    /// Stable reason suitable for the module to match on.
    pub code: BrokerFailure,
}

/// Stable broker failure categories that carry no provider response data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrokerFailure {
    /// The current grant was missing, stale or mismatched.
    CapabilityDenied,
    /// The receipt's trust binding was absent or revoked.
    TrustDenied,
    /// The module has no matching active binding.
    ModuleInactive,
    /// The module's activation has changed.
    ActivationStale,
    /// The verified artifact failed to match current state.
    ArtifactMismatch,
    /// Publication must be recovered before another operation starts.
    PublicationUncertain,
    /// Authority records failed validation.
    StateInvalid,
    /// Authority records could not be read.
    StorageUnavailable,
    /// The operation version or parameter object failed validation.
    InvalidParameters,
    /// The registered provider could not be used.
    ProviderUnavailable,
    /// An authorized operation failed.
    OperationFailed,
}
