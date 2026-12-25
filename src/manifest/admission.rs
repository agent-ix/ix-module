// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Read-only admission against host compatibility and an installation scope.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use semver::Version;

use super::identity::identifier;
use super::path::{canonical_root, check_relative, resolve_entrypoint};
use super::{
    Argument, ArgumentKind, CommandContribution, Compatibility, Completion, ContributionKind,
    ContributionRef, DispatchMode, ElementContribution, Executable, ManifestError,
    ManifestErrorCode, ModuleId, ModuleManifest, MANIFEST_FILE, MAX_MANIFEST_BYTES,
};

/// Command roots owned or reserved by the base host.
pub const HOST_RESERVED_ROOTS: &[&str] = &[
    "config", "down", "elements", "flow", "help", "list", "local", "login", "logout", "secrets",
    "tunnel", "up", "update", "version", "whoami",
];

/// Host-verified inputs to admission, drawn from one consistent installation scope.
///
/// The host verifies the artifact and binds its expected identity before supplying
/// these inputs. It holds the artifact immutable through admission and keeps the
/// scope snapshot consistent through registration.
pub struct AdmissionContext<'a> {
    /// Running host version.
    pub host_version: &'a Version,
    /// Operating system and architecture in `os/arch` form.
    pub platform: &'a str,
    /// Structured protocol majors implemented by the running host.
    pub protocols: &'a [u32],
    /// Verified artifact directory selected by the host.
    pub artifact_root: &'a Path,
    /// Qualified identity verified by the host for this artifact.
    pub verified_id: &'a ModuleId,
    /// Additional reserved command roots from the running host registry.
    pub reserved_roots: &'a BTreeSet<String>,
    /// Exact reserved paths assigned by the host to verified module identities.
    pub reserved_routes: &'a BTreeMap<Vec<String>, ModuleId>,
    /// Current root owners, including modules visible to the same command registry.
    pub root_owners: &'a BTreeMap<String, ModuleId>,
    /// Storage namespace owners in the selected installation scope.
    pub storage_owners: &'a BTreeMap<String, ModuleId>,
    /// Additional storage namespaces reserved by the host in this scope.
    pub reserved_storage: &'a BTreeSet<String>,
}

/// Manifest and resolved metadata from a successful admission.
#[derive(Debug)]
pub struct AdmittedModule {
    manifest: ModuleManifest,
    storage_namespace: String,
    protocol: Option<u32>,
    entrypoints: BTreeMap<String, PathBuf>,
}

impl AdmittedModule {
    /// Returns admitted declarations, including static help and completion data.
    pub fn manifest(&self) -> &ModuleManifest {
        &self.manifest
    }

    /// Returns the selected structured protocol major, when needed.
    pub fn protocol(&self) -> Option<u32> {
        self.protocol
    }

    /// Returns the namespace for this module's isolated config and secret storage.
    pub fn storage_namespace(&self) -> &str {
        &self.storage_namespace
    }

    /// Qualifies a declared secret name in the admitted module namespace.
    #[implements("FR-001-AC-4", "FR-047-AC-7")]
    pub fn qualified_secret(&self, name: &str) -> Option<String> {
        self.manifest
            .secrets
            .iter()
            .any(|secret| secret.name == name)
            .then(|| format!("{}.{name}", self.storage_namespace))
    }

    /// Returns the canonical path of a declared entrypoint at admission time.
    ///
    /// Dispatch requires an immutable reference to the verified artifact.
    pub fn entrypoint(&self, relative: &str) -> Option<&Path> {
        self.entrypoints.get(relative).map(PathBuf::as_path)
    }
}

/// Reads and admits the root manifest from the host-verified artifact.
///
/// Admission uses bounded read-only I/O. The manifest must match the verified
/// identity before declarations are validated against the installation scope.
#[implements(
    "FR-001-AC-2",
    "FR-001-AC-3",
    "FR-001-AC-4",
    "FR-001-AC-5",
    "FR-001-AC-6",
    "FR-047-AC-7"
)]
pub fn admit_artifact(context: &AdmissionContext<'_>) -> Result<AdmittedModule, ManifestError> {
    let root = canonical_root(context.artifact_root)?;
    let manifest = read_manifest(&root)?;
    if &manifest.id != context.verified_id {
        return Err(ManifestError::new(
            ManifestErrorCode::IdentityMismatch,
            "manifest identity differs from the verified artifact identity",
        ));
    }

    let storage_namespace = manifest.check_storage(context)?;
    manifest.check_declarations(context)?;
    let executables = manifest.executables();
    let structured = executables
        .clone()
        .any(|target| target.mode == DispatchMode::Structured);
    let protocol = manifest
        .compatibility
        .select_protocol(context, structured)?;
    let mut entrypoints = BTreeMap::new();
    for relative in executables
        .map(|target| &target.entrypoint)
        .collect::<BTreeSet<_>>()
    {
        let resolved = resolve_entrypoint(&root, relative)?;
        entrypoints.insert(relative.clone(), resolved);
    }
    Ok(AdmittedModule {
        manifest,
        storage_namespace,
        protocol,
        entrypoints,
    })
}

