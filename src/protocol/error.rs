// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Stable reasons for codec and exchange failures.

/// Machine-readable reason a structured exchange was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProtocolErrorCode {
    /// The frame exceeded the byte limit.
    FrameTooLarge,
    /// A frame exceeded the JSON container depth limit.
    FrameTooDeep,
    /// The stream ended before the terminating line feed.
    TruncatedFrame,
    /// The bytes did not encode a strict typed frame.
    MalformedFrame,
    /// A frame could not be read or written.
    Io,
    /// The peer used a different protocol major.
    UnsupportedVersion,
    /// A frame was correlated with a different invocation.
    WrongRequest,
    /// The message was invalid for the current exchange state.
    UnexpectedMessage,
    /// A call ID was out of order or did not match the outstanding request.
    WrongCall,
    /// A broker request was buffered or outstanding at observed child exit.
    BrokerAfterExit,
    /// One direction exhausted its frame budget.
    TooManyFrames,
    /// The child did not become ready by the deadline.
    ReadyTimeout,
    /// The terminal exchange did not complete by the deadline.
    CompletionTimeout,
    /// Child stdout closed without a terminal report.
    MissingTerminal,
    /// The direct child did not exit successfully.
    UncleanExit,
    /// The host cancelled the invocation.
    Cancelled,
}

impl ProtocolErrorCode {
    /// Returns a stable spelling for protocol diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FrameTooLarge => "frame_too_large",
            Self::FrameTooDeep => "frame_too_deep",
            Self::TruncatedFrame => "truncated_frame",
            Self::MalformedFrame => "malformed_frame",
            Self::Io => "io",
            Self::UnsupportedVersion => "unsupported_version",
            Self::WrongRequest => "wrong_request",
            Self::UnexpectedMessage => "unexpected_message",
            Self::WrongCall => "wrong_call",
            Self::BrokerAfterExit => "broker_after_exit",
            Self::TooManyFrames => "too_many_frames",
            Self::ReadyTimeout => "ready_timeout",
            Self::CompletionTimeout => "completion_timeout",
            Self::MissingTerminal => "missing_terminal",
            Self::UncleanExit => "unclean_exit",
            Self::Cancelled => "cancelled",
        }
    }

    /// Returns the set of v1 protocol error reasons.
    pub const fn all() -> &'static [Self] {
        &[
            Self::FrameTooLarge,
            Self::FrameTooDeep,
            Self::TruncatedFrame,
            Self::MalformedFrame,
            Self::Io,
            Self::UnsupportedVersion,
            Self::WrongRequest,
            Self::UnexpectedMessage,
            Self::WrongCall,
            Self::BrokerAfterExit,
            Self::TooManyFrames,
            Self::ReadyTimeout,
            Self::CompletionTimeout,
            Self::MissingTerminal,
            Self::UncleanExit,
            Self::Cancelled,
        ]
    }

    /// Parses a stable protocol error reason.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::all()
            .iter()
            .copied()
            .find(|candidate| candidate.as_str() == code)
    }
}

/// Failure at the structured protocol boundary.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}", code = .code.as_str())]
pub struct ProtocolError {
    code: ProtocolErrorCode,
    message: Box<str>,
}

impl ProtocolError {
    pub(crate) fn new(code: ProtocolErrorCode, message: &'static str) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Reports failed out-of-band transport without copying platform diagnostics.
    pub fn transport() -> Self {
        Self::new(ProtocolErrorCode::Io, "structured transport failed")
    }

    /// Returns the stable reason independently of human-readable details.
    pub fn code(&self) -> ProtocolErrorCode {
        self.code
    }
}
