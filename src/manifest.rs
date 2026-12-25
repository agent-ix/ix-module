// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Version 1 manifest types and read-only artifact admission.

mod admission;
mod error;
mod identity;
mod path;

pub use admission::{admit_artifact, AdmissionContext, AdmittedModule, HOST_RESERVED_ROOTS};
pub use error::{ManifestError, ManifestErrorCode};
pub(crate) use identity::identifier;
pub use identity::ModuleId;

use std::num::NonZeroU32;

use ix_trace_rs::implements;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

/// File name of the manifest at the artifact root.
pub const MANIFEST_FILE: &str = "ix-module.toml";

/// Manifest format supported by this crate.
pub const MANIFEST_VERSION: u32 = 1;

/// Maximum accepted UTF-8 manifest size in bytes.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// Static declarations read by the host and written by module authors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ModuleManifest {
    /// Wire format version, independent of module and protocol versions.
    #[cfg_attr(test, schemars(schema_with = "manifest_version_schema"))]
    pub manifest_version: u32,
    /// Qualified publisher and module name.
    pub id: ModuleId,
    /// Release version of the module artifact.
    #[cfg_attr(test, schemars(with = "String"))]
    pub version: Version,
    /// Runtime compatibility declared by the author.
    pub compatibility: Compatibility,
    /// Command contributions, each claiming one root.
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// Servers with an explicitly selectable start target.
    #[serde(default)]
    pub servers: Vec<ServerContribution>,
    /// Profiles selecting other contributions.
    #[serde(default)]
    pub profiles: Vec<ProfileContribution>,
    /// Templates pinned to repository revisions.
    #[serde(default)]
    pub elements: Vec<ElementContribution>,
    /// Bundles collecting contributions for selection.
    #[serde(default)]
    pub bundles: Vec<BundleContribution>,
    /// Typed configuration keys in the derived module namespace.
    #[serde(default)]
    pub config: Vec<ConfigDeclaration>,
    /// Secret names scoped to the derived module namespace.
    #[serde(default)]
    pub secrets: Vec<SecretDeclaration>,
}

impl ModuleManifest {
    /// Decodes a strict v1 draft for author tooling. Use [`admit_artifact`] for discovery.
    #[implements("FR-001-AC-1", "FR-001-AC-2", "FR-047-AC-7")]
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        if source.len() > MAX_MANIFEST_BYTES {
            return Err(manifest_too_large());
        }

        let manifest: Self = toml::from_str(source).map_err(|error| {
            let message = match error.span() {
                Some(span) => format!("invalid manifest TOML at byte {}", span.start),
                None => "invalid manifest TOML".to_owned(),
            };
            ManifestError::new(ManifestErrorCode::InvalidDocument, message)
        })?;
        manifest.check_version()?;
        Ok(manifest)
    }

    fn check_version(&self) -> Result<(), ManifestError> {
        if self.manifest_version != MANIFEST_VERSION {
            return Err(ManifestError::new(
                ManifestErrorCode::UnsupportedManifest,
                format!("unsupported manifest version {}", self.manifest_version),
            ));
        }
        Ok(())
    }
}

fn manifest_too_large() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::ManifestTooLarge,
        "manifest exceeds 256 KiB",
    )
}

#[cfg(test)]
fn manifest_version_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type": "integer", "const": MANIFEST_VERSION})
}

/// Host versions, platforms and structured protocol majors accepted by a module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    /// SemVer requirement for the running host.
    #[cfg_attr(test, schemars(with = "String"))]
    pub host: VersionReq,
    /// Structured protocol major versions understood by the module.
    #[serde(default)]
    pub protocols: Vec<NonZeroU32>,
    /// Allowed `os/arch` pairs. An empty list admits all platforms.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// Routes owned by one command-root claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CommandContribution {
    /// Root command name.
    pub root: String,
    /// Executable leaves below the root.
    #[cfg_attr(test, schemars(length(min = 1)))]
    pub routes: Vec<CommandRoute>,
}

/// Static metadata for one executable route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CommandRoute {
    /// Segments relative to the claimed root. Use an empty list for the root itself.
    pub path: Vec<String>,
    /// Single-line help for this route.
    pub help: String,
    /// How to start and speak to the target.
    pub executable: Executable,
    /// Arguments in their help and positional parsing order.
    #[serde(default)]
    pub arguments: Vec<Argument>,
    /// Names of config keys required by the route.
    #[serde(default)]
    pub requires_config: Vec<String>,
    /// Names of secrets required by the route.
    #[serde(default)]
    pub requires_secrets: Vec<String>,
}

