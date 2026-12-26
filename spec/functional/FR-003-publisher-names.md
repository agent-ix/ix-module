---
type: FR
id: FR-003
title: "Refuse reserved and claimed publisher names"
relationships:
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/FR-202"
    type: "references"
---

# FR-003: Refuse reserved and claimed publisher names

## Description

When a publisher outside Agent IX claims a name, the IX module contract shall
accept the name only if it is valid, not reserved and never claimed before.

## Behavior

A claim is the request of a publisher to use a name in the official catalog.
The check has three rules, in this order. The first rule that the name breaks
is the refusal that the library returns.

| Code | Refused name |
|---|---|
| `invalid_name` | It is not a publisher that [FR-001](./FR-001-module-manifest.md) accepts in a module identity, or it is longer than 55 bytes. With more bytes, no module name fits in the 64-byte storage namespace. |
| `reserved_name` | It is `agent-ix` or `ix`, or a look-alike of one of them. |
| `claimed_name` | It is equal to a name that was claimed before. |

The check applies to claims only. Admission of a manifest does not use it, so
the modules of `agent-ix` stay valid.

### Look-alikes

The folded form of a text is the text without hyphens, with these characters
replaced:

| Characters | Replaced by |
|---|---|
| `1`, `l` | `i` |
| `3` | `e` |
| `4` | `a` |
| `6`, `9`, `q` | `g` |
| `7` | `t` |

After the replacement, each run of one character becomes a single character. The
folded form of `agent-ilx` is therefore `agentix`.

The hyphens divide a name into parts. A name is reserved if one part, or several
parts in a row joined together, have the folded form `agentix` or `ix`.

| Refused | Reason |
|---|---|
| `agentix`, `ag3nt-ix`, `agent-lx`, `agent-iix` | All parts together fold to `agentix`. |
| `agentix-labs`, `my-agent-ix` | Some parts fold to `agentix`. |
| `i-x`, `iix`, `ix-tools`, `my-lx` | Some parts fold to `ix`. |

A longer part that contains one of these texts does not reserve a name, so
`matrix`, `unix-tools`, `agent-ixia`, `agent-lxc` and `magentix` are valid claims.
The rule finds no spelling mistakes, such as `agnetix`, and no added text without
a hyphen, such as `ixtools`. The person who reviews a claim can refuse a name that
this check accepts.

### Names are never reassigned

The caller supplies every name that was claimed before, with the names of
publishers that left the catalog. The library shall refuse each of them. A name
is therefore bound to its first publisher, and the modules, receipts and
withdrawals that carry the name keep their meaning.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-003-AC-1 | Names of the module grammar up to 55 bytes are accepted. An empty name, an uppercase letter, a leading digit or hyphen, an underscore, a dot, a slash, a non-ASCII letter and a name of 56 bytes are refused with `invalid_name`. | Test |
| FR-003-AC-2 | `agent-ix`, `ix` and names where one part, or several joined parts, fold to `agentix` or `ix` are refused with `reserved_name`. The refused names cover each replaced character and a repeated character. `agentic` and names that contain `agentix` or `ix` only inside a longer part are accepted. | Test |
| FR-003-AC-3 | A name that was claimed before is refused with `claimed_name`. Another name is accepted with the same earlier claims. | Test |
| FR-003-AC-4 | A manifest of the publisher `agent-ix` passes admission. | Test |

## Dependencies

- [Module identity](./FR-001-module-manifest.md)
- [Publishers in the official catalog](ix://agent-ix/ix-cli/FR-202)
