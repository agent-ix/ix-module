// SPDX-FileCopyrightText: 2026 Agent IX
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use ix_module::manifest::{
    admit_artifact, AdmissionContext, AdmittedModule, Completion, ConfigKind, ContributionKind,
    DispatchMode, ManifestError, ManifestErrorCode, ModuleId, ModuleManifest, MANIFEST_FILE,
    MAX_MANIFEST_BYTES,
};
use ix_trace_rs::trace;
use semver::Version;

const FULL: &str = include_str!("fixtures/full/ix-module.toml");
const MINIMAL: &str = include_str!("fixtures/minimal/ix-module.toml");
const LEGACY_STORAGE: &str = include_str!("fixtures/invalid/legacy-storage.toml");

struct Scope {
    verified_id: ModuleId,
    reserved_roots: BTreeSet<String>,
    reserved_routes: BTreeMap<Vec<String>, ModuleId>,
    root_owners: BTreeMap<String, ModuleId>,
    storage_owners: BTreeMap<String, ModuleId>,
    reserved_storage: BTreeSet<String>,
}

impl Default for Scope {
    fn default() -> Self {
        Self::for_module("sample/simple")
    }
}

impl Scope {
    fn for_module(id: &str) -> Self {
        Self {
            verified_id: id.parse().expect("canonical fixture module identity"),
            reserved_roots: BTreeSet::new(),
            reserved_routes: BTreeMap::new(),
            root_owners: BTreeMap::new(),
            storage_owners: BTreeMap::new(),
            reserved_storage: BTreeSet::new(),
        }
    }

    fn context<'a>(&'a self, root: &'a Path, host: &'a Version) -> AdmissionContext<'a> {
        AdmissionContext {
            host_version: host,
            platform: "linux/x86_64",
            protocols: &[1],
            artifact_root: root,
            verified_id: &self.verified_id,
            reserved_roots: &self.reserved_roots,
            reserved_routes: &self.reserved_routes,
            root_owners: &self.root_owners,
            storage_owners: &self.storage_owners,
            reserved_storage: &self.reserved_storage,
        }
    }
}

fn artifact(paths: &[&str]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("create artifact fixture");
    fs::create_dir(root.path().join("bin")).expect("create bin fixture directory");
    for path in paths {
        fs::write(root.path().join(path), b"static conformance fixture")
            .expect("write target fixture");
    }
    root
}

