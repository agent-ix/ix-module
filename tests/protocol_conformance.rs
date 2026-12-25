// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Exercises the structured executable wire format and host transcript.

use std::io::{self, Cursor, Write};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use ix_module::protocol::{
    read_frame, write_frame, BrokerDenial, BrokerFailure, BrokerReply, BrokerRequest,
    BrokerResponse, CallId, Diagnostic, DiagnosticSeverity, Empty, HostEvent, HostFrame,
    HostMessage, HostSession, Invocation, JsonObject, JsonPayload, ModuleFrame, ModuleMessage,
    Operation, OperationName, ProcessEvent, Progress, ProtocolError, ProtocolErrorCode as Code,
    ProtocolPhase, RequestId, TerminalReport, COMPLETION_TIMEOUT, MAX_FRAMES_PER_DIRECTION,
    MAX_FRAME_BYTES, MAX_FRAME_DEPTH, READY_TIMEOUT,
};
use ix_trace_rs::trace;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const INVOKE: &[u8] = include_bytes!("fixtures/protocol/invoke.ndjson");

fn request_id() -> RequestId {
    RequestId::try_new("fixture-1").unwrap()
}

fn invocation() -> Invocation {
    Invocation::try_new(vec!["fixture".into(), "report".into()], vec![]).unwrap()
}

fn module(message: ModuleMessage) -> ModuleFrame {
    ModuleFrame::v1(request_id(), message)
}

fn host(now: Instant) -> HostSession {
    HostSession::start(request_id(), invocation(), now).0
}

fn ready_host(now: Instant) -> HostSession {
    let mut host = host(now);
    assert!(matches!(
        host.receive(module(ModuleMessage::Ready(Empty {})), now)
            .unwrap(),
        HostEvent::Ready
    ));
    host
}

fn partial() -> TerminalReport {
    TerminalReport::Partial {
        payload: JsonPayload::try_parse("null").unwrap(),
    }
}

#[derive(Default)]
struct Pipe {
    bytes: Vec<u8>,
    flushed: usize,
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushed = self.bytes.len();
        Ok(())
    }
}

#[trace("FR-002-AC-1", "FR-002-AC-2", "FR-047-AC-8", "FR-052-AC-4")]
#[test]
fn invocation_and_streaming_transcript_round_trip() {
    let mut input = INVOKE;
    let invoke: HostFrame = read_frame(&mut input).unwrap().unwrap();
    let mut encoded = Vec::new();
    write_frame(&mut encoded, &invoke).unwrap();
    assert_eq!(encoded, INVOKE);

    assert_eq!(invoke.request_id(), &request_id());
    let HostMessage::Invoke(invocation) = invoke.into_message() else {
        panic!("expected an invocation");
    };
    assert_eq!(invocation.command_path(), ["fixture", "report"]);
    assert_eq!(
        invocation.argv(),
        ["", "two words", "--literal", "Grüße", "line\nfeed", "$HOME"]
    );
    let mut pipe = Pipe::default();
    write_frame(&mut pipe, &module(ModuleMessage::Ready(Empty {}))).unwrap();
    assert!(pipe.flushed > 0, "readiness was not flushed");
    assert_eq!(pipe.flushed, pipe.bytes.len());
    for message in [
        ModuleMessage::Progress(Progress {
            message: "phase one".into(),
        }),
        ModuleMessage::Diagnostic(Diagnostic {
            severity: DiagnosticSeverity::Warning,
            message: "stale fixture".into(),
        }),
        ModuleMessage::Terminal(partial()),
    ] {
        write_frame(&mut pipe, &module(message)).unwrap();
    }

    let now = Instant::now();
    let mut host = host(now);
    let mut output = pipe.bytes.as_slice();
    assert!(matches!(
        host.receive(read_frame(&mut output).unwrap().unwrap(), now)
            .unwrap(),
        HostEvent::Ready
    ));
    assert!(matches!(
        host.receive(read_frame(&mut output).unwrap().unwrap(), now).unwrap(),
        HostEvent::Progress(Progress { message }) if message == "phase one"
    ));
    assert!(matches!(
        host.receive(read_frame(&mut output).unwrap().unwrap(), now).unwrap(),
        HostEvent::Diagnostic(Diagnostic { severity: DiagnosticSeverity::Warning, message })
            if message == "stale fixture"
    ));
    assert_eq!(host.take_report(now).unwrap(), None);
    assert!(matches!(
        host.receive(read_frame(&mut output).unwrap().unwrap(), now)
            .unwrap(),
        HostEvent::TerminalPending
    ));
    assert_eq!(host.take_report(now).unwrap(), None);
    assert!(read_frame::<ModuleMessage>(&mut output).unwrap().is_none());
    host.observe(ProcessEvent::StdoutEof, now).unwrap();
    host.observe(ProcessEvent::StderrEof, now).unwrap();
    assert_eq!(host.take_report(now).unwrap(), None);
    host.observe(ProcessEvent::CleanExit, now).unwrap();
    assert_eq!(
        host.take_report(now + COMPLETION_TIMEOUT).unwrap(),
        Some(partial())
    );
    assert_eq!(host.take_report(now).unwrap(), None);
    assert_eq!(host.phase(), ProtocolPhase::Complete);
}

