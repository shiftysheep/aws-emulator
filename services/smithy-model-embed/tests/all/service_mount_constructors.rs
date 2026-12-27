// SPDX-License-Identifier: CC0-1.0

//! Every service of this workspace is mounted through a constructor whose ENGINE is already
//! named, so the crate that assembles them links that service's operation set instead of
//! compiling it again.
//!
//! RULE under test: **a service crate's mount entry point — the `EmulatedService::new` the
//! assembling crate calls — names the one shared engine concretely, so the operation set
//! behind it (every operation's handler, its wire codec and its boxed `dyn ErasedOperation`
//! dispatch) is monomorphised and compiled ONCE, in the crate that owns it, rather than once
//! more in every crate that mounts it.** A constructor left generic over the engine is
//! instantiated by whichever crate first names a concrete engine for it: that is the
//! assembling crate, which then compiles the whole emulator's operation set inside its own
//! single compilation unit.
//!
//! The cases are EVERY service crate this workspace ships, read off `services/` rather than
//! listed here, so a crate added later is a case without this file changing. Beside them
//! stands the mount call in `core/router/src/lib.rs` that all of those constructors are
//! reached through, so the census is about the real mount path rather than about a function
//! nothing calls.
//!
//! The half a census cannot show — that what the specialised constructor mounts still SERVES —
//! is asserted over the wire by each service crate's own suites, and for the mount path
//! itself by
//! `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/mounted_service_serves_its_own_requests.rs`.
//!
//! The census reads COMMITTED FILES and starts no router, so it needs none of the service
//! crates the router's own test target links; it lives here, in a test target that links one
//! crate, beside the other readings of this workspace's committed files
//! (`workspace_suite_declarations`, `workspace_lockfile_covers_every_member`).

use std::path::{Path, PathBuf};

/// What a service crate's mount entry point must be declared on: the engine every crate that
/// mounts it names, spelled concretely so the operation set behind it is compiled by the
/// crate that owns the operations.
const CONCRETE_MOUNT_IMPL: &str = "impl EmulatedService<::engine::InMemoryEngine> {";

/// ...and the constructor itself, in that block.
const CONCRETE_MOUNT_CONSTRUCTOR: &str =
    "pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {";

/// The engine-generic spelling of that constructor: the one a mounting crate would have to
/// instantiate itself.
const GENERIC_MOUNT_CONSTRUCTOR: &str = "pub fn new(engine: Arc<Eng>)";

/// How the assembled router mounts one service — the call every constructor above is reached
/// through.
const MOUNT_CALL: &str = "::EmulatedService::new(engine.clone())";

/// The crates this census does NOT hold, which therefore still have their operation set
/// compiled by whichever crate mounts them.
///
/// Each is among the smallest services this workspace ships — a handful of operations each —
/// so leaving them out costs the assembling crate almost nothing, and each is left out for a
/// reason that has nothing to do with this rule: its `src/service.rs` carries a standing
/// finding of the project's own security review, and editing the file would pull that finding
/// into the scope of a change that is about compilation and not about what the service
/// answers. They are named here rather than silently skipped, so adding a fourth needs an
/// edit to this list.
const NOT_HELD: [&str; 3] = [
    "service-com-amazonaws-backupgateway-backuponpremises-v20210101",
    "service-com-amazonaws-cloudfrontkeyvaluestore-cloudfrontkeyvaluestore",
    "service-com-amazonaws-codegurusecurity-awscodegurusecurity",
];

/// The workspace root: this crate sits at `services/smithy-model-embed/`.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("this crate sits at services/smithy-model-embed/")
        .to_path_buf()
}

/// Every service crate of this workspace, as `(crate name, its service.rs)`, sorted.
fn service_crates() -> Vec<(String, PathBuf)> {
    let mut held: Vec<(String, PathBuf)> = std::fs::read_dir(workspace_root().join("services"))
        .expect("services/ is readable")
        .map(|entry| entry.expect("an entry of services/").path())
        .filter(|path| path.join("src").join("service.rs").is_file())
        .map(|path| {
            let name = path
                .file_name()
                .expect("a crate directory has a name")
                .to_string_lossy()
                .into_owned();
            let service = path.join("src").join("service.rs");
            (name, service)
        })
        .collect();
    held.sort();
    assert!(
        held.len() > 100,
        "expected this workspace's service crates, got {} of them",
        held.len()
    );
    held
}

#[test]
fn every_service_crate_declares_its_mount_constructor_for_the_shared_engine() {
    let mut held = 0usize;
    for (name, service) in service_crates() {
        if NOT_HELD.contains(&name.as_str()) {
            continue;
        }
        held += 1;
        let source = std::fs::read_to_string(&service).expect("a service.rs is readable");
        assert!(
            source.contains(CONCRETE_MOUNT_IMPL),
            "case {name}: expected the mount entry point on {CONCRETE_MOUNT_IMPL:?}, so the \
             operation set behind it is compiled by this crate; {} declares no such block",
            service.display()
        );
        assert!(
            source.contains(CONCRETE_MOUNT_CONSTRUCTOR),
            "case {name}: expected {CONCRETE_MOUNT_CONSTRUCTOR:?} in {}, which is the \
             constructor the assembling crate calls",
            service.display()
        );
        assert!(
            !source.contains(GENERIC_MOUNT_CONSTRUCTOR),
            "case {name}: expected no engine-generic {GENERIC_MOUNT_CONSTRUCTOR:?} in {}: a \
             mount constructor left generic is instantiated by the crate that mounts it, which \
             compiles this service's whole operation set a second time",
            service.display()
        );
    }
    assert!(
        held > 100,
        "expected the census to hold this workspace's service crates, got {held} of them"
    );
}

#[test]
fn the_crates_this_census_does_not_hold_are_the_ones_it_names() {
    let shipped: Vec<String> = service_crates().into_iter().map(|(name, _)| name).collect();
    for name in NOT_HELD {
        assert!(
            shipped.iter().any(|shipped| shipped == name),
            "case {name}: a crate this census names as not held must be a crate this workspace \
             ships; it ships no such crate"
        );
    }
}

#[test]
fn the_assembled_router_mounts_every_service_through_that_constructor() {
    let assembled = workspace_root()
        .join("core")
        .join("router")
        .join("src")
        .join("lib.rs");
    let source = std::fs::read_to_string(&assembled).expect("the router's lib.rs is readable");

    let mounts: Vec<&str> = source
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("router.register_service("))
        .collect();
    assert!(
        mounts.len() > 100,
        "expected the assembled router to mount this workspace's services, got {} mount calls \
         in {}",
        mounts.len(),
        assembled.display()
    );
    for mount in &mounts {
        assert!(
            mount.contains(MOUNT_CALL),
            "case {mount:?}: expected the mount call to read {MOUNT_CALL:?}, which is the \
             constructor every service crate declares for the shared engine"
        );
    }
    assert_eq!(
        mounts.len(),
        service_crates().len(),
        "expected one mount call per service crate, got {} mount calls for {} crates",
        mounts.len(),
        service_crates().len()
    );
}