#[trace(
    "FR-001-AC-1",
    "FR-001-AC-2",
    "FR-001-AC-4",
    "FR-001-AC-5",
    "FR-003-AC-4",
    "FR-047-AC-7"
)]
#[test]
fn full_manifest_exposes_static_contributions_and_round_trips() {
    let root = artifact(&["bin/demo", "bin/server"]);
    let scope = Scope::for_module("agent-ix/demo-tools");
    let host = Version::new(1, 4, 0);
    let mut context = scope.context(root.path(), &host);
    context.protocols = &[2, 1];
    let manifest = ModuleManifest::parse(FULL).expect("parse full manifest");
    let encoded = toml::to_string(&manifest).expect("serialize manifest");
    assert_eq!(
        ModuleManifest::parse(&encoded).expect("round trip"),
        manifest
    );

    let admitted = admit_fixture(FULL, &context).expect("admit full manifest");
    let manifest = admitted.manifest();
    assert_eq!(manifest.id.to_string(), "agent-ix/demo-tools");
    assert_eq!(manifest.version, Version::new(1, 2, 3));
    assert_eq!(admitted.storage_namespace(), "mod-8-agent-ix-demo-tools");
    assert_eq!(admitted.protocol(), Some(2));
    assert_eq!(manifest.commands[0].root, "demo");
    let route = &manifest.commands[0].routes[0];
    assert_eq!(route.path, ["inspect"]);
    assert_eq!(route.help, "Inspect a workspace");
    assert_eq!(route.executable.mode, DispatchMode::Structured);
    assert_eq!(
        route.arguments[0].completion,
        Some(Completion::Directory {})
    );
    assert_eq!(
        route.arguments[1].completion,
        Some(Completion::Values {
            values: vec!["text".into(), "json".into()]
        })
    );
    assert_eq!(manifest.servers[0].start.entrypoint, "bin/server");
    assert_eq!(manifest.servers[0].requires_config, ["endpoint"]);
    assert_eq!(
        manifest.profiles[0].members[2].module.to_string(),
        "partner/extra-tools"
    );
    assert_eq!(
        manifest.bundles[0].members[0].kind,
        ContributionKind::Profile
    );
    assert_eq!(
        manifest.elements[0].directory.as_deref(),
        Some("templates/starter")
    );
    assert_eq!(manifest.config[2].kind, ConfigKind::Integer);
    assert_eq!(
        admitted.qualified_secret("service-token").as_deref(),
        Some("mod-8-agent-ix-demo-tools.service-token")
    );
    assert_eq!(admitted.qualified_secret("undeclared"), None);
    assert_eq!(
        admitted.entrypoint(&route.executable.entrypoint),
        Some(
            root.path()
                .join("bin/demo")
                .canonicalize()
                .expect("canonical target")
                .as_path()
        )
    );
    assert_eq!(
        fs::read(root.path().join("bin/demo")).unwrap(),
        b"static conformance fixture"
    );
    assert_eq!(
        fs::read(root.path().join(MANIFEST_FILE)).unwrap(),
        FULL.as_bytes()
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[trace("FR-001-AC-2", "FR-001-AC-3", "FR-001-AC-4", "FR-047-AC-7")]
#[test]
fn draft_shapes_are_strict_and_versions_are_explicit() {
    for source in [
        LEGACY_STORAGE.to_owned(),
        LEGACY_STORAGE.replace("core", "local"),
        MINIMAL.replace(
            "mode = \"passthrough\"",
            "mode = \"passthrough\", typo = true",
        ),
        MINIMAL.replace(
            "version = \"1.0.0\"",
            "version = \"1.0.0\"\nversion = \"1.0.1\"",
        ),
        MINIMAL.replace("mode = \"passthrough\"", "mode = \"native\""),
        FULL.replace("description = ", "value = "),
        FULL.replace("protocols = [1, 2]", "protocols = [0, 2]"),
        FULL.replace(
            "kind = \"directory\"",
            "kind = \"directory\", values = [\"bogus\"]",
        ),
    ] {
        let error = ModuleManifest::parse(&source).expect_err("invalid wire shape accepted");
        assert_eq!(error.code(), ManifestErrorCode::InvalidDocument);
        assert!(!error
            .to_string()
            .contains("Credential for the demo service"));
    }
    let unsupported = MINIMAL.replace("manifest_version = 1", "manifest_version = 2");
    assert_eq!(
        ModuleManifest::parse(&unsupported)
            .expect_err("unsupported version")
            .code(),
        ManifestErrorCode::UnsupportedManifest,
    );
    assert_eq!(
        ModuleManifest::parse(&" ".repeat(MAX_MANIFEST_BYTES + 1))
            .expect_err("size cap")
            .code(),
        ManifestErrorCode::ManifestTooLarge,
    );
}

#[trace("FR-001-AC-2", "FR-047-AC-7")]
#[test]
fn host_platform_and_structured_protocol_are_checked_independently() {
    let root = artifact(&["bin/run", "bin/demo", "bin/server"]);
    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    let mut context = scope.context(root.path(), &host);
    let incompatible = include_str!("fixtures/invalid/host-version.toml");
    assert_eq!(
        refusal(incompatible, &context),
        ManifestErrorCode::IncompatibleHost
    );
    let full_id = "agent-ix/demo-tools".parse().unwrap();
    context.verified_id = &full_id;
    context.platform = "windows/x86_64";
    assert_eq!(
        refusal(FULL, &context),
        ManifestErrorCode::IncompatiblePlatform
    );
    context.platform = "linux/x86_64";
    context.protocols = &[3];
    assert_eq!(
        refusal(FULL, &context),
        ManifestErrorCode::IncompatibleProtocol
    );
    context.verified_id = &scope.verified_id;
    let minimal = admit_fixture(MINIMAL, &context).unwrap();
    assert_eq!(minimal.protocol(), None);
    assert!(minimal.manifest().config.is_empty());
    assert!(minimal.manifest().commands[0].routes[0]
        .arguments
        .is_empty());
}

#[trace("FR-001-AC-3", "FR-047-AC-7")]
#[test]
fn admission_refuses_overlapping_roots_and_bad_local_metadata() {
    let root = artifact(&["bin/run", "bin/demo", "bin/server"]);
    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    let context = scope.context(root.path(), &host);
    let ambiguous = include_str!("fixtures/invalid/ambiguous-routes.toml");
    assert_eq!(
        refusal(ambiguous, &context),
        ManifestErrorCode::ConflictingDeclaration
    );
    let scope = Scope::for_module("agent-ix/demo-tools");
    let context = scope.context(root.path(), &host);
    assert_eq!(
        refusal(
            &FULL.replace("path = [\"export\"]", "path = [\"inspect\"]"),
            &context
        ),
        ManifestErrorCode::ConflictingDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("name = \"timeout\"", "name = \"port\""),
            &context
        ),
        ManifestErrorCode::ConflictingDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("name = \"demo-service\" }", "name = \"missing\" }"),
            &context
        ),
        ManifestErrorCode::UnknownReference,
    );
    assert_eq!(
        refusal(
            &FULL.replace(
                "requires_secrets = [\"service-token\"]",
                "requires_secrets = [\"missing\"]"
            ),
            &context
        ),
        ManifestErrorCode::UnknownReference,
    );
    assert_eq!(
        refusal(&FULL.replace("short = \"v\"", "short = \"f\""), &context),
        ManifestErrorCode::ConflictingDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("kind = \"directory\"", "kind = \"values\", values = []"),
            &context
        ),
        ManifestErrorCode::InvalidDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("0123456789abcdef0123456789abcdef01234567", "main"),
            &context
        ),
        ManifestErrorCode::InvalidDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("https://example.com", "https://demo:secret@example.com"),
            &context
        ),
        ManifestErrorCode::InvalidDeclaration,
    );
    assert_eq!(
        refusal(
            &FULL.replace("https://example.com", "https:example.com"),
            &context
        ),
        ManifestErrorCode::InvalidDeclaration,
    );
}