fn read_manifest(root: &Path) -> Result<ModuleManifest, ManifestError> {
    let path = root.join(MANIFEST_FILE);
    let metadata = fs::symlink_metadata(&path).map_err(manifest_io_error)?;
    if !metadata.is_file() {
        return Err(ManifestError::new(
            ManifestErrorCode::UnsafePath,
            "artifact manifest must be a regular file",
        ));
    }

    let file = File::open(path).map_err(manifest_io_error)?;
    let mut source = Vec::new();
    file.take((MAX_MANIFEST_BYTES as u64) + 1)
        .read_to_end(&mut source)
        .map_err(manifest_io_error)?;
    if source.len() > MAX_MANIFEST_BYTES {
        return Err(super::manifest_too_large());
    }
    let source = std::str::from_utf8(&source).map_err(|_| {
        ManifestError::new(
            ManifestErrorCode::InvalidDocument,
            "manifest is not valid UTF-8",
        )
    })?;
    ModuleManifest::parse(source)
}

fn manifest_io_error(error: io::Error) -> ManifestError {
    if error.kind() == io::ErrorKind::NotFound {
        return ManifestError::new(
            ManifestErrorCode::MissingManifest,
            "artifact root is missing ix-module.toml",
        );
    }
    ManifestError::new(
        ManifestErrorCode::ManifestUnavailable,
        "artifact manifest could not be read",
    )
}

impl ModuleManifest {
    fn check_storage(&self, context: &AdmissionContext<'_>) -> Result<String, ManifestError> {
        let namespace = self.id.storage_namespace();
        if context.reserved_storage.contains(&namespace)
            || owned_by_another(context.storage_owners.get(&namespace), &self.id)
        {
            return Err(ManifestError::new(
                ManifestErrorCode::StorageOwned,
                "module storage namespace is reserved or belongs to another module",
            ));
        }
        Ok(namespace)
    }

    fn executables(&self) -> impl Iterator<Item = &Executable> + Clone {
        self.commands
            .iter()
            .flat_map(|command| command.routes.iter().map(|route| &route.executable))
            .chain(self.servers.iter().map(|server| &server.start))
    }

    fn check_declarations(&self, context: &AdmissionContext<'_>) -> Result<(), ManifestError> {
        let commands = declared_names(self.commands.iter().map(|command| command.root.as_str()))?;
        let servers = declared_names(self.servers.iter().map(|server| server.name.as_str()))?;
        let elements = declared_names(self.elements.iter().map(|element| element.name.as_str()))?;
        let profiles = declared_names(self.profiles.iter().map(|profile| profile.name.as_str()))?;
        declared_names(self.bundles.iter().map(|bundle| bundle.name.as_str()))?;
        let config = declared_names(self.config.iter().map(|config| config.name.as_str()))?;
        let secrets = declared_names(self.secrets.iter().map(|secret| secret.name.as_str()))?;

        for command in &self.commands {
            command.check_routes(context, &self.id)?;
        }
        let requirements = self
            .commands
            .iter()
            .flat_map(|command| &command.routes)
            .map(|route| (&route.requires_config, &route.requires_secrets))
            .chain(
                self.servers
                    .iter()
                    .map(|server| (&server.requires_config, &server.requires_secrets)),
            );
        for (required_config, required_secrets) in requirements {
            check_requirements(required_config, &config)?;
            check_requirements(required_secrets, &secrets)?;
        }
        for secret in &self.secrets {
            check_text(&secret.description)?;
        }
        for element in &self.elements {
            element.check_template()?;
        }

        let contributions = BTreeMap::from([
            (ContributionKind::Command, commands),
            (ContributionKind::Server, servers),
            (ContributionKind::Element, elements),
            (ContributionKind::Profile, profiles),
        ]);
        for profile in &self.profiles {
            self.check_members(&profile.members, &contributions, false)?;
        }
        for bundle in &self.bundles {
            self.check_members(&bundle.members, &contributions, true)?;
        }
        Ok(())
    }

