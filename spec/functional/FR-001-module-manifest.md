---
type: FR
id: FR-001
title: "Admit version 1 module manifests"
relationships:
  - target: "ix://agent-ix/ix-cli/FR-047"
    type: "depends_on"
---

# FR-001: Admit version 1 module manifests

## Description

The IX module contract shall admit version 1 manifest declarations using the
static discovery rules of [IX CLI FR-047](ix://agent-ix/ix-cli/FR-047).

## Behavior

An artifact carries one UTF-8 `ix-module.toml` of at most 256 KiB at its root.
The [v1 schema](../ix-module-v1.schema.json) describes the shape of the parsed
TOML data. The [full fixture](../../tests/fixtures/full/ix-module.toml) shows
how all declarations are spelled. Fields outside the v1 schema and duplicate
TOML keys fail decoding. Missing contribution lists are empty.

### Artifact admission

The raw admission input is an artifact directory. The host supplies its
verified identity and holds the directory immutable through admission. The
host also supplies the running host version, platform, protocol majors, and
ownership and reservation data for the installation scope.

When the host requests admission, the library shall read the regular
`ix-module.toml` file at the artifact root using a 256 KiB byte limit. The
library returns a distinct failure for a missing file, a symlink or non-regular
file, an unreadable file, or input beyond the limit. If the bytes are invalid
UTF-8 or the TOML is invalid, then decoding fails with an invalid-document
error. The decoded declaration is an inert draft.

When decoding succeeds, the library shall compare the draft identity with the
host's verified identity before using its declarations or reservation grants.
An identity mismatch fails admission. The library validates the draft against
the host context and the same artifact directory. A caller-supplied detached
draft cannot enter artifact admission.

When all checks pass, the library shall return an admitted module with static
contributions, the derived storage namespace, the selected protocol when
needed, and resolved entrypoints from that artifact. The host owns installation,
registration, activation, and the artifact reference used for dispatch.

### Compatibility and storage

`manifest_version` is 1. `id` has the form `publisher/name`. Both identifier
components match `[a-z][a-z0-9-]*`. The derived storage namespace is
`mod-<publisher-length>-<publisher>-<name>` and is at most 64 bytes. Config and
secret names use the same component grammar and are unique within their
respective lists. Secret declarations carry names and descriptive metadata. A
qualified secret ID joins the derived namespace and the declared name with a dot.

The module version is SemVer and `compatibility.host` is a SemVer requirement
using Cargo's range syntax. `compatibility.protocols` declares distinct positive
structured protocol major versions. A manifest with any structured executable
needs a major supported by the host. If several majors overlap, admission selects
the highest. Passthrough needs only the host version and platform checks.
`compatibility.platforms` is an optional list of lowercase `os/arch` pairs
using Rust's OS and architecture names. An empty list admits all platforms.

### Commands and executable contributions

Each command contribution claims one unique root. Its routes use arrays of
lowercase segments relative to that root. An empty array selects the root.
Executable routes cannot duplicate or prefix each other. Every route carries
static help and a dispatch mode of `passthrough` or `structured`. Argument
names are unique on each route. Options and flags may have distinct
one-letter ASCII short names. Positionals list required values before optional
ones, and a repeatable positional comes last. Completion metadata describes
files, directories or a nonempty set of distinct literal values.

The host supplies root and storage ownership in the installation scope and
explicit route reservations for verified first-party providers. A manifest
claiming a host-reserved root must match an exact reserved route for every
declared route. Admission also rejects claims owned by another module and
storage namespaces reserved by the host or named in the manifest.

Executable paths use slash-separated ASCII components made of letters, digits,
dots, underscores and hyphens. Empty segments, traversal, trailing dots,
Windows device names, drive prefixes and backslashes are invalid. Admission
requires each executable to resolve to a regular file within the artifact root
through symlink-free components. Server start targets use the same executable
rules. The host holds the verified artifact through dispatch.

### Data contributions

Servers and command routes may list required module config and secret names.
Config declarations specify a scalar type of `string`, `boolean`, `integer` or
`float`. Profiles list typed references to command roots, servers or elements,
and bundles may also list profiles. A reference to the same module must resolve
in the manifest. Cross-module references are resolved at installation against
the selected verified modules. Elements name an HTTPS or SSH Git repository,
a full lowercase Git object revision and an optional repository-relative
template directory. Validation and selection of manifest metadata leave all
contributions inert.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | The v1 schema accepts the TOML data for all seven declaration categories and rejects explicit nulls in optional fields and protocol major zero. The shared Rust types expose static help and completion from the full fixture. | Test |
| FR-001-AC-2 | Admission rejects an unsupported manifest version, incompatible host or platform, or structured mode without a common protocol major. | Test |
| FR-001-AC-3 | Admission rejects duplicate or prefix-ambiguous declarations and missing local references. Admission rejects ownership conflicts and host-reserved roots except for exact routes assigned to the verified module. | Test |
| FR-001-AC-4 | Admission derives distinct bounded namespaces for qualified identities, rejects manifest-supplied or scope-reserved storage names, and qualifies only declared secret names. | Test |
| FR-001-AC-5 | Admission rejects paths outside the artifact or through symlinks and leaves the artifact and storage byte-for-byte intact and launches zero programs. | Test |
| FR-001-AC-6 | Admission reads the root manifest from the verified artifact directory. A missing, symlinked, non-regular, unreadable, oversized, or invalid document fails before admission. A document declaring a different identity fails before reservation checks. | Test |

## Dependencies

- [IX CLI FR-047](ix://agent-ix/ix-cli/FR-047)