#[trace("FR-001-AC-3", "FR-047-AC-7")]
#[test]
fn reserved_paths_need_exact_host_permissions_and_an_available_root() {
    let root = artifact(&["bin/run"]);
    let mut scope = Scope::default();
    let host = Version::new(1, 4, 0);
    for reserved in [
        "config", "down", "elements", "flow", "help", "list", "local", "login", "logout",
        "secrets", "tunnel", "up", "update", "version", "whoami",
    ] {
        let source = MINIMAL.replace("root = \"simple\"", &format!("root = \"{reserved}\""));
        assert_eq!(
            refusal(&source, &scope.context(root.path(), &host)),
            ManifestErrorCode::ReservedRoute
        );
    }

    scope.reserved_roots.insert("marketplace".into());
    let marketplace = MINIMAL.replace("root = \"simple\"", "root = \"marketplace\"");
    assert_eq!(
        refusal(&marketplace, &scope.context(root.path(), &host)),
        ManifestErrorCode::ReservedRoute
    );

    let first_party = MINIMAL.replace("root = \"simple\"", "root = \"flow\"");
    let module: ModuleId = "sample/simple".parse().unwrap();
    scope
        .reserved_routes
        .insert(vec!["flow".into()], module.clone());
    let admitted = admit_fixture(&first_party, &scope.context(root.path(), &host))
        .expect("exact reserved route granted by host");
    assert_eq!(admitted.manifest().commands[0].root, "flow");
    let sibling = first_party.replace("path = []", "path = [\"run\"]");
    assert_eq!(
        refusal(&sibling, &scope.context(root.path(), &host)),
        ManifestErrorCode::ReservedRoute
    );
    let impostor = first_party.replace("sample/simple", "other/simple");
    let other_id = "other/simple".parse().unwrap();
    let mut other_context = scope.context(root.path(), &host);
    other_context.verified_id = &other_id;
    assert_eq!(
        refusal(&impostor, &other_context),
        ManifestErrorCode::ReservedRoute
    );

    scope
        .root_owners
        .insert("simple".into(), "other/simple".parse().unwrap());
    assert_eq!(
        refusal(MINIMAL, &scope.context(root.path(), &host)),
        ManifestErrorCode::RouteOwned
    );
}