#[trace("FR-002-AC-1", "FR-052-AC-4")]
#[test]
fn versions_identity_and_readiness_order_fail_closed() {
    let now = Instant::now();
    let misidentified = ModuleFrame::v1(
        RequestId::try_new("another-request").unwrap(),
        ModuleMessage::Ready(Empty {}),
    );
    let incompatible = read_frame(
        &mut &br#"{"protocol_version":2,"request_id":"fixture-1","message":{"ready":{}}}
"#[..],
    )
    .unwrap()
    .unwrap();
    for (mut host, frame, code) in [
        (host(now), misidentified, Code::WrongRequest),
        (host(now), incompatible, Code::UnsupportedVersion),
        (
            host(now),
            module(ModuleMessage::Progress(Progress {
                message: "early".into(),
            })),
            Code::UnexpectedMessage,
        ),
        (
            ready_host(now),
            module(ModuleMessage::Ready(Empty {})),
            Code::UnexpectedMessage,
        ),
    ] {
        assert_eq!(host.receive(frame, now).unwrap_err().code(), code);
        assert_eq!(host.take_report(now).unwrap_err().code(), code);
    }
}

#[trace("FR-002-AC-2", "FR-002-AC-3", "FR-047-AC-8")]
#[test]
fn clean_early_exit_allows_buffered_frames_until_both_pipes_close() {
    let now = Instant::now();
    let mut host = host(now);
    host.observe(ProcessEvent::StderrEof, now).unwrap();
    host.observe(ProcessEvent::CleanExit, now).unwrap();
    host.receive(module(ModuleMessage::Ready(Empty {})), now)
        .unwrap();
    host.receive(module(ModuleMessage::Terminal(partial())), now)
        .unwrap();

    assert_eq!(host.take_report(now).unwrap(), None);
    host.observe(ProcessEvent::StdoutEof, now).unwrap();
    assert_eq!(host.take_report(now).unwrap(), Some(partial()));
}

#[trace("FR-002-AC-2", "FR-047-AC-8")]
#[test]
fn missing_terminal_unclean_exit_and_trailing_frames_withhold_reports() {
    let now = Instant::now();
    let mut missing = ready_host(now);
    assert_eq!(
        missing
            .observe(ProcessEvent::StdoutEof, now)
            .unwrap_err()
            .code(),
        Code::MissingTerminal
    );
    for (event, code) in [
        (Some(ProcessEvent::UncleanExit), Code::UncleanExit),
        (None, Code::UnexpectedMessage),
    ] {
        let mut host = ready_host(now);
        host.receive(module(ModuleMessage::Terminal(partial())), now)
            .unwrap();
        let error = match event {
            Some(event) => host.observe(event, now).unwrap_err(),
            None => host
                .receive(module(ModuleMessage::Terminal(partial())), now)
                .unwrap_err(),
        };
        assert_eq!(error.code(), code);
        assert_eq!(host.take_report(now).unwrap_err().code(), code);
    }

    let mut host = ready_host(now);
    host.receive(module(ModuleMessage::Terminal(partial())), now)
        .unwrap();
    host.fail(ProtocolError::transport());
    assert_eq!(host.take_report(now).unwrap_err().code(), Code::Io);
}