/// Static argument metadata available to help and completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Argument {
    /// Positional label or long option name without a leading dash.
    pub name: String,
    /// How the argument consumes values.
    pub kind: ArgumentKind,
    /// Single-line help for this argument.
    pub help: String,
    /// Single ASCII letter for an option or flag short form.
    #[cfg_attr(test, schemars(with = "String"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    /// Whether the caller must supply this argument.
    #[serde(default)]
    pub required: bool,
    /// Whether the caller may supply multiple values or occurrences.
    #[serde(default)]
    pub repeatable: bool,
    /// Static completion hints for argument values.
    #[cfg_attr(test, schemars(with = "Completion"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<Completion>,
}

/// Value consumption for a command argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ArgumentKind {
    /// Bare positional value.
    Positional,
    /// Named option taking a value.
    Option,
    /// Named switch with no value.
    Flag,
}

/// Static completion for an argument with values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Completion {
    /// File path completion.
    File {},
    /// Directory path completion.
    Directory {},
    /// Suggest a fixed list of literal values.
    Values {
        /// Allowed completion suggestions.
        #[cfg_attr(test, schemars(length(min = 1)))]
        values: Vec<String>,
    },
}

/// Target of an executable contribution within the artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Executable {
    /// Portable path relative to the artifact root.
    pub entrypoint: String,
    /// Process interaction mode.
    pub mode: DispatchMode,
}

/// Interaction mode declared by the executable author.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DispatchMode {
    /// Direct invocation using native arguments and inherited streams.
    Passthrough,
    /// Versioned structured invocation.
    Structured,
}

/// Explicitly selectable server declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ServerContribution {
    /// Name used by contribution references.
    pub name: String,
    /// Process that starts the server.
    pub start: Executable,
    /// Config names the server requires.
    #[serde(default)]
    pub requires_config: Vec<String>,
    /// Secret names the server requires.
    #[serde(default)]
    pub requires_secrets: Vec<String>,
}

/// A named profile composed of commands, servers and elements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ProfileContribution {
    /// Name used by contribution references.
    pub name: String,
    /// Contributions selected by the profile.
    pub members: Vec<ContributionRef>,
}

/// A named bundle composed of commands, servers, elements and profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BundleContribution {
    /// Name used by contribution references.
    pub name: String,
    /// Contributions selected by the bundle.
    pub members: Vec<ContributionRef>,
}

/// A contribution to resolve against a qualified module identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ContributionRef {
    /// Publisher and module name of the owner.
    pub module: ModuleId,
    /// Contribution category to resolve.
    pub kind: ContributionKind,
    /// Contribution name in that category, or command root.
    pub name: String,
}

/// Contribution categories selectable by profiles and bundles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ContributionKind {
    /// Command root.
    Command,
    /// Server name.
    Server,
    /// Element name.
    Element,
    /// Profile name.
    Profile,
}

/// Repository template pinned for explicit selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ElementContribution {
    /// Name used by contribution references.
    pub name: String,
    /// HTTPS or SSH repository URL.
    pub repository: String,
    /// Full lowercase Git object ID of the template revision.
    #[cfg_attr(test, schemars(regex(pattern = "^(?:[0-9a-f]{40}|[0-9a-f]{64})$")))]
    pub revision: String,
    /// Template directory within the pinned repository.
    #[cfg_attr(test, schemars(with = "String"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// Config key declared in the module's derived namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ConfigDeclaration {
    /// Config key name.
    pub name: String,
    /// Scalar accepted for this key.
    pub kind: ConfigKind,
}

/// Scalar types available for module config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ConfigKind {
    /// UTF-8 text.
    String,
    /// Boolean true or false.
    Boolean,
    /// Signed integer.
    Integer,
    /// Floating-point number.
    Float,
}

/// Name of a secret in the module's derived namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SecretDeclaration {
    /// Secret name the host may qualify after admission.
    pub name: String,
    /// Static purpose shown for this secret.
    pub description: String,
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::ModuleManifest;

    #[trace("FR-001-AC-1", "FR-047-AC-7")]
    #[test]
    fn published_schema_matches_v1_wire_types() {
        let schema = schemars::schema_for!(ModuleManifest);
        let generated = serde_json::to_string_pretty(&schema).expect("serialize derived schema");
        let published = include_str!("../spec/ix-module-v1.schema.json");
        assert!(
            generated == published.trim_end(),
            "publish the updated schema:\n{generated}"
        );
    }
}
