// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Version 1 structured executable protocol.

mod codec;
mod error;
pub(crate) mod exchange;
mod frame;
mod host;
mod terminal;

pub use codec::{read_frame, write_frame};
pub use error::{ProtocolError, ProtocolErrorCode};
pub use frame::{
    BrokerDenial, BrokerFailure, BrokerReply, BrokerRequest, BrokerResponse, BrokerResult, CallId,
    Diagnostic, DiagnosticSeverity, Empty, Frame, HostFrame, HostMessage, Invocation, JsonObject,
    ModuleFrame, ModuleMessage, Operation, OperationName, Progress, RequestId,
};
pub use host::{HostEvent, HostSession, ProcessEvent, ProtocolPhase};
pub use terminal::{JsonPayload, TerminalReport};

use std::time::Duration;

/// Structured executable protocol major.
pub const PROTOCOL_VERSION: u32 = 1;
/// Maximum byte length of an encoded frame, including its line feed.
pub const MAX_FRAME_BYTES: usize = 65_536;
/// Maximum nesting of JSON objects or arrays, including the enclosing frame.
pub const MAX_FRAME_DEPTH: usize = 64;
/// Maximum total number of frames in each direction of one exchange.
pub const MAX_FRAMES_PER_DIRECTION: usize = 4_096;
/// Maximum raw stderr bytes a supervisor retains while continuing to drain the pipe.
pub const MAX_STDERR_BYTES: usize = 65_536;
/// Time allowed from invocation start to observed readiness.
pub const READY_TIMEOUT: Duration = Duration::from_secs(5);
/// Time allowed from the first terminal frame or child exit to complete the exchange.
pub const COMPLETION_TIMEOUT: Duration = Duration::from_secs(5);
/// Time before a supervisor escalates cancellation of its child process tree.
pub const CANCEL_GRACE: Duration = Duration::from_secs(1);
