// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Host-side transcript validation without process, credential or rendering authority.

use std::time::{Duration, Instant};

use ix_trace_rs::implements;

use super::exchange::Exchange;
use super::{
    BrokerReply, BrokerRequest, BrokerResponse, CallId, Diagnostic, Empty, HostFrame, HostMessage,
    Invocation, ModuleFrame, ModuleMessage, Progress, ProtocolError, ProtocolErrorCode as Code,
    RequestId, TerminalReport, COMPLETION_TIMEOUT, READY_TIMEOUT,
};

/// Stage of the exchange used in host `protocol_error` diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolPhase {
    /// Waiting for a matching readiness frame.
    Negotiation,
    /// Receiving events or brokering a request.
    Running,
    /// Waiting for a terminal report, direct-child exit or EOF.
    Completion,
    /// The report has been released after successful transport completion.
    Complete,
}

/// Events available to a host before the final report can be published.
#[derive(Debug, Clone)]
pub enum HostEvent {
    /// The peer accepted the invocation and version.
    Ready,
    /// Streaming display update.
    Progress(Progress),
    /// Diagnostic text and severity for the host's renderer.
    Diagnostic(Diagnostic),
    /// Request to check against the current authority and provider schema.
    BrokerRequest(BrokerRequest),
    /// A terminal report was retained internally pending exit and EOF.
    TerminalPending,
}

/// Transport observations supplied by the executable supervisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessEvent {
    /// The direct child exited with successful process status.
    CleanExit,
    /// The direct child exited unsuccessfully or was signalled.
    UncleanExit,
    /// The framed stdout stream was completely drained.
    StdoutEof,
    /// The raw stderr stream was completely drained.
    StderrEof,
}

/// Validates one structured executable exchange on behalf of its supervisor.
///
/// Supply observations in stream order using a monotonic clock. The caller owns
/// writing the returned host frames, draining both pipes, scheduling deadline
/// checks, terminating and reaping the process tree, and authorizing operation starts.
/// Order broker starts against child-exit observations before starting an operation.
/// A transport error must be supplied to [Self::fail] before further processing.
pub struct HostSession {
    exchange: Exchange,
    started: Instant,
    completion_started: Option<Instant>,
    terminal: Option<TerminalReport>,
    exited: bool,
    stdout_eof: bool,
    stderr_eof: bool,
    complete: bool,
}

impl HostSession {
    /// Creates an exchange and its first frame after the host chooses protocol v1.
    pub fn start(request_id: RequestId, invocation: Invocation, now: Instant) -> (Self, HostFrame) {
        let exchange = Exchange::awaiting(request_id);
        let frame = exchange.frame(HostMessage::Invoke(invocation));
        (
            Self {
                exchange,
                started: now,
                completion_started: None,
                terminal: None,
                exited: false,
                stdout_eof: false,
                stderr_eof: false,
                complete: false,
            },
            frame,
        )
    }

    /// Returns the stage suitable for diagnostics about the current exchange.
    pub fn phase(&self) -> ProtocolPhase {
        if self.complete {
            ProtocolPhase::Complete
        } else if self.exchange.awaiting_ready() {
            ProtocolPhase::Negotiation
        } else if self.completion_started.is_some() {
            ProtocolPhase::Completion
        } else {
            ProtocolPhase::Running
        }
    }