    fn check_members(
        &self,
        members: &[ContributionRef],
        contributions: &BTreeMap<ContributionKind, BTreeSet<&str>>,
        allow_profiles: bool,
    ) -> Result<(), ManifestError> {
        let mut seen = BTreeSet::new();
        for member in members {
            check_name(&member.name)?;
            if !seen.insert(member) {
                return Err(duplicate());
            }
            if !allow_profiles && member.kind == ContributionKind::Profile {
                return Err(invalid("a profile cannot select another profile"));
            }
            if member.module == self.id
                && !contributions
                    .get(&member.kind)
                    .is_some_and(|names| names.contains(member.name.as_str()))
            {
                return Err(unknown());
            }
        }
        Ok(())
    }
}

impl Compatibility {
    fn select_protocol(
        &self,
        context: &AdmissionContext<'_>,
        structured: bool,
    ) -> Result<Option<u32>, ManifestError> {
        if !self.host.matches(context.host_version) {
            return Err(ManifestError::new(
                ManifestErrorCode::IncompatibleHost,
                "running host version does not match the manifest requirement",
            ));
        }

        let mut platforms = BTreeSet::new();
        for platform in &self.platforms {
            let valid = platform.split_once('/').is_some_and(|(os, arch)| {
                [os, arch].into_iter().all(|part| {
                    !part.is_empty()
                        && part.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                        })
                })
            });
            if !valid {
                return Err(invalid("platform must have lowercase os/arch syntax"));
            }
            if !platforms.insert(platform.as_str()) {
                return Err(duplicate());
            }
        }
        if !platforms.is_empty() && !platforms.contains(context.platform) {
            return Err(ManifestError::new(
                ManifestErrorCode::IncompatiblePlatform,
                "running platform is outside the manifest platform list",
            ));
        }

        let protocols: BTreeSet<_> = self.protocols.iter().map(|major| major.get()).collect();
        if protocols.len() != self.protocols.len() {
            return Err(duplicate());
        }
        if !structured {
            return Ok(None);
        }
        let selected = context
            .protocols
            .iter()
            .copied()
            .filter(|major| protocols.contains(major))
            .max();
        selected.map(Some).ok_or_else(|| {
            ManifestError::new(
                ManifestErrorCode::IncompatibleProtocol,
                "no common structured protocol major",
            )
        })
    }
}

impl CommandContribution {
    fn check_routes(
        &self,
        context: &AdmissionContext<'_>,
        id: &ModuleId,
    ) -> Result<(), ManifestError> {
        if self.routes.is_empty() {
            return Err(invalid("command contribution requires at least one route"));
        }
        if owned_by_another(context.root_owners.get(&self.root), id) {
            return Err(ManifestError::new(
                ManifestErrorCode::RouteOwned,
                format!("command root {} belongs to another module", self.root),
            ));
        }
        let reserved = HOST_RESERVED_ROOTS.contains(&self.root.as_str())
            || context.reserved_roots.contains(&self.root)
            || context
                .reserved_routes
                .keys()
                .any(|route| route.first() == Some(&self.root));

        let mut paths = BTreeSet::new();
        for route in &self.routes {
            let mut full_path = vec![self.root.clone()];
            for segment in &route.path {
                check_name(segment)?;
                full_path.push(segment.clone());
            }
            if !paths.insert(route.path.as_slice()) {
                return Err(duplicate());
            }
            if reserved && context.reserved_routes.get(&full_path) != Some(id) {
                return Err(ManifestError::new(
                    ManifestErrorCode::ReservedRoute,
                    format!(
                        "command path {} is reserved by the host",
                        full_path.join(" ")
                    ),
                ));
            }
            check_text(&route.help)?;
            check_arguments(&route.arguments)?;
        }
        if paths
            .iter()
            .zip(paths.iter().skip(1))
            .any(|(first, next)| next.starts_with(first))
        {
            return Err(duplicate());
        }
        Ok(())
    }
}

