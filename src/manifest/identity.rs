// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Canonical module identity and storage namespace.

use std::fmt;
use std::str::FromStr;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{ManifestError, ManifestErrorCode};

const MAX_NAMESPACE_BYTES: usize = 64;

/// Canonical qualified publisher and module name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModuleId {
    publisher: String,
    name: String,
}

impl ModuleId {
    /// Constructs a canonical identity with a storage namespace of at most 64 bytes.
    #[implements("FR-001-AC-4", "FR-047-AC-7")]
    pub fn try_new(publisher: &str, name: &str) -> Result<Self, ManifestError> {
        if !identifier(publisher) || !identifier(name) {
            return Err(ManifestError::new(
                ManifestErrorCode::InvalidIdentity,
                "module identity requires lowercase ASCII publisher and name",
            ));
        }
        if publisher.len().saturating_add(name.len()) > MAX_NAMESPACE_BYTES {
            return Err(namespace_too_long());
        }

        let id = Self {
            publisher: publisher.to_owned(),
            name: name.to_owned(),
        };
        if id.storage_namespace().len() > MAX_NAMESPACE_BYTES {
            return Err(namespace_too_long());
        }
        Ok(id)
    }

    /// Returns the canonical publisher identifier.
    pub fn publisher(&self) -> &str {
        &self.publisher
    }

    /// Returns the canonical module name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Encodes the identity as a path-safe, unambiguous storage namespace.
    #[implements("FR-001-AC-4", "FR-047-AC-7")]
    pub fn storage_namespace(&self) -> String {
        format!(
            "mod-{}-{}-{}",
            self.publisher.len(),
            self.publisher,
            self.name
        )
    }
}

fn namespace_too_long() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::InvalidIdentity,
        "derived storage namespace exceeds 64 bytes",
    )
}

#[cfg(test)]
impl schemars::JsonSchema for ModuleId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ModuleId".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[a-z][a-z0-9-]*/[a-z][a-z0-9-]*$",
            "description": "Qualified publisher/name identity whose derived namespace fits 64 bytes."
        })
    }
}

impl fmt::Display for ModuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.publisher, self.name)
    }
}

impl FromStr for ModuleId {
    type Err = ManifestError;

    fn from_str(qualified: &str) -> Result<Self, Self::Err> {
        let (publisher, name) = qualified.split_once('/').ok_or_else(|| {
            ManifestError::new(
                ManifestErrorCode::InvalidIdentity,
                "module identity must be qualified as publisher/name",
            )
        })?;
        Self::try_new(publisher, name)
    }
}

impl TryFrom<String> for ModuleId {
    type Error = ManifestError;

    fn try_from(qualified: String) -> Result<Self, Self::Error> {
        qualified.parse()
    }
}

impl From<ModuleId> for String {
    fn from(id: ModuleId) -> Self {
        id.to_string()
    }
}

pub(crate) fn identifier(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
