---
type: FR
id: FR-002
title: "Exchange structured executable messages"
relationships:
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/ADR-001"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/FR-047"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/FR-052"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/FR-064"
    type: "depends_on"
---

# FR-002: Exchange structured executable messages

## Description

The IX module contract shall exchange a single versioned invocation and its
events over child stdin and stdout. Both endpoints use the same frame grammar
and transition rules. The host owns process supervision, rendering and
authority to start an executable or a provider operation.

## Behavior

### Framing and limits

A frame is one UTF-8 JSON object followed by LF. CRLF is accepted. An envelope
contains exactly `protocol_version`, `request_id` and `message`. The version is
the positive integer 1. The request ID is 1 to 64 ASCII letters, digits,
underscores or hyphens. The host assigns it and the child echoes it in every
frame. It correlates messages within the invocation. The message is a JSON
object with exactly one key from the sender's column below. The value is the
specified closed payload object.

| Host key | Payload | Child key | Payload |
|---|---|---|---|
| `invoke` | `command_path`, `argv` | `ready` | Empty object |
| `cancel` | Empty object | `progress` | `message` string |
| `broker_reply` | `call_id`, `reply` | `diagnostic` | `severity`, `message` string |
| | | `broker_request` | `call_id`, `operation`, `parameters` |
| | | `terminal` | Terminal report |

The command path is a nonempty array of admitted route identifiers, including
the command root. The remaining argv is an array of UTF-8 strings in input
order. Empty arguments and punctuation retain their exact values. NUL is
invalid. Diagnostic severity is `info`, `warning` or `error`. Terminal reports
have a `status` of `ok`, `partial`, `refused`, `invalid` or `internal`. The
first two carry a required JSON `payload`, including JSON null when selected
by the command. The contract retains the original JSON value text, including
all number tokens, through decoding and re-encoding. The other three carry a
typed status and `message` string. The host maps each status explicitly to
the corresponding CLI kit outcome and preserves the accepted payload's precision.
A structured child that delivers any valid outcome exits successfully at the
transport level.

If a frame exceeds 65,536 bytes including LF, then the reader shall refuse it
before buffering any further bytes. If a frame is truncated, malformed, has
unknown fields or variants, or has a mismatched envelope, then the exchange
fails. A frame may contain at most 64 levels of nested JSON objects and
arrays, counting the enclosing frame object as level one. JSON strings do
not increase depth. Both endpoints shall reject a deeper frame with
`frame_too_deep`. The writer shall apply the byte and depth limits before
writing any frame bytes. A failed
pipe write invalidates the exchange. Each direction allows 4,096 frames
including control and terminal frames. The host retains at most 65,536 bytes
of raw stderr diagnostics and continues draining the pipe through completion.
Rendering and text sanitization belong to the host.

### Invocation lifecycle

| State | Accepted transition |
|---|---|
| Start | The host sends one invoke frame with the negotiated version. After validating the invocation and its version, the child flushes one ready frame before running the command. |
| Awaiting readiness | A matching ready frame enters Running. Any other child frame fails negotiation. The host allows five seconds from session start for readiness. |
| Running | Progress and diagnostics stream independently of the result. One broker call may be outstanding. Its matching reply permits the next call. A terminal report is allowed when no broker call is outstanding. |
| Terminal pending | Hold the report while waiting for clean exit and EOF on stdout and stderr. Any later child frame fails the exchange. |
| Complete | Expose the report once, after matching readiness, one terminal report, successful direct-child exit, and EOF on both output pipes. |
| Cancelled | The host can cancel any unfinished exchange. The child stops emitting messages when it observes cancel. The host discards a buffered terminal report and starts owned process-tree cleanup. |
| Failed | A protocol or transport failure discards any pending report and prevents further transitions to Complete. |