#[trace("FR-002-AC-3", "FR-047-AC-8")]
#[test]
fn completion_deadline_starts_at_the_first_terminal_or_exit() {
    let now = Instant::now();
    let mut awaiting = host(now);
    assert_eq!(awaiting.remaining(now), Some(READY_TIMEOUT));
    assert_eq!(
        awaiting
            .check_deadline(now + READY_TIMEOUT)
            .unwrap_err()
            .code(),
        Code::ReadyTimeout
    );

    let active = now + Duration::from_secs(3600);
    let mut awaiting_exit = ready_host(now);
    assert_eq!(awaiting_exit.remaining(active), None);
    awaiting_exit.check_deadline(active).unwrap();
    awaiting_exit
        .receive(module(ModuleMessage::Terminal(partial())), active)
        .unwrap();
    awaiting_exit
        .observe(ProcessEvent::StderrEof, active)
        .unwrap();
    assert_eq!(
        awaiting_exit
            .take_report(active + COMPLETION_TIMEOUT)
            .unwrap_err()
            .code(),
        Code::CompletionTimeout
    );

    let mut awaiting_pipes = ready_host(now);
    awaiting_pipes
        .observe(ProcessEvent::CleanExit, active)
        .unwrap();
    let later = active + COMPLETION_TIMEOUT / 2;
    awaiting_pipes
        .receive(module(ModuleMessage::Terminal(partial())), later)
        .unwrap();
    awaiting_pipes
        .observe(ProcessEvent::StdoutEof, later)
        .unwrap();
    assert_eq!(
        awaiting_pipes.remaining(later),
        Some(COMPLETION_TIMEOUT / 2)
    );
    assert_eq!(
        awaiting_pipes
            .take_report(active + COMPLETION_TIMEOUT)
            .unwrap_err()
            .code(),
        Code::CompletionTimeout
    );
}

#[trace("FR-002-AC-4", "FR-052-AC-4")]
#[test]
fn cancel_round_trips_and_discards_an_uncompleted_report() {
    let now = Instant::now();
    let mut host = ready_host(now);
    host.receive(module(ModuleMessage::Terminal(partial())), now)
        .unwrap();
    let cancel = host.cancel().unwrap();
    let mut control = Vec::new();
    write_frame(&mut control, &cancel).unwrap();
    let decoded: HostFrame = read_frame(&mut control.as_slice()).unwrap().unwrap();
    assert_eq!(decoded.request_id(), &request_id());
    assert!(matches!(
        decoded.into_message(),
        HostMessage::Cancel(Empty {})
    ));
    assert_eq!(host.take_report(now).unwrap_err().code(), Code::Cancelled);
    let late = module(ModuleMessage::Progress(Progress {
        message: "late".into(),
    }));
    assert_eq!(host.receive(late, now).unwrap_err().code(), Code::Cancelled);
}

#[trace("FR-002-AC-5")]
#[test]
fn exact_byte_boundary_round_trips_and_writer_refuses_oversized_frames_atomically() {
    let mut encoded = Vec::new();
    let progress = |len| {
        module(ModuleMessage::Progress(Progress {
            message: "a".repeat(len),
        }))
    };
    write_frame(&mut encoded, &progress(0)).unwrap();
    let capacity = MAX_FRAME_BYTES - encoded.len();
    encoded.clear();
    write_frame(&mut encoded, &progress(capacity)).unwrap();
    assert_eq!(encoded.len(), MAX_FRAME_BYTES);
    assert!(matches!(
        read_frame::<ModuleMessage>(&mut encoded.as_slice()).unwrap().unwrap().into_message(),
        ModuleMessage::Progress(Progress { message }) if message.len() == capacity
    ));

    let mut output = Vec::new();
    assert_eq!(
        write_frame(&mut output, &progress(capacity + 1))
            .unwrap_err()
            .code(),
        Code::FrameTooLarge
    );
    assert!(output.is_empty());

    let mut oversized = Cursor::new(vec![b'x'; MAX_FRAME_BYTES + 100]);
    assert_eq!(
        read_frame::<ModuleMessage>(&mut oversized)
            .unwrap_err()
            .code(),
        Code::FrameTooLarge
    );
    assert_eq!(
        oversized.position(),
        u64::try_from(MAX_FRAME_BYTES).unwrap()
    );
}