fn check_arguments(arguments: &[Argument]) -> Result<(), ManifestError> {
    declared_names(arguments.iter().map(|argument| argument.name.as_str()))?;
    let mut short_names = BTreeSet::new();
    let mut optional_positional_seen = false;
    let mut repeatable_positional_seen = false;
    for argument in arguments {
        check_text(&argument.help)?;
        if let Some(short) = &argument.short {
            if argument.kind == ArgumentKind::Positional
                || !matches!(short.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z'])
            {
                return Err(invalid(
                    "option or flag short name must be a single ASCII letter",
                ));
            }
            if !short_names.insert(short) {
                return Err(duplicate());
            }
        }
        if argument.kind == ArgumentKind::Positional {
            if repeatable_positional_seen || (optional_positional_seen && argument.required) {
                return Err(invalid("positional argument order is ambiguous"));
            }
            optional_positional_seen |= !argument.required;
            repeatable_positional_seen = argument.repeatable;
        }
        if let Some(completion) = &argument.completion {
            if argument.kind == ArgumentKind::Flag {
                return Err(invalid("flag cannot complete values"));
            }
            if let Completion::Values { values } = completion {
                check_completion_values(values)?;
            }
        }
    }
    Ok(())
}

fn check_completion_values(values: &[String]) -> Result<(), ManifestError> {
    if values.is_empty() {
        return Err(invalid(
            "literal completion requires at least one suggestion",
        ));
    }
    let mut seen = BTreeSet::new();
    for value in values {
        check_text(value)?;
        if !seen.insert(value) {
            return Err(duplicate());
        }
    }
    Ok(())
}

impl ElementContribution {
    fn check_template(&self) -> Result<(), ManifestError> {
        check_repository(&self.repository)?;
        if !matches!(self.revision.len(), 40 | 64)
            || !self
                .revision
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(invalid("element requires a full lowercase Git object ID"));
        }
        if let Some(directory) = &self.directory {
            check_relative(directory)?;
        }
        Ok(())
    }
}

fn check_repository(source: &str) -> Result<(), ManifestError> {
    const MESSAGE: &str =
        "element requires an HTTPS or SSH Git URL without passwords, query or fragment";
    let repository = url::Url::parse(source).map_err(|_| invalid(MESSAGE))?;
    let authority = match repository.scheme() {
        "https" if repository.username().is_empty() => source.strip_prefix("https://"),
        "ssh" => source.strip_prefix("ssh://"),
        _ => None,
    };
    if authority.is_none_or(|rest| rest.starts_with('/'))
        || !repository.has_host()
        || matches!(repository.path(), "" | "/")
        || repository.password().is_some()
        || repository.query().is_some()
        || repository.fragment().is_some()
        || source.chars().any(|character| {
            character.is_whitespace() || character.is_control() || character == '\\'
        })
    {
        return Err(invalid(MESSAGE));
    }
    Ok(())
}

fn declared_names<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeSet<&'a str>, ManifestError> {
    let mut seen = BTreeSet::new();
    for name in names {
        check_name(name)?;
        if !seen.insert(name) {
            return Err(duplicate());
        }
    }
    Ok(seen)
}

fn check_requirements(required: &[String], declared: &BTreeSet<&str>) -> Result<(), ManifestError> {
    let required = declared_names(required.iter().map(String::as_str))?;
    if !required.is_subset(declared) {
        return Err(unknown());
    }
    Ok(())
}

fn check_name(value: &str) -> Result<(), ManifestError> {
    if !identifier(value) {
        return Err(invalid(
            "declaration names and command path segments must be lowercase ASCII identifiers",
        ));
    }
    Ok(())
}

fn check_text(value: &str) -> Result<(), ManifestError> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(invalid(
            "static help and completion text must be nonempty and contain no control characters",
        ));
    }
    Ok(())
}

fn owned_by_another(owner: Option<&ModuleId>, id: &ModuleId) -> bool {
    owner.is_some_and(|owner| owner != id)
}

fn duplicate() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::ConflictingDeclaration,
        "duplicate or ambiguous manifest declaration",
    )
}

fn invalid(message: &'static str) -> ManifestError {
    ManifestError::new(ManifestErrorCode::InvalidDeclaration, message)
}

fn unknown() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::UnknownReference,
        "unresolved local contribution reference",
    )
}

#[cfg(test)]
mod tests {
    use std::io;

    use ix_trace_rs::trace;

    use super::{manifest_io_error, ManifestErrorCode};

    #[trace("FR-001-AC-6")]
    #[test]
    fn an_unreadable_manifest_is_distinguished_from_a_missing_one() {
        let error = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(
            manifest_io_error(error).code(),
            ManifestErrorCode::ManifestUnavailable
        );
    }
}
