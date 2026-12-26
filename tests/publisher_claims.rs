// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

use ix_module::publisher::{check_claim, ClaimRefusal, RESERVED_PUBLISHERS};
use ix_trace_rs::trace;

#[trace("FR-003-AC-1")]
#[test]
fn a_claim_follows_the_module_grammar_and_leaves_room_for_a_module() {
    let longest = "a".repeat(55);
    for name in ["acme", "a", "acme-2", longest.as_str()] {
        assert_eq!(check_claim(name, []), Ok(()), "{name}");
    }
    let too_long = "a".repeat(56);
    for name in [
        "",
        "Acme",
        "2acme",
        "-acme",
        "ac_me",
        "acme.io",
        "acme/tool",
        "acmé",
        &too_long,
    ] {
        assert_eq!(
            check_claim(name, []),
            Err(ClaimRefusal::InvalidName),
            "{name:?}"
        );
    }
}

#[trace("FR-003-AC-2")]
#[test]
fn agent_ix_names_and_their_look_alikes_are_reserved() {
    let look_alikes = [
        "agentix",
        "a-gent--ix",
        "agent-lx",
        "agent-1x",
        "ag3nt-ix",
        "the-4gentix",
        "a6entix",
        "a9entix",
        "aqentix",
        "agen7ix",
        "agent-ix-labs",
        "agentix-labs",
        "my-agent-ix",
        "agent-iix",
        "agent-ilx",
        "agent-lix",
        "agentiix",
        "aagenttix",
        "i-x",
        "my-i-x",
        "iix",
        "iix-tools",
        "ix-",
        "lx",
        "ix-tools",
        "my-ix",
        "my-1x",
    ];
    for name in RESERVED_PUBLISHERS.iter().copied().chain(look_alikes) {
        assert_eq!(
            check_claim(name, []),
            Err(ClaimRefusal::ReservedName),
            "{name}"
        );
    }
    for name in [
        "matrix",
        "unix-tools",
        "lxc",
        "agentic",
        "agent",
        "agent-ixia",
        "agent-lxc",
        "agent-lxd",
        "agent-lxml",
        "magentix",
        "reagentix",
    ] {
        assert_eq!(check_claim(name, []), Ok(()), "{name}");
    }
}

#[trace("FR-003-AC-3")]
#[test]
fn a_claimed_name_is_never_assigned_again() {
    let claimed = ["acme", "beta-labs"];
    for name in claimed {
        assert_eq!(
            check_claim(name, claimed),
            Err(ClaimRefusal::ClaimedName),
            "{name}"
        );
    }
    assert_eq!(check_claim("beta", claimed), Ok(()));
}

#[trace("FR-003-AC-1", "FR-003-AC-2", "FR-003-AC-3")]
#[test]
fn each_refusal_has_the_documented_code() {
    let code = |name| {
        check_claim(name, ["acme", "agent-ix"])
            .unwrap_err()
            .as_str()
    };
    assert_eq!(code("Agent-IX"), "invalid_name");
    assert_eq!(code("agent-ix"), "reserved_name");
    assert_eq!(code("acme"), "claimed_name");
}