#[trace("FR-001-AC-4", "FR-047-AC-7")]
#[test]
fn module_namespace_is_unambiguous_bounded_and_scope_checked() {
    let left = ModuleId::try_new("a-b", "c").unwrap();
    let right = ModuleId::try_new("a", "b-c").unwrap();
    assert_eq!(left.storage_namespace(), "mod-3-a-b-c");
    assert_eq!(right.storage_namespace(), "mod-1-a-b-c");
    for invalid in ["Sample/plain", "sample/../plain", "a/b/c", "a/ß"] {
        assert_eq!(
            invalid.parse::<ModuleId>().unwrap_err().code(),
            ManifestErrorCode::InvalidIdentity
        );
    }
    assert_eq!(
        ModuleId::try_new("a", &"b".repeat(56))
            .unwrap()
            .storage_namespace()
            .len(),
        64
    );
    assert_eq!(
        ModuleId::try_new("a", &"b".repeat(57)).unwrap_err().code(),
        ManifestErrorCode::InvalidIdentity
    );

    let root = artifact(&["bin/run"]);
    let host = Version::new(1, 4, 0);
    let mut scope = Scope::default();
    let id: ModuleId = "sample/simple".parse().unwrap();
    scope
        .storage_owners
        .insert(id.storage_namespace(), "another/owner".parse().unwrap());
    assert_eq!(
        refusal(MINIMAL, &scope.context(root.path(), &host)),
        ManifestErrorCode::StorageOwned
    );

    scope
        .storage_owners
        .insert(id.storage_namespace(), id.clone());
    let admitted = admit_fixture(MINIMAL, &scope.context(root.path(), &host)).unwrap();
    assert_eq!(admitted.storage_namespace(), id.storage_namespace());

    scope.reserved_storage.insert(id.storage_namespace());
    assert_eq!(
        refusal(MINIMAL, &scope.context(root.path(), &host)),
        ManifestErrorCode::StorageOwned
    );
}

