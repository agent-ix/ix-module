// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Stable manifest failure codes shared with host callers.

/// Stable machine-readable reasons for rejecting a manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ManifestErrorCode {
    /// Artifact root does not contain a manifest.
    MissingManifest,
    /// Manifest file could not be read.
    ManifestUnavailable,
    /// Input exceeds the manifest size limit.
    ManifestTooLarge,
    /// TOML syntax or the document shape could not be decoded.
    InvalidDocument,
    /// Manifest format version is unsupported.
    UnsupportedManifest,
    /// Qualified identity is invalid or its namespace is too long.
    InvalidIdentity,
    /// The manifest identity differs from the identity verified by the host.
    IdentityMismatch,
    /// The running host version is outside the declared range.
    IncompatibleHost,
    /// The running platform is absent from the declared list.
    IncompatiblePlatform,
    /// No common structured protocol major exists.
    IncompatibleProtocol,
    /// A declaration has invalid metadata.
    InvalidDeclaration,
    /// A declaration repeats or ambiguously overlaps another.
    ConflictingDeclaration,
    /// A route cannot bind a host-reserved root.
    ReservedRoute,
    /// A route root is already owned by another module.
    RouteOwned,
    /// A derived storage namespace is reserved or owned by another module.
    StorageOwned,
    /// A local contribution, config key, or secret name is missing.
    UnknownReference,
    /// An artifact path has invalid syntax or unsafe resolution.
    UnsafePath,
    /// Artifact root or executable files could not be read.
    ArtifactUnavailable,
}

impl ManifestErrorCode {
    /// Returns the stable wire spelling of this code.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingManifest => "missing_manifest",
            Self::ManifestUnavailable => "manifest_unavailable",
            Self::ManifestTooLarge => "manifest_too_large",
            Self::InvalidDocument => "invalid_document",
            Self::UnsupportedManifest => "unsupported_manifest",
            Self::InvalidIdentity => "invalid_identity",
            Self::IdentityMismatch => "identity_mismatch",
            Self::IncompatibleHost => "incompatible_host",
            Self::IncompatiblePlatform => "incompatible_platform",
            Self::IncompatibleProtocol => "incompatible_protocol",
            Self::InvalidDeclaration => "invalid_declaration",
            Self::ConflictingDeclaration => "conflicting_declaration",
            Self::ReservedRoute => "reserved_route",
            Self::RouteOwned => "route_owned",
            Self::StorageOwned => "storage_owned",
            Self::UnknownReference => "unknown_reference",
            Self::UnsafePath => "unsafe_path",
            Self::ArtifactUnavailable => "artifact_unavailable",
        }
    }

    /// Lists every code returned by the contract.
    pub fn all() -> &'static [Self] {
        use ManifestErrorCode::*;
        &[
            MissingManifest,
            ManifestUnavailable,
            ManifestTooLarge,
            InvalidDocument,
            UnsupportedManifest,
            InvalidIdentity,
            IdentityMismatch,
            IncompatibleHost,
            IncompatiblePlatform,
            IncompatibleProtocol,
            InvalidDeclaration,
            ConflictingDeclaration,
            ReservedRoute,
            RouteOwned,
            StorageOwned,
            UnknownReference,
            UnsafePath,
            ArtifactUnavailable,
        ]
    }

    /// Looks up a stable code spelling.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::all()
            .iter()
            .copied()
            .find(|candidate| candidate.as_str() == code)
    }
}

/// Failure returned by manifest decoding or admission.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct ManifestError {
    code: ManifestErrorCode,
    message: Box<str>,
}

impl ManifestError {
    pub(super) fn new(code: ManifestErrorCode, message: impl Into<Box<str>>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Returns the stable category callers can match on.
    pub fn code(&self) -> ManifestErrorCode {
        self.code
    }
}