#[trace("FR-002-AC-5")]
#[test]
fn strict_codec_refuses_bad_bytes_shapes_and_frame_floods() {
    for mut malformed in [
        &b"\xff\n"[..],
        &b"\n"[..],
        &br#"[1,"fixture-1",{"ready":{}}]
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"ready":[]}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"progress":["fixture"]}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"broker_request":{"call_id":1,"operation":["fixture.lookup",2],"parameters":{}}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","unknown":1,"message":{"ready":{}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"ready":{"extra":true}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"progress":{"message":12}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"other":{}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"terminal":{"status":"refused","message":"fixture","payload":0}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"terminal":{"status":"ok"}}}
"#[..],
    ] {
        assert_eq!(read_frame::<ModuleMessage>(&mut malformed).unwrap_err().code(), Code::MalformedFrame);
    }
    assert_eq!(
        read_frame::<ModuleMessage>(&mut &b"{"[..])
            .unwrap_err()
            .code(),
        Code::TruncatedFrame
    );
    let with_crlf = [INVOKE.strip_suffix(b"\n").unwrap(), b"\r\n"].concat();
    assert!(read_frame::<HostMessage>(&mut with_crlf.as_slice())
        .unwrap()
        .is_some());

    let now = Instant::now();
    let mut host = ready_host(now);
    let frame = module(ModuleMessage::Progress(Progress {
        message: "fixture".into(),
    }));
    for _ in 1..MAX_FRAMES_PER_DIRECTION {
        assert!(matches!(
            host.receive(frame.clone(), now).unwrap(),
            HostEvent::Progress(_)
        ));
    }
    assert_eq!(
        host.receive(frame, now).unwrap_err().code(),
        Code::TooManyFrames
    );
    assert_eq!(
        host.take_report(now).unwrap_err().code(),
        Code::TooManyFrames
    );
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureParameters {
    object: String,
}

fn operation() -> Operation {
    Operation {
        name: OperationName::try_new("fixture.lookup").unwrap(),
        version: NonZeroU32::new(2).unwrap(),
    }
}

fn parameters() -> JsonObject {
    JsonObject::try_encode(&FixtureParameters {
        object: "sample".into(),
    })
    .unwrap()
}

#[trace("FR-002-AC-6")]
#[test]
fn broker_round_trips_versioned_parameters_and_correlates_sanitized_reply() {
    let now = Instant::now();
    let mut host = ready_host(now);
    let first_call = CallId::new(NonZeroU32::MIN);
    let mut wire = Vec::new();
    let frame = module(ModuleMessage::BrokerRequest(BrokerRequest {
        call_id: first_call,
        operation: operation(),
        parameters: parameters(),
    }));
    write_frame(&mut wire, &frame).unwrap();
    let HostEvent::BrokerRequest(request) = host
        .receive(read_frame(&mut wire.as_slice()).unwrap().unwrap(), now)
        .unwrap()
    else {
        panic!("expected a broker request");
    };
    assert_eq!(request.call_id, first_call);
    assert_eq!(request.operation, operation());
    assert_eq!(
        request.parameters.decode::<FixtureParameters>().unwrap(),
        FixtureParameters {
            object: "sample".into()
        }
    );

    let denial = BrokerReply::Error(BrokerDenial {
        code: BrokerFailure::CapabilityDenied,
    });
    let reply = host.broker_reply(first_call, denial.clone(), now).unwrap();
    assert_eq!(
        serde_json::to_string(&reply).unwrap(),
        r#"{"protocol_version":1,"request_id":"fixture-1","message":{"broker_reply":{"call_id":1,"reply":{"error":{"code":"capability_denied"}}}}}"#
    );
    wire.clear();
    write_frame(&mut wire, &reply).unwrap();
    let decoded: HostFrame = read_frame(&mut wire.as_slice()).unwrap().unwrap();
    assert!(matches!(
        decoded.into_message(),
        HostMessage::BrokerReply(BrokerResponse {
            call_id,
            reply: BrokerReply::Error(BrokerDenial {
                code: BrokerFailure::CapabilityDenied
            }),
        }) if call_id == first_call
    ));
    let second_call = CallId::new(NonZeroU32::new(2).unwrap());
    let second_request = module(ModuleMessage::BrokerRequest(BrokerRequest {
        call_id: second_call,
        operation: operation(),
        parameters: parameters(),
    }));
    assert!(matches!(
        host.receive(second_request, now).unwrap(),
        HostEvent::BrokerRequest(request) if request.call_id == second_call
    ));
    assert_eq!(
        host.broker_reply(first_call, denial, now)
            .unwrap_err()
            .code(),
        Code::WrongCall
    );
}