#[trace("FR-001-AC-5", "FR-047-AC-7")]
#[test]
fn entrypoint_paths_are_portable_relative_and_resolve_to_regular_files() {
    let root = artifact(&["bin/run"]);
    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    let context = scope.context(root.path(), &host);
    for path in [
        "/tmp/escape",
        "C:/escape",
        "bin/../escape",
        "bin//run",
        "bin/./run",
        "bin/CON.txt",
        "bin/target.",
    ] {
        assert_eq!(
            refusal(&MINIMAL.replace("bin/run", path), &context),
            ManifestErrorCode::UnsafePath,
            "{path}"
        );
    }
    assert_eq!(
        refusal(&MINIMAL.replace("bin/run", "bin"), &context),
        ManifestErrorCode::ArtifactUnavailable
    );
    assert_eq!(
        refusal(&MINIMAL.replace("bin/run", "bin/missing"), &context),
        ManifestErrorCode::ArtifactUnavailable
    );
    assert_eq!(
        refusal(include_str!("fixtures/invalid/unsafe-path.toml"), &context),
        ManifestErrorCode::UnsafePath,
    );
    assert_eq!(
        fs::read(root.path().join("bin/run")).unwrap(),
        b"static conformance fixture"
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    assert_eq!(fs::read_dir(root.path().join("bin")).unwrap().count(), 1);
}

#[trace("FR-001-AC-5", "FR-047-AC-7")]
#[cfg(unix)]
#[test]
fn entrypoint_paths_reject_symlinked_files_and_directories() {
    use std::os::unix::fs::symlink;

    let root = artifact(&["bin/run"]);
    let outside = artifact(&["bin/run"]);
    symlink(
        outside.path().join("bin/run"),
        root.path().join("bin/outside"),
    )
    .unwrap();
    symlink(outside.path().join("bin"), root.path().join("outside")).unwrap();
    symlink(root.path().join("bin/run"), root.path().join("bin/alias")).unwrap();
    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    let context = scope.context(root.path(), &host);
    for path in ["bin/outside", "outside/run", "bin/alias"] {
        assert_eq!(
            refusal(&MINIMAL.replace("bin/run", path), &context),
            ManifestErrorCode::UnsafePath
        );
    }
}

#[trace("FR-001-AC-6", "FR-047-AC-7")]
#[test]
fn admission_requires_the_manifest_in_the_verified_artifact_root() {
    let root = artifact(&["bin/run"]);
    let detached = artifact(&["bin/run"]);
    fs::write(detached.path().join(MANIFEST_FILE), MINIMAL).unwrap();
    let draft = ModuleManifest::parse(MINIMAL).expect("detached draft decodes");
    assert_eq!(draft.id.to_string(), "sample/simple");

    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    let context = scope.context(root.path(), &host);
    assert_eq!(
        admit_artifact(&context).unwrap_err().code(),
        ManifestErrorCode::MissingManifest
    );

    let path = root.path().join(MANIFEST_FILE);
    fs::create_dir(&path).unwrap();
    assert_eq!(
        admit_artifact(&context).unwrap_err().code(),
        ManifestErrorCode::UnsafePath
    );
    fs::remove_dir(&path).unwrap();
    fs::write(&path, [0xff]).unwrap();
    assert_eq!(
        admit_artifact(&context).unwrap_err().code(),
        ManifestErrorCode::InvalidDocument
    );
    assert_eq!(
        refusal("manifest_version = ", &context),
        ManifestErrorCode::InvalidDocument
    );
    let unsupported = MINIMAL.replace("manifest_version = 1", "manifest_version = 2");
    assert_eq!(
        refusal(&unsupported, &context),
        ManifestErrorCode::UnsupportedManifest
    );

    let mut exact_limit = MINIMAL.to_owned();
    exact_limit.extend(std::iter::repeat_n(' ', MAX_MANIFEST_BYTES - MINIMAL.len()));
    let admitted = admit_fixture(&exact_limit, &context).expect("manifest at the limit");
    assert_eq!(admitted.manifest(), &draft);
    let over_limit = exact_limit + " ";
    assert_eq!(
        refusal(&over_limit, &context),
        ManifestErrorCode::ManifestTooLarge
    );
    assert_eq!(fs::read(&path).unwrap(), over_limit.as_bytes());
}

#[trace("FR-001-AC-6", "FR-047-AC-7")]
#[cfg(unix)]
#[test]
fn admission_rejects_a_manifest_symlink_at_the_artifact_root() {
    let root = artifact(&["bin/run"]);
    let detached = artifact(&[]);
    let source = detached.path().join(MANIFEST_FILE);
    fs::write(&source, MINIMAL).unwrap();
    std::os::unix::fs::symlink(&source, root.path().join(MANIFEST_FILE)).unwrap();
    let scope = Scope::default();
    let host = Version::new(1, 4, 0);
    assert_eq!(
        admit_artifact(&scope.context(root.path(), &host))
            .unwrap_err()
            .code(),
        ManifestErrorCode::UnsafePath
    );
    assert_eq!(fs::read(source).unwrap(), MINIMAL.as_bytes());
}

#[trace("FR-001-AC-3", "FR-001-AC-6", "FR-047-AC-7")]
#[test]
fn manifest_cannot_use_reservations_for_an_identity_not_verified_for_the_artifact() {
    let root = artifact(&["bin/run"]);
    let mut scope = Scope::for_module("other/simple");
    let reserved_id = "sample/simple".parse().unwrap();
    scope
        .reserved_routes
        .insert(vec!["flow".into()], reserved_id);
    let host = Version::new(1, 4, 0);
    let source = MINIMAL.replace("root = \"simple\"", "root = \"flow\"");
    assert_eq!(
        refusal(&source, &scope.context(root.path(), &host)),
        ManifestErrorCode::IdentityMismatch,
    );
}

#[test]
fn error_codes_have_unique_machine_readable_spellings() {
    let mut seen = BTreeSet::new();
    for code in ManifestErrorCode::all() {
        assert!(seen.insert(code.as_str()));
        assert_eq!(ManifestErrorCode::from_code(code.as_str()), Some(*code));
    }
    assert_eq!(ManifestErrorCode::from_code("unknown"), None);
}

fn admit_fixture(
    source: &str,
    context: &AdmissionContext<'_>,
) -> Result<AdmittedModule, ManifestError> {
    fs::write(context.artifact_root.join(MANIFEST_FILE), source).expect("write fixture manifest");
    admit_artifact(context)
}

fn refusal(source: &str, context: &AdmissionContext<'_>) -> ManifestErrorCode {
    admit_fixture(source, context)
        .expect_err("fixture should be refused")
        .code()
}
