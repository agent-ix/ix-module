// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Validates frame identity, ordering, and limits for the host transcript.

use ix_trace_rs::implements;

use super::{
    CallId, Frame, HostFrame, HostMessage, ModuleFrame, ModuleMessage, ProtocolError,
    ProtocolErrorCode as Code, RequestId, MAX_FRAMES_PER_DIRECTION, PROTOCOL_VERSION,
};

enum State {
    AwaitingReady,
    Running {
        next_call: u32,
        pending_call: Option<CallId>,
    },
    Terminal,
    Cancelled,
}

pub(crate) struct Exchange {
    request_id: RequestId,
    state: State,
    host_frames: usize,
    module_frames: usize,
    failure: Option<ProtocolError>,
}

impl Exchange {
    pub(crate) fn awaiting(request_id: RequestId) -> Self {
        Self {
            request_id,
            state: State::AwaitingReady,
            host_frames: 1,
            module_frames: 0,
            failure: None,
        }
    }

    pub(crate) fn frame<M>(&self, message: M) -> Frame<M> {
        Frame::v1(self.request_id.clone(), message)
    }

    pub(crate) fn awaiting_ready(&self) -> bool {
        matches!(self.state, State::AwaitingReady)
    }

    pub(crate) fn has_pending_call(&self) -> bool {
        matches!(
            self.state,
            State::Running {
                pending_call: Some(_),
                ..
            }
        )
    }

    pub(crate) fn check(&self) -> Result<(), ProtocolError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if matches!(self.state, State::Cancelled) {
            return Err(ProtocolError::new(
                Code::Cancelled,
                "invocation was cancelled",
            ));
        }
        Ok(())
    }

    pub(crate) fn abort(&mut self, error: ProtocolError) -> ProtocolError {
        self.failure.get_or_insert(error).clone()
    }

    pub(crate) fn host(&mut self, frame: &HostFrame) -> Result<(), ProtocolError> {
        self.check()?;
        let result = self.apply_host(frame);
        result.map_err(|error| self.abort(error))
    }

    #[implements("FR-002-AC-4", "FR-002-AC-5", "FR-002-AC-6")]
    fn apply_host(&mut self, frame: &HostFrame) -> Result<(), ProtocolError> {
        validate_frame(&self.request_id, frame)?;
        count_frame(&mut self.host_frames)?;
        match (&mut self.state, frame.message()) {
            (_, HostMessage::Cancel(_)) => self.state = State::Cancelled,
            (
                State::Running {
                    next_call,
                    pending_call,
                },
                HostMessage::BrokerReply(super::BrokerResponse { call_id, .. }),
            ) => {
                if *pending_call != Some(*call_id) {
                    return Err(wrong_call());
                }
                // At most MAX_FRAMES_PER_DIRECTION requests can occur in one exchange.
                *next_call += 1;
                *pending_call = None;
            }
            _ => return Err(unexpected()),
        }
        Ok(())
    }

    pub(crate) fn module(&mut self, frame: &ModuleFrame) -> Result<(), ProtocolError> {
        self.check()?;
        let result = self.apply_module(frame);
        result.map_err(|error| self.abort(error))
    }

    #[implements("FR-002-AC-1", "FR-002-AC-2", "FR-002-AC-5", "FR-002-AC-6")]
    fn apply_module(&mut self, frame: &ModuleFrame) -> Result<(), ProtocolError> {
        validate_frame(&self.request_id, frame)?;
        count_frame(&mut self.module_frames)?;
        match (&mut self.state, frame.message()) {
            (State::AwaitingReady, ModuleMessage::Ready(_)) => {
                self.state = State::Running {
                    next_call: 1,
                    pending_call: None,
                };
            }
            (State::Running { .. }, ModuleMessage::Progress(_) | ModuleMessage::Diagnostic(_)) => {}
            (
                State::Running {
                    next_call,
                    pending_call,
                },
                ModuleMessage::BrokerRequest(request),
            ) => {
                if pending_call.is_some() || request.call_id.get() != *next_call {
                    return Err(wrong_call());
                }
                *pending_call = Some(request.call_id);
            }
            (
                State::Running {
                    pending_call: None, ..
                },
                ModuleMessage::Terminal(_),
            ) => {
                self.state = State::Terminal;
            }
            _ => return Err(unexpected()),
        }
        Ok(())
    }
}

fn validate_frame<M>(expected: &RequestId, frame: &Frame<M>) -> Result<(), ProtocolError> {
    if frame.protocol_version() != PROTOCOL_VERSION {
        return Err(ProtocolError::new(
            Code::UnsupportedVersion,
            "unsupported protocol major",
        ));
    }
    if frame.request_id() != expected {
        return Err(ProtocolError::new(
            Code::WrongRequest,
            "frame has a different request ID",
        ));
    }
    Ok(())
}

fn count_frame(count: &mut usize) -> Result<(), ProtocolError> {
    if *count == MAX_FRAMES_PER_DIRECTION {
        return Err(ProtocolError::new(
            Code::TooManyFrames,
            "frame budget exhausted",
        ));
    }
    *count += 1;
    Ok(())
}

fn unexpected() -> ProtocolError {
    ProtocolError::new(
        Code::UnexpectedMessage,
        "message is invalid in the current protocol phase",
    )
}

fn wrong_call() -> ProtocolError {
    ProtocolError::new(
        Code::WrongCall,
        "broker call ID does not match the current sequence",
    )
}