#[trace("FR-002-AC-6")]
#[test]
fn broker_refuses_unrequested_replies_and_authority_fields() {
    let now = Instant::now();
    let mut host = ready_host(now);
    let call_id = CallId::new(NonZeroU32::MIN);
    let denial = BrokerReply::Error(BrokerDenial {
        code: BrokerFailure::CapabilityDenied,
    });
    assert_eq!(
        host.broker_reply(call_id, denial, now).unwrap_err().code(),
        Code::WrongCall
    );

    let authority_claim = br#"{"protocol_version":1,"request_id":"fixture-1","message":{"broker_request":{"call_id":1,"operation":{"name":"fixture.lookup","version":2},"parameters":{"object":"sample"},"grant":"forged"}}}
"#;
    assert_eq!(
        read_frame::<ModuleMessage>(&mut &authority_claim[..])
            .unwrap_err()
            .code(),
        Code::MalformedFrame
    );

    for mut request in [
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"broker_request":{"call_id":1,"operation":{"name":"fixture.lookup","version":2},"parameters":{"object":"sample","object":"different"}}}}
"#[..],
        &br#"{"protocol_version":1,"request_id":"fixture-1","message":{"broker_request":{"call_id":1,"operation":{"name":"fixture.lookup","version":2},"parameters":{"object":"sample","audience":"unapproved"}}}}
"#[..],
    ] {
        let decoded: ModuleFrame = read_frame(&mut request).unwrap().unwrap();
        let ModuleMessage::BrokerRequest(request) = decoded.into_message() else {
            panic!("expected a broker request");
        };
        assert_eq!(request.parameters.decode::<FixtureParameters>().unwrap_err().code(), Code::MalformedFrame);
    }
}

#[trace("FR-002-AC-2")]
#[test]
fn completed_terminal_report_preserves_integer_and_decimal_tokens() {
    let payload = r#"{"integer":18446744073709551617,"decimal":0.12345678901234567890123456789,"exponent":1e999}"#;
    let raw = terminal_frame_json(payload);
    let frame: ModuleFrame = read_frame(&mut raw.as_bytes()).unwrap().unwrap();
    let now = Instant::now();
    let mut host = ready_host(now);

    assert!(matches!(
        host.receive(frame, now).unwrap(),
        HostEvent::TerminalPending
    ));
    for event in [
        ProcessEvent::CleanExit,
        ProcessEvent::StdoutEof,
        ProcessEvent::StderrEof,
    ] {
        host.observe(event, now).unwrap();
    }
    let report = host.take_report(now).unwrap().unwrap();
    assert!(
        matches!(&report, TerminalReport::Partial { payload: value } if value.as_str() == payload)
    );

    let mut forwarded = Vec::new();
    write_frame(&mut forwarded, &module(ModuleMessage::Terminal(report))).unwrap();
    assert_eq!(forwarded, raw.as_bytes());
}

#[trace("FR-002-AC-5")]
#[test]
fn depth_boundary_is_shared_by_the_reader_and_writer() {
    // The frame, message and terminal report contribute three enclosing objects.
    let value_depth = MAX_FRAME_DEPTH - 3;
    let nested = |count: usize| {
        format!(
            r#"{}"quote: \" [{{ escaped \\ ]}}"{}"#,
            "[".repeat(count),
            "]".repeat(count)
        )
    };
    let frame = |count| {
        module(ModuleMessage::Terminal(TerminalReport::Partial {
            payload: JsonPayload::try_parse(&nested(count)).unwrap(),
        }))
    };
    let mut wire = Vec::new();
    write_frame(&mut wire, &frame(value_depth)).unwrap();
    assert_eq!(wire, terminal_frame_json(&nested(value_depth)).as_bytes());
    let received: ModuleFrame = read_frame(&mut wire.as_slice()).unwrap().unwrap();
    assert!(matches!(
        received.into_message(),
        ModuleMessage::Terminal(TerminalReport::Partial { payload }) if payload.as_str() == nested(value_depth)
    ));

    let mut over_limit = Vec::new();
    assert_eq!(
        write_frame(&mut over_limit, &frame(value_depth + 1))
            .unwrap_err()
            .code(),
        Code::FrameTooDeep
    );
    assert!(over_limit.is_empty());
    let encoded = terminal_frame_json(&nested(value_depth + 1));
    assert_eq!(
        read_frame::<ModuleMessage>(&mut encoded.as_bytes())
            .unwrap_err()
            .code(),
        Code::FrameTooDeep
    );

    let deep_value = (0..128).fold(Value::Null, |value, _| Value::Array(vec![value]));
    assert_eq!(
        JsonPayload::try_encode(&deep_value).unwrap_err().code(),
        Code::FrameTooDeep
    );
}

