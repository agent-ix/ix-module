// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Names that a publisher outside Agent IX can claim (FR-003).

use ix_trace_rs::implements;

use crate::manifest::ModuleId;

/// Publisher names that belong to Agent IX.
pub const RESERVED_PUBLISHERS: &[&str] = &["agent-ix", "ix"];

/// Shortest valid module name, which leaves the most room for the publisher.
const SHORTEST_MODULE: &str = "a";

/// Reason for refusing a claim to a publisher name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClaimRefusal {
    /// The name has no valid module identity.
    #[error("publisher name must match [a-z][a-z0-9-]* and have at most 55 bytes")]
    InvalidName,
    /// The name is an Agent IX name or looks like one.
    #[error("publisher name is reserved for Agent IX or looks like a reserved name")]
    ReservedName,
    /// A publisher claimed the name before.
    #[error("publisher name was claimed before and is never reassigned")]
    ClaimedName,
}

impl ClaimRefusal {
    /// Returns the stable spelling of this reason.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidName => "invalid_name",
            Self::ReservedName => "reserved_name",
            Self::ClaimedName => "claimed_name",
        }
    }
}

/// Checks whether a publisher outside Agent IX can claim `name`.
///
/// `claimed` holds every name that was claimed before, with those of publishers that left the
/// catalog. An accepted name can still confuse a reader, so a person reviews each claim.
///
/// # Errors
/// Returns the first broken rule, in the order of the [`ClaimRefusal`] variants.
#[implements("FR-003-AC-1", "FR-003-AC-2", "FR-003-AC-3")]
pub fn check_claim<'a>(
    name: &str,
    claimed: impl IntoIterator<Item = &'a str>,
) -> Result<(), ClaimRefusal> {
    if ModuleId::try_new(name, SHORTEST_MODULE).is_err() {
        return Err(ClaimRefusal::InvalidName);
    }
    if is_reserved(name) {
        return Err(ClaimRefusal::ReservedName);
    }
    if claimed.into_iter().any(|earlier| earlier == name) {
        return Err(ClaimRefusal::ClaimedName);
    }
    Ok(())
}

/// Whether a part of `name`, or several parts in a row, read as an Agent IX name.
#[implements("FR-003-AC-2")]
fn is_reserved(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    (1..=parts.len())
        .flat_map(|length| parts.windows(length))
        .any(|run| {
            let folded = fold(&run.concat());
            RESERVED_PUBLISHERS
                .iter()
                .any(|reserved| fold(reserved) == folded)
        })
}

/// Drops hyphens, replaces characters that read like a letter of a reserved name, and reduces
/// each run of one character to a single one.
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for character in text.chars().filter(|character| *character != '-') {
        let character = match character {
            '1' | 'l' => 'i',
            '3' => 'e',
            '4' => 'a',
            '6' | '9' | 'q' => 'g',
            '7' => 't',
            other => other,
        };
        if !folded.ends_with(character) {
            folded.push(character);
        }
    }
    folded
}
