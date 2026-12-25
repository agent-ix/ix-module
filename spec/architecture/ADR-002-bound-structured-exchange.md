---
type: ADR
id: ADR-002
title: "Share structured exchange framing and transitions"
relationships:
  - target: "ix://agent-ix/ix-module/FR-002"
    type: "realizes_requirement"
  - target: "ix://agent-ix/ix-cli/ADR-001"
    type: "depends_on"
---

# ADR-002: Share structured exchange framing and transitions

## Status

Proposed for the structured executable v1 contract.

## Context

The host and child executable read and write the same invocation transcript.
The host also observes process exit and pipe closure independently from the
framed stream. Application payloads can contain numbers beyond the precision
of native numeric types.

## Decision

Use shared directional wire types and transition checks at both endpoints.
Apply the byte and nesting limits during encoding before flushing a frame
and during reading before typed decoding. Retain command payloads as
validated JSON text so the wire preserves numeric precision.

The host transcript validator releases the terminal report after clean exit
and both output pipes close. It rejects broker calls after observed exit.
The supervisor owns the exit observation order, deadline scheduling,
authorization to start broker operations, and process cleanup.

## Consequences

Both endpoints use the same frame grammar and transition rules. The
host can present buffered progress and complete an exit-first transcript.
Its broker uses the observed child lifetime together with current receipt
authority to decide whether a new operation may start.