When the host observes the first terminal frame or the direct child exits,
whichever comes first, the host starts a five-second completion deadline.
Progress, diagnostics and pipe activity never extend either deadline. A
running invocation has no elapsed-time limit in this protocol once ready
and before completion begins. Clean exit may precede consumption of already
buffered frames. If the host observes a clean exit with a broker call
outstanding or receives a buffered broker request after observing exit,
then the exchange fails with `broker_after_exit` and permits no new broker
admission or reply. The supervisor orders broker operation starts against
observed exit. An operation already started follows its own lifetime.
EOF on stdout without a report, unsuccessful direct-child exit and missed
deadlines yield `protocol_error` with a typed reason and phase. The host
terminates the owned child tree on protocol failure. On
cancellation, the host attempts the cancel frame, signals the owned process
tree, escalates after one second, closes its pipes and reaps the child.
The child reads control frames while the command is running.

### Mediated operations

The child sends sequential positive integer call IDs beginning at one. Each
request names an `operation`. The `name` contains one to 64 nonempty ASCII
segments separated by single dots and is at most 128 bytes including dots.
Each segment matches `[a-z][a-z0-9-]*`. The `version` is an integer from 1
through 4,294,967,295 inclusive. Its `parameters` object is defined by the registered
provider for that exact operation and version. The wire reader preserves the
parameter object for strict typed decoding by the provider. The host reply
echoes the outstanding call ID and contains either `{"ok":{"result":{...}}}`
with the provider's declared result object, or `{"error":{"code":"..."}}`
with a stable failure code. The broker catalog includes capability, trust,
inactive module, stale activation, artifact mismatch, uncertain publication,
invalid state, unavailable storage, invalid parameters, unavailable provider
and provider operation failure.

An invocation or call ID supplies correlation data. The wire protocol
carries no grant, source, scope, receipt, activation, credential selector,
destination or audience fields. The registered operation schema admits only
operation parameters. The host uses trusted context, the exact grant and the
current authorization lease through credential lookup and operation start.
It projects provider results and denies invalid or unapproved parameters
before looking up a credential. Credential values and host authorization
state stay with the host. Host launch, lease, revocation, environment,
process-tree and passthrough behavior are defined by the upstream requirements.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-002-AC-1 | A typed invocation round trips its exact UTF-8 argv and command path. The frame writer flushes the readiness frame. Wrong versions, mismatched IDs, duplicate readiness and events before readiness fail. | Test |
| FR-002-AC-2 | Progress and diagnostics are available before the terminal report. Only one report becomes available after successful exit and EOF on both pipes, in any observation order. A partial outcome retains its payload, including the exact text of numbers outside the 64-bit integer range. Unsuccessful exit or trailing frames suppress the report. | Test |
| FR-002-AC-3 | A deterministic clock reaches the readiness and completion deadlines. Both terminal-first and exit-first hanging exchanges fail without a result. A healthy running exchange may be idle for longer than either deadline. | Test |
| FR-002-AC-4 | Cancellation is encoded for the current identity. The host transcript drops the pending report and rejects further child frames. | Test |
| FR-002-AC-5 | Frames at the byte and nesting limits round trip. Exceeding either limit fails on read and write with a typed reason and emits zero bytes. Invalid UTF-8, truncated frames, wrong field types, unknown fields and variants and excess frames fail with typed reasons. | Test |
| FR-002-AC-6 | Sequenced broker requests use bounded operation names and versions. Duplicate, unsolicited and wrong-ID replies fail. A buffered request or outstanding call at observed exit fails with `broker_after_exit` and exposes no new request or reply. The decoder rejects top-level authority fields and preserves provider objects for strict typed decoding. A typed denial carries no raw provider data. | Test |

## Dependencies

- [Manifest version and route admission](./FR-001-module-manifest.md)
- [Structured exchange design](../architecture/ADR-002-bound-structured-exchange.md)
- [Executable supervision and broker policy](ix://agent-ix/ix-cli/ADR-001)
- [Operation authorization and revocation](ix://agent-ix/ix-cli/FR-064)