    /// Returns the time until the next readiness or completion deadline, if any.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        if self.complete || self.exchange.check().is_err() {
            return None;
        }
        let ready = self
            .exchange
            .awaiting_ready()
            .then(|| remaining(self.started, READY_TIMEOUT, now));
        let completion = self
            .completion_started
            .map(|started| remaining(started, COMPLETION_TIMEOUT, now));
        ready.into_iter().chain(completion).min()
    }

    /// Checks deadlines even when no frame or process event has arrived.
    #[implements("FR-002-AC-3", "FR-047-AC-8")]
    pub fn check_deadline(&mut self, now: Instant) -> Result<(), ProtocolError> {
        self.exchange.check()?;
        if self.complete {
            return Ok(());
        }
        if self.exchange.awaiting_ready() && remaining(self.started, READY_TIMEOUT, now).is_zero() {
            return Err(self.fail(ProtocolError::new(
                Code::ReadyTimeout,
                "readiness deadline expired",
            )));
        }
        if self
            .completion_started
            .is_some_and(|started| remaining(started, COMPLETION_TIMEOUT, now).is_zero())
        {
            return Err(self.fail(ProtocolError::new(
                Code::CompletionTimeout,
                "completion deadline expired",
            )));
        }
        Ok(())
    }

    /// Validates the next child frame and releases streaming events immediately.
    ///
    /// Terminal frames return only [HostEvent::TerminalPending]. Call
    /// [Self::take_report] after processing the remaining process observations.
    #[implements(
        "FR-002-AC-1",
        "FR-002-AC-2",
        "FR-002-AC-6",
        "FR-047-AC-8",
        "FR-052-AC-4"
    )]
    pub fn receive(
        &mut self,
        frame: ModuleFrame,
        now: Instant,
    ) -> Result<HostEvent, ProtocolError> {
        self.check_deadline(now)?;
        if self.stdout_eof || self.complete {
            return Err(self.invalid_observation("child frame arrived after stdout EOF"));
        }
        self.exchange
            .module(&frame)
            .map_err(|error| self.fail(error))?;
        let event = match frame.into_message() {
            ModuleMessage::Ready(_) => HostEvent::Ready,
            ModuleMessage::Progress(event) => HostEvent::Progress(event),
            ModuleMessage::Diagnostic(event) => HostEvent::Diagnostic(event),
            ModuleMessage::BrokerRequest(_) if self.exited => return Err(self.broker_after_exit()),
            ModuleMessage::BrokerRequest(request) => HostEvent::BrokerRequest(request),
            ModuleMessage::Terminal(report) => {
                self.completion_started.get_or_insert(now);
                self.terminal = Some(report);
                HostEvent::TerminalPending
            }
        };
        Ok(event)
    }

    /// Reports pipe EOF or direct-child exit to the exchange.
    #[implements("FR-002-AC-2", "FR-002-AC-3", "FR-002-AC-6", "FR-047-AC-8")]
    pub fn observe(&mut self, event: ProcessEvent, now: Instant) -> Result<(), ProtocolError> {
        self.check_deadline(now)?;
        match event {
            ProcessEvent::CleanExit if !self.exited => {
                self.completion_started.get_or_insert(now);
                self.exited = true;
                if self.exchange.has_pending_call() {
                    return Err(self.broker_after_exit());
                }
            }
            ProcessEvent::UncleanExit if !self.exited => {
                self.completion_started.get_or_insert(now);
                return Err(self.fail(ProtocolError::new(
                    Code::UncleanExit,
                    "structured child exited unsuccessfully",
                )));
            }
            ProcessEvent::StdoutEof if !self.stdout_eof => {
                if self.terminal.is_none() {
                    return Err(self.fail(ProtocolError::new(
                        Code::MissingTerminal,
                        "child stdout closed before a terminal frame",
                    )));
                }
                self.stdout_eof = true;
            }
            ProcessEvent::StderrEof if !self.stderr_eof => self.stderr_eof = true,
            _ => return Err(self.invalid_observation("duplicate process observation")),
        }
        self.complete = self.exited && self.stdout_eof && self.stderr_eof;
        Ok(())
    }

    /// Takes the report once, only after successful exit and EOF on both output pipes.
    #[implements("FR-002-AC-2", "FR-047-AC-8")]
    pub fn take_report(&mut self, now: Instant) -> Result<Option<TerminalReport>, ProtocolError> {
        self.check_deadline(now)?;
        if self.complete {
            return Ok(self.terminal.take());
        }
        Ok(None)
    }

    /// Correlates a typed broker response with the outstanding call.
    ///
    /// The caller must authorize and dispatch the operation independently for
    /// every request. The correlation check confers no operation authority.
    #[implements("FR-002-AC-6")]
    pub fn broker_reply(
        &mut self,
        call_id: CallId,
        reply: BrokerReply,
        now: Instant,
    ) -> Result<HostFrame, ProtocolError> {
        self.check_deadline(now)?;
        if self.exited {
            return Err(self.broker_after_exit());
        }
        let frame = self
            .exchange
            .frame(HostMessage::BrokerReply(BrokerResponse { call_id, reply }));
        self.exchange
            .host(&frame)
            .map_err(|error| self.fail(error))?;
        Ok(frame)
    }

    /// Invalidates the pending exchange and constructs its cancellation frame.
    ///
    /// The supervisor must still signal and reap the process tree, regardless of
    /// whether it can deliver the cancellation frame.
    #[implements("FR-002-AC-4", "FR-052-AC-4")]
    pub fn cancel(&mut self) -> Result<HostFrame, ProtocolError> {
        if self.complete {
            return Err(ProtocolError::new(
                Code::UnexpectedMessage,
                "exchange is complete",
            ));
        }
        self.terminal = None;
        let frame = self.exchange.frame(HostMessage::Cancel(Empty {}));
        self.exchange.host(&frame)?;
        Ok(frame)
    }

    /// Retires an exchange after a codec or transport failure and withholds its report.
    pub fn fail(&mut self, error: ProtocolError) -> ProtocolError {
        self.terminal = None;
        self.exchange.abort(error)
    }

    fn invalid_observation(&mut self, message: &'static str) -> ProtocolError {
        self.fail(ProtocolError::new(Code::UnexpectedMessage, message))
    }

    fn broker_after_exit(&mut self) -> ProtocolError {
        self.fail(ProtocolError::new(
            Code::BrokerAfterExit,
            "the child exited before the broker exchange completed",
        ))
    }
}

fn remaining(start: Instant, timeout: Duration, now: Instant) -> Duration {
    timeout.saturating_sub(now.saturating_duration_since(start))
}