fn terminal_frame_json(payload: &str) -> String {
    format!(
        r#"{{"protocol_version":1,"request_id":"fixture-1","message":{{"terminal":{{"status":"partial","payload":{payload}}}}}}}"#
    ) + "\n"
}

#[trace("FR-002-AC-6")]
#[test]
fn broker_operation_name_and_version_limits_round_trip() {
    let max_version = NonZeroU32::new(u32::MAX).unwrap();
    let max_segments = std::iter::repeat_n("a", 64).collect::<Vec<_>>().join(".");
    for (name, version) in [
        ("a9-b".to_owned(), NonZeroU32::MIN),
        ("a".repeat(128), max_version),
        (max_segments, max_version),
    ] {
        let op = Operation {
            name: OperationName::try_new(&name).unwrap(),
            version,
        };
        let frame = module(ModuleMessage::BrokerRequest(BrokerRequest {
            call_id: CallId::new(NonZeroU32::MIN),
            operation: op.clone(),
            parameters: parameters(),
        }));
        let mut encoded = Vec::new();
        write_frame(&mut encoded, &frame).unwrap();
        let decoded: ModuleFrame = read_frame(&mut encoded.as_slice()).unwrap().unwrap();
        assert!(
            matches!(decoded.into_message(), ModuleMessage::BrokerRequest(request) if request.operation == op)
        );
    }

    for name in [
        String::new(),
        "a".repeat(129),
        format!("{}a", "a.".repeat(64)),
        ".a".to_owned(),
        "a.".to_owned(),
        "a..b".to_owned(),
        "a.B".to_owned(),
        "a.1b".to_owned(),
        "a._b".to_owned(),
        "a.é".to_owned(),
    ] {
        assert_eq!(
            OperationName::try_new(&name).unwrap_err().code(),
            Code::MalformedFrame
        );
        assert_bad_operation(&name, "1");
    }

    for version in ["0", "-1", "4294967296", "1.5", r#""1""#] {
        assert_bad_operation("a", version);
    }
}

fn assert_bad_operation(name: &str, version: &str) {
    let wire = format!(
        r#"{{"protocol_version":1,"request_id":"fixture-1","message":{{"broker_request":{{"call_id":1,"operation":{{"name":"{name}","version":{version}}},"parameters":{{}}}}}}}}"#
    ) + "\n";
    assert_eq!(
        read_frame::<ModuleMessage>(&mut wire.as_bytes())
            .unwrap_err()
            .code(),
        Code::MalformedFrame,
        "accepted invalid broker operation name {name:?} or version {version}"
    );
}

#[trace("FR-002-AC-6")]
#[test]
fn observed_exit_rejects_buffered_and_outstanding_broker_calls() {
    let now = Instant::now();
    let request = module(ModuleMessage::BrokerRequest(BrokerRequest {
        call_id: CallId::new(NonZeroU32::MIN),
        operation: operation(),
        parameters: parameters(),
    }));

    let mut exited = ready_host(now);
    exited.observe(ProcessEvent::CleanExit, now).unwrap();
    assert_eq!(
        exited.receive(request.clone(), now).unwrap_err().code(),
        Code::BrokerAfterExit
    );
    assert_eq!(
        exited.take_report(now).unwrap_err().code(),
        Code::BrokerAfterExit
    );

    let mut outstanding = ready_host(now);
    let HostEvent::BrokerRequest(request) = outstanding.receive(request, now).unwrap() else {
        panic!("expected a live child's broker request");
    };
    assert_eq!(
        outstanding
            .observe(ProcessEvent::CleanExit, now)
            .unwrap_err()
            .code(),
        Code::BrokerAfterExit
    );
    let denial = BrokerReply::Error(BrokerDenial {
        code: BrokerFailure::CapabilityDenied,
    });
    assert_eq!(
        outstanding
            .broker_reply(request.call_id, denial, now)
            .unwrap_err()
            .code(),
        Code::BrokerAfterExit
    );
    assert_eq!(
        outstanding.take_report(now).unwrap_err().code(),
        Code::BrokerAfterExit
    );
}
