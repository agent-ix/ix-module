---
type: ADR
id: ADR-001
title: "Bind manifest admission to the verified artifact"
relationships:
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "realizes_requirement"
  - target: "ix://agent-ix/ix-cli/ADR-001"
    type: "depends_on"
---

# ADR-001: Bind manifest admission to the verified artifact

## Status

Proposed for manifest v1.

## Context

The host grants route and storage ownership to a verified module identity.
The admission API must establish that the declarations being evaluated belong
to the same artifact and identity.

## Decision

The host gives admission an immutable artifact directory, its verified
identity, and an installation-scope snapshot. Admission reads the root
manifest with a bounded reader and decodes an inert draft. The loader
compares the decoded identity with the host's verified identity before
consulting the snapshot, and resolves executable paths in the same directory.

The admitted result has private construction and carries the validated
declarations and resolved metadata. The host uses its artifact reference to
register and activate contributions.

## Consequences

Author tooling can serialize and decode drafts without opening an artifact.
Discovery takes the verified artifact context. A detached draft cannot reach
the reservation or entrypoint checks.
