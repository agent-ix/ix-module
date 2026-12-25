// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Portable artifact paths and read-only containment checks.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use super::{ManifestError, ManifestErrorCode};

pub(super) fn check_relative(value: &str) -> Result<(), ManifestError> {
    if !value.split('/').all(portable_segment) {
        return Err(ManifestError::new(
            ManifestErrorCode::UnsafePath,
            "artifact path must use portable relative components",
        ));
    }
    Ok(())
}

fn portable_segment(segment: &str) -> bool {
    if segment.is_empty()
        || segment.ends_with('.')
        || !segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return false;
    }

    let stem = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        )
}

pub(super) fn canonical_root(root: &Path) -> Result<PathBuf, ManifestError> {
    let root = fs::canonicalize(root).map_err(|_| unavailable())?;
    if !root.is_dir() {
        return Err(unavailable());
    }
    Ok(root)
}

#[implements("FR-001-AC-5", "FR-047-AC-7")]
pub(super) fn resolve_entrypoint(root: &Path, relative: &str) -> Result<PathBuf, ManifestError> {
    check_relative(relative)?;
    let mut path = root.to_path_buf();
    for component in relative.split('/') {
        path.push(component);
        let metadata = fs::symlink_metadata(&path).map_err(|_| unavailable())?;
        if metadata.file_type().is_symlink() {
            return Err(unsafe_entrypoint());
        }
    }

    let resolved = fs::canonicalize(&path).map_err(|_| unavailable())?;
    if !resolved.starts_with(root) {
        return Err(unsafe_entrypoint());
    }
    if !resolved.is_file() {
        return Err(unavailable());
    }
    Ok(resolved)
}

fn unsafe_entrypoint() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::UnsafePath,
        "entrypoint must stay within the artifact without traversing symlinks",
    )
}

fn unavailable() -> ManifestError {
    ManifestError::new(
        ManifestErrorCode::ArtifactUnavailable,
        "artifact root or regular entrypoint file is unavailable",
    )
}
