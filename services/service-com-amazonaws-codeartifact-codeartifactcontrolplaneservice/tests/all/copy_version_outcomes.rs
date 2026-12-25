// SPDX-License-Identifier: CC0-1.0

//! What `CopyPackageVersions` DECIDES for each named version, and what it says about it,
//! over the wire.
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted here is the two answer maps a
//! CodeArtifact client reads and the state the destination is left in.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded
//! example:
//!
//! 1. A `versionRevision` identifies a package version's CONTENT, so what the destination
//!    already holds for a named version is decided by comparing revisions: a destination
//!    version at the SOURCE's revision holds exactly what the copy would write, so the copy
//!    rewrites nothing for it, and only a destination version at a DIFFERENT revision is the
//!    `ALREADY_EXISTS` conflict `allowOverwrite` exists to resolve. And `successfulVersions`
//!    is keyed by the versions THIS call moved: a named version the destination already held
//!    at the source's revision was not moved, so it is reported in neither map — unless the
//!    call moved no version at all, where it is reported as it stands, at its unchanged
//!    revision and status.
//! 2. A package's origin configuration is not consulted by a copy at all: its `publish` and
//!    `upstream` restrictions decide whether a version may be published directly into the
//!    package or ingested into it from an upstream source, and a copy between two
//!    repositories of one domain is neither — so a copy into a package that blocks both
//!    lands.
//! 3. Each `failedVersions` entry carries the sentence of ITS modelled
//!    `PackageVersionErrorCode`, whose only variable parts are the version the entry is
//!    keyed by and, for a revision mismatch, the two revision tokens: `Could not find
//!    version <v>`, `Version <v> already exists`, `Version <v> was skipped`, and `current
//!    revision: <held>, expected revision: <pinned>`. Nothing internal to the store — a
//!    repository's own id, the rendering of a stored coordinate — appears in one.
//!
//! (That the batch is applied whole or not at all is
//! `tests/all/batch_version_writes_are_whole.rs`; upstream resolution is
//! `tests/all/copy_from_upstream.rs`.)

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer};
use crate::package_version_publish::{binary_content, Publish};

/// The domain every case below lives in.
const DOMAIN: &str = "copy-outcomes";

/// The repository versions are published into and copied FROM.
const SOURCE: &str = "outcomes-source";

/// The repository versions are copied INTO.
const DESTINATION: &str = "outcomes-destination";

/// The namespace every coordinate here carries (a generic version's identity is
/// `<namespace>/<package>/<version>`).
const NAMESPACE: &str = "promotion";

/// The `PackageVersionStatus` a published version carries, and the one every copy of it
/// carries too.
const PUBLISHED: &str = "Published";

/// A router holding [`DOMAIN`] with both repositories.
async fn emulator_with_repositories() -> MultiServiceRouter {
    let router = emulator();
    let created = create_domain(&router, DOMAIN, None).await;
    assert_eq!(created.status, 200, "CreateDomain failed: {created:?}");
    for repository in [SOURCE, DESTINATION] {
        let created = create_repository(&router, DOMAIN, repository, None, &[]).await;
        assert_eq!(
            created.status, 200,
            "CreateRepository {repository:?} failed: {created:?}"
        );
    }
    router
}

/// The publish of one version of `package` into `repository`.
fn publication(repository: &str, package: &str, version: &str, content: Vec<u8>) -> Publish {
    Publish {
        domain: DOMAIN.to_string(),
        repository: repository.to_string(),
        ..Publish::new(package, version, "payload.bin", content).namespace(NAMESPACE)
    }
}

/// `PublishPackageVersion`, asserted to succeed, answering the revision it stored.
async fn given_published(router: &MultiServiceRouter, request: &Publish, case: &str) -> String {
    let answer = crate::package_version_publish::publish(router, request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: publishing {}/{} into {} must succeed, got {answer:?}",
        request.package, request.version, request.repository
    );
    answer.body["versionRevision"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no versionRevision in {answer:?}"))
        .to_string()
}

/// `CopyPackageVersions` from [`SOURCE`] into [`DESTINATION`] for `package`, with the
/// caller's own body — which is what names the versions.
async fn copy(router: &MultiServiceRouter, package: &str, body: Value) -> Answer {
    call(
        router,
        "POST",
        &format!(
            "/v1/package/versions/copy?domain={DOMAIN}&source-repository={SOURCE}\
             &destination-repository={DESTINATION}&format=generic&namespace={NAMESPACE}\
             &package={package}"
        ),
        Some(body),
    )
    .await
}

/// `DescribePackageVersion` of one version in `repository`.
async fn describe(
    router: &MultiServiceRouter,
    repository: &str,
    package: &str,
    version: &str,
) -> Answer {
    call(
        router,
        "GET",
        &format!(
            "/v1/package/version?domain={DOMAIN}&repository={repository}&format=generic\
             &namespace={NAMESPACE}&package={package}&version={version}"
        ),
        None,
    )
    .await
}

/// `PutPackageOriginConfiguration` on the package in `repository`.
async fn put_origin_configuration(
    router: &MultiServiceRouter,
    repository: &str,
    package: &str,
    publish: &str,
    upstream: &str,
) -> Answer {
    call(
        router,
        "POST",
        &format!(
            "/v1/package?domain={DOMAIN}&repository={repository}&format=generic\
             &namespace={NAMESPACE}&package={package}"
        ),
        Some(json!({ "restrictions": { "publish": publish, "upstream": upstream } })),
    )
    .await
}

/// The `successfulVersions` map as `(version, revision, status)` rows, sorted.
fn successful(answer: &Answer) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = answer
        .body
        .get("successfulVersions")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(version, info)| {
                    (
                        version.clone(),
                        info["revision"].as_str().unwrap_or_default().to_string(),
                        info["status"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort();
    rows
}

/// The `failedVersions` map as `(version, errorCode, errorMessage)` rows, sorted.
fn failed(answer: &Answer) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = answer
        .body
        .get("failedVersions")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(version, error)| {
                    (
                        version.clone(),
                        error["errorCode"].as_str().unwrap_or_default().to_string(),
                        error["errorMessage"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort();
    rows
}

// ---------------------------------------------------------------------------
// RULE 1: the destination's REVISION decides, not the mere presence of a name.
// ---------------------------------------------------------------------------

/// One row of rule 1: how the destination came to hold the version, and whether the copy
/// that follows allows overwriting.
#[derive(Debug)]
struct Identical {
    case: &'static str,
    package: &'static str,
    version: &'static str,
    /// The asset bytes the version carries — the thing a revision is derived from.
    content: Vec<u8>,
    /// Whether the destination's copy of the version was made BY a copy (so the whole
    /// record came from the source) or by an identical direct publish into the destination.
    seeded_by_copy: bool,
    allow_overwrite: bool,
}

#[tokio::test]
async fn a_destination_version_at_the_source_revision_succeeds_unchanged() {
    // Rows differ along what the rule generalises over: the version string's shape, the
    // asset size the revision is derived from, how the destination came to hold the
    // version, and whether the repeat allows overwriting.
    let rows = vec![
        Identical {
            case: "a version the destination holds from an earlier copy",
            package: "report-kit",
            version: "3.0.0",
            content: binary_content(64, 5),
            seeded_by_copy: true,
            allow_overwrite: false,
        },
        Identical {
            case: "a pre-release version, published into both repositories",
            package: "report-kit",
            version: "4.1.0-rc.2",
            content: binary_content(129, 17),
            seeded_by_copy: false,
            allow_overwrite: false,
        },
        Identical {
            case: "a single-byte asset, with allowOverwrite set",
            package: "tiny-kit",
            version: "0.0.1",
            content: vec![0x5a],
            seeded_by_copy: true,
            allow_overwrite: true,
        },
        Identical {
            case: "a date-shaped version, published into both repositories",
            package: "tiny-kit",
            version: "20240101",
            content: binary_content(4096, 3),
            seeded_by_copy: false,
            allow_overwrite: false,
        },
    ];

    let router = emulator_with_repositories().await;
    for row in &rows {
        let case = row.case;
        let source = publication(SOURCE, row.package, row.version, row.content.clone());
        let revision = given_published(&router, &source, case).await;

        // The destination comes to hold the SAME content, either by the copy itself or by a
        // publish of the identical bytes.
        if row.seeded_by_copy {
            let seeded = copy(&router, row.package, json!({ "versions": [row.version] })).await;
            assert_eq!(
                successful(&seeded),
                vec![(
                    row.version.to_string(),
                    revision.clone(),
                    PUBLISHED.to_string()
                )],
                "case {case:?}: the first copy must land, got {seeded:?}"
            );
        } else {
            let seeded = publication(DESTINATION, row.package, row.version, row.content.clone());
            let seeded_revision = given_published(&router, &seeded, case).await;
            assert_eq!(
                seeded_revision, revision,
                "case {case:?}: identical content must carry the identical revision"
            );
        }

        let before = describe(&router, DESTINATION, row.package, row.version).await;
        let mut body = json!({ "versions": [row.version] });
        if row.allow_overwrite {
            body["allowOverwrite"] = json!(true);
        }
        let answer = copy(&router, row.package, body).await;
        assert_eq!(
            (answer.status, answer.code()),
            (200, String::new()),
            "case {case:?}: a per-version answer is a 200, got {answer:?}"
        );
        assert_eq!(
            failed(&answer),
            Vec::new(),
            "case {case:?}: identical content is no conflict, got {answer:?}"
        );
        assert_eq!(
            successful(&answer),
            vec![(
                row.version.to_string(),
                revision.clone(),
                PUBLISHED.to_string()
            )],
            "case {case:?}: expected the version at its unchanged revision, got {answer:?}"
        );
        let after = describe(&router, DESTINATION, row.package, row.version).await;
        assert_eq!(
            after.body["packageVersion"], before.body["packageVersion"],
            "case {case:?}: the destination's record must be left exactly as it was, got \
             {after:?}"
        );
    }
}

/// One row of rule 1's reporting half: which of the named versions the destination already holds at the
/// source's revision, and which ones only the source holds.
#[derive(Debug)]
struct Mixed {
    case: &'static str,
    package: &'static str,
    /// The versions the destination already holds, byte-identical to the source's records
    /// — the ones this copy has nothing to write for.
    already_held: &'static [&'static str],
    /// The versions only the source holds — the ones this copy moves.
    newly_copied: &'static [&'static str],
    /// How the destination came to hold `already_held`: by an earlier copy (so the whole
    /// record came from the source) or by an identical direct publish into it.
    seeded_by_copy: bool,
}

/// RULE 1, its reporting half: `successfulVersions` names the versions the call MOVED, so an already-held
/// identical version is absent from both maps whenever the call moved something else, and
/// is reported at its unchanged revision only when the call moved nothing at all.
#[tokio::test]
async fn only_the_versions_the_copy_moved_are_reported_successful() {
    // Rows differ along what the rule generalises over: how many versions the destination
    // already holds, how many the copy moves, where each sits in the request's version
    // list, the shape of the version strings, and how the destination came to hold its
    // copies.
    let rows = vec![
        Mixed {
            case: "one already-held version beside one new one",
            package: "report-kit",
            already_held: &["3.0.0"],
            newly_copied: &["3.1.0"],
            seeded_by_copy: true,
        },
        Mixed {
            case: "two already-held versions beside one new one, held by direct publish",
            package: "ledger-cli",
            already_held: &["1.0.0", "1.2.0"],
            newly_copied: &["2.0.0"],
            seeded_by_copy: false,
        },
        Mixed {
            case: "one already-held version beside two new ones of other version shapes",
            package: "audit-tools",
            already_held: &["20240101"],
            newly_copied: &["20240102", "9.0.0-rc.3"],
            seeded_by_copy: true,
        },
        Mixed {
            case: "nothing to move: every named version is already held",
            package: "frozen-kit",
            already_held: &["4.0.0", "4.0.1"],
            newly_copied: &[],
            seeded_by_copy: true,
        },
        Mixed {
            case: "nothing already held: every named version is moved",
            package: "fresh-kit",
            already_held: &[],
            newly_copied: &["0.1.0", "0.2.0"],
            seeded_by_copy: false,
        },
    ];

    let router = emulator_with_repositories().await;
    for row in &rows {
        let case = row.case;
        // Every named version is published into the source with its own content, so each
        // one carries its own revision.
        let mut published: Vec<(&str, Vec<u8>, String)> = Vec::new();
        for (index, version) in row
            .already_held
            .iter()
            .chain(row.newly_copied.iter())
            .enumerate()
        {
            let content = binary_content(33 + index * 7, index as u8 + 1);
            let request = publication(SOURCE, row.package, version, content.clone());
            let revision = given_published(&router, &request, case).await;
            published.push((version, content, revision));
        }

        // The destination comes to hold the already-held rows at exactly those revisions,
        // either by an earlier copy of them or by a publish of the identical bytes.
        if row.seeded_by_copy && !row.already_held.is_empty() {
            let seeded = copy(
                &router,
                row.package,
                json!({ "versions": row.already_held }),
            )
            .await;
            let mut expected: Vec<(String, String, String)> = published
                .iter()
                .filter(|(version, _, _)| row.already_held.contains(version))
                .map(|(version, _, revision)| {
                    ((*version).to_string(), revision.clone(), PUBLISHED.to_string())
                })
                .collect();
            expected.sort();
            assert_eq!(
                successful(&seeded),
                expected,
                "case {case:?}: the seeding copy must land every version it names, got \
                 {seeded:?}"
            );
        } else {
            for (version, content, revision) in &published {
                if !row.already_held.contains(version) {
                    continue;
                }
                let request = publication(DESTINATION, row.package, version, content.clone());
                let seeded_revision = given_published(&router, &request, case).await;
                assert_eq!(
                    &seeded_revision, revision,
                    "case {case:?}: identical content must carry the identical revision"
                );
            }
        }

        // The records the destination already holds, to compare against after the copy.
        let mut before: Vec<(&str, Value)> = Vec::new();
        for version in row.already_held {
            let described = describe(&router, DESTINATION, row.package, version).await;
            before.push((version, described.body["packageVersion"].clone()));
        }

        // The call under test: every named version at once, the already-held ones among
        // the new ones.
        let named: Vec<&str> = row
            .already_held
            .iter()
            .chain(row.newly_copied.iter())
            .copied()
            .collect();
        let answer = copy(&router, row.package, json!({ "versions": named })).await;
        assert_eq!(
            (answer.status, answer.code()),
            (200, String::new()),
            "case {case:?}: a per-version answer is a 200, got {answer:?}"
        );
        assert_eq!(
            failed(&answer),
            Vec::new(),
            "case {case:?}: an already-held identical version is no failure, got {answer:?}"
        );
        // The versions the answer reports: the ones this call moved, or — when it moved
        // nothing — the already-held ones at their unchanged revisions.
        let reported: &[&str] = if row.newly_copied.is_empty() {
            row.already_held
        } else {
            row.newly_copied
        };
        let mut expected: Vec<(String, String, String)> = published
            .iter()
            .filter(|(version, _, _)| reported.contains(version))
            .map(|(version, _, revision)| {
                ((*version).to_string(), revision.clone(), PUBLISHED.to_string())
            })
            .collect();
        expected.sort();
        assert_eq!(
            successful(&answer),
            expected,
            "case {case:?}: expected {expected:?} reported, got {answer:?}"
        );

        // Whatever the answer said, the destination keeps exactly one copy of each
        // already-held version, at the revision it already stood at.
        for (version, record) in &before {
            let after = describe(&router, DESTINATION, row.package, version).await;
            assert_eq!(
                &after.body["packageVersion"], record,
                "case {case:?}: version {version:?} must be left exactly as it was, got \
                 {after:?}"
            );
        }
        // And every version the copy moved is readable back from the destination at the
        // source's revision.
        for (version, _, revision) in &published {
            if !row.newly_copied.contains(version) {
                continue;
            }
            let described = describe(&router, DESTINATION, row.package, version).await;
            assert_eq!(
                (
                    described.status,
                    described.body["packageVersion"]["revision"].as_str()
                ),
                (200, Some(revision.as_str())),
                "case {case:?}: the destination must hold {version:?} at the source's \
                 revision, got {described:?}"
            );
        }
    }
}

/// One row of rule 1's other half: the two records the two repositories hold for one
/// version, which the copy has to compare by revision rather than by name.
#[derive(Debug)]
struct Divergent {
    case: &'static str,
    version: &'static str,
    /// The asset bytes the SOURCE's record carries.
    source_content: Vec<u8>,
    /// The asset bytes the DESTINATION's record carries...
    destination_content: Vec<u8>,
    /// ...under this asset name, which is part of a version's content too.
    destination_asset: &'static str,
}

/// RULE 1, the other half: a destination version at ANOTHER revision is the conflict, and
/// `allowOverwrite` is what replaces it with the source's record.
#[tokio::test]
async fn a_destination_version_at_another_revision_is_the_conflict() {
    // Rows differ along the version string and along how far the two contents diverge —
    // other bytes of the same length, a longer asset, and a different asset name (which is
    // part of a version's content too).
    let rows = vec![
        Divergent {
            case: "other bytes of the same length",
            version: "5.0.0",
            source_content: binary_content(64, 1),
            destination_content: binary_content(64, 2),
            destination_asset: "payload.bin",
        },
        Divergent {
            case: "a longer asset",
            version: "5.1.0-beta.1",
            source_content: binary_content(32, 7),
            destination_content: binary_content(512, 7),
            destination_asset: "payload.bin",
        },
        Divergent {
            case: "the same bytes under another asset name",
            version: "6.0.0",
            source_content: binary_content(48, 9),
            destination_content: binary_content(48, 9),
            destination_asset: "other-payload.bin",
        },
    ];

    let router = emulator_with_repositories().await;
    let package = "lint-rules";
    for row in &rows {
        let Divergent {
            case,
            version,
            source_content,
            destination_content,
            destination_asset,
        } = row;
        let source = publication(SOURCE, package, version, source_content.clone());
        let source_revision = given_published(&router, &source, case).await;
        let held = Publish {
            asset_name: (*destination_asset).to_string(),
            ..publication(DESTINATION, package, version, destination_content.clone())
        };
        let held_revision = given_published(&router, &held, case).await;
        assert_ne!(
            held_revision, source_revision,
            "case {case:?}: the two records must differ in content"
        );

        let before = describe(&router, DESTINATION, package, version).await;
        let refused = copy(&router, package, json!({ "versions": [version] })).await;
        assert_eq!(
            failed(&refused),
            vec![(
                version.to_string(),
                "ALREADY_EXISTS".to_string(),
                format!("Version {version} already exists"),
            )],
            "case {case:?}: expected the ALREADY_EXISTS entry, got {refused:?}"
        );
        assert_eq!(
            successful(&refused),
            Vec::new(),
            "case {case:?}: a refused copy reports no success, got {refused:?}"
        );
        let after = describe(&router, DESTINATION, package, version).await;
        assert_eq!(
            after.body["packageVersion"], before.body["packageVersion"],
            "case {case:?}: a refused copy must change nothing, got {after:?}"
        );

        let overwritten = copy(
            &router,
            package,
            json!({ "versions": [version], "allowOverwrite": true }),
        )
        .await;
        assert_eq!(
            successful(&overwritten),
            vec![(
                version.to_string(),
                source_revision.clone(),
                PUBLISHED.to_string()
            )],
            "case {case:?}: allowOverwrite must write the source's record, got {overwritten:?}"
        );
        let replaced = describe(&router, DESTINATION, package, version).await;
        assert_eq!(
            replaced.body["packageVersion"]["revision"].as_str(),
            Some(source_revision.as_str()),
            "case {case:?}: the destination must now hold the source's content, got {replaced:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 2: origin controls cover publishing and upstream ingestion, not copies.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn origin_controls_never_refuse_a_copy() {
    // Every combination of the two `AllowPublish`/`AllowUpstream` values on the destination
    // package, including the one that blocks both — the configuration that makes a
    // repository promotion-only.
    let rows = [
        ("both allowed", "ALLOW", "ALLOW", "1.0.0"),
        ("publishing blocked", "BLOCK", "ALLOW", "2.0.0"),
        ("upstream ingestion blocked", "ALLOW", "BLOCK", "3.0.0"),
        ("both blocked", "BLOCK", "BLOCK", "4.0.0"),
    ];

    let router = emulator_with_repositories().await;
    let package = "locked-cli";
    for (case, publish_mode, upstream_mode, version) in rows {
        let source = publication(SOURCE, package, version, binary_content(80, 13));
        let revision = given_published(&router, &source, case).await;
        let configured =
            put_origin_configuration(&router, DESTINATION, package, publish_mode, upstream_mode)
                .await;
        assert_eq!(
            configured.status, 200,
            "case {case:?}: PutPackageOriginConfiguration must succeed, got {configured:?}"
        );

        let answer = copy(&router, package, json!({ "versions": [version] })).await;
        assert_eq!(
            failed(&answer),
            Vec::new(),
            "case {case:?}: origin controls must not refuse a copy, got {answer:?}"
        );
        assert_eq!(
            successful(&answer),
            vec![(version.to_string(), revision, PUBLISHED.to_string())],
            "case {case:?}: the copy must land, got {answer:?}"
        );
        let described = describe(&router, DESTINATION, package, version).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: the destination must hold the copied version, got {described:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 3: the sentence each per-version entry carries.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn each_failed_entry_states_the_sentence_of_its_code() {
    // Rows differ along the version strings the sentences are built from, and along which
    // of the two version selectors names them.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("plain versions", "2.4.0", "2.5.0"),
        ("a pre-release and a build-tagged version", "7.0.0-rc.1", "7.0.0+build.9"),
        ("date-shaped versions", "20240101", "20240102"),
    ];

    let router = emulator_with_repositories().await;
    for (case, held, absent) in rows {
        let package = format!("sentences-{held}");
        let source = publication(SOURCE, &package, held, binary_content(72, 23));
        let held_revision = given_published(&router, &source, case).await;

        // NOT_FOUND for the version no repository the copy searched holds, SKIPPED for the
        // sibling the stopped call did not write.
        let answer = copy(&router, &package, json!({ "versions": [held, absent] })).await;
        assert_eq!(
            failed(&answer),
            {
                let mut expected = vec![
                    (
                        absent.to_string(),
                        "NOT_FOUND".to_string(),
                        format!("Could not find version {absent}"),
                    ),
                    (
                        held.to_string(),
                        "SKIPPED".to_string(),
                        format!("Version {held} was skipped"),
                    ),
                ];
                expected.sort();
                expected
            },
            "case {case:?}: expected the per-code sentences, got {answer:?}"
        );
        for (_, _, message) in failed(&answer) {
            assert!(
                !message.contains("repoId") && !message.contains("Entity"),
                "case {case:?}: a per-version sentence must not carry stored-entity detail, \
                 got {message:?}"
            );
        }

        // MISMATCHED_REVISION reports the revision the version IS at and the one the request
        // pinned, each in its own labelled slot.
        let pinned = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        let answer = copy(
            &router,
            &package,
            json!({ "versionRevisions": { held: pinned } }),
        )
        .await;
        assert_eq!(
            failed(&answer),
            vec![(
                held.to_string(),
                "MISMATCHED_REVISION".to_string(),
                format!("current revision: {held_revision}, expected revision: {pinned}"),
            )],
            "case {case:?}: expected the two labelled revision slots, got {answer:?}"
        );
    }
}

/// One row of the other half of rule 3: which of the named versions the destination already
/// holds at other content, and where the request names it.
#[derive(Debug)]
struct Blocked {
    case: &'static str,
    package: &'static str,
    /// The versions the request names, in order; every one of them is published into the
    /// source repository.
    versions: &'static [&'static str],
    /// The one of [`Blocked::versions`] the destination already holds, at other content.
    conflict: &'static str,
}

/// RULE 3 for the pair a blocked copy reports: the version the destination already holds
/// states the `ALREADY_EXISTS` sentence and every sibling the stopped call did not write
/// states the `SKIPPED` one — each naming only the version the REQUEST asked for.
#[tokio::test]
async fn a_blocked_copy_states_the_already_exists_and_skipped_sentences() {
    // Rows differ along what the rule generalises over: where the conflicting version sits
    // in the request's list, how many siblings the stop skips, and the shape of the version
    // strings the sentences are built from.
    let rows = vec![
        Blocked {
            case: "the conflict named first",
            package: "blocked-first",
            versions: &["5.0.0", "5.1.0"],
            conflict: "5.0.0",
        },
        Blocked {
            case: "the conflict named last, after a pre-release sibling",
            package: "blocked-last",
            versions: &["9.0.0-rc.2", "9.0.0"],
            conflict: "9.0.0",
        },
        Blocked {
            case: "two siblings around a pre-release conflict",
            package: "blocked-middle",
            versions: &["1.0.0", "2.0.0-alpha.1", "3.0.0"],
            conflict: "2.0.0-alpha.1",
        },
    ];

    let router = emulator_with_repositories().await;
    for row in &rows {
        let Blocked {
            case,
            package,
            versions,
            conflict,
        } = row;

        for (index, version) in versions.iter().enumerate() {
            let seed = u8::try_from(index).unwrap_or(0);
            let source = publication(SOURCE, package, version, binary_content(64, seed));
            given_published(&router, &source, case).await;
        }
        // Other content under the same name: that is the ALREADY_EXISTS conflict, and it is
        // the only version the destination holds when the copy runs.
        let destination = publication(DESTINATION, package, conflict, binary_content(96, 200));
        given_published(&router, &destination, case).await;

        let answer = copy(&router, package, json!({ "versions": versions })).await;
        let mut expected: Vec<(String, String, String)> = versions
            .iter()
            .map(|version| {
                if version == conflict {
                    (
                        (*version).to_string(),
                        "ALREADY_EXISTS".to_string(),
                        format!("Version {version} already exists"),
                    )
                } else {
                    (
                        (*version).to_string(),
                        "SKIPPED".to_string(),
                        format!("Version {version} was skipped"),
                    )
                }
            })
            .collect();
        expected.sort();
        assert_eq!(
            failed(&answer),
            expected,
            "case {case:?}: expected the per-code sentences, got {answer:?}"
        );
        assert_eq!(
            successful(&answer),
            Vec::new(),
            "case {case:?}: a stopped copy reports no success, got {answer:?}"
        );

        // A sentence names the version the request asked for and nothing the store keeps for
        // itself: no repository id, no rendering of a stored coordinate, no repository or
        // package name.
        for (version, _, message) in failed(&answer) {
            for internal in ["repoId", "Entity", "packageCoordinate", *package, DESTINATION] {
                assert!(
                    !message.contains(internal),
                    "case {case:?}: the {version} sentence must not carry {internal:?}, \
                     got {message:?}"
                );
            }
        }

        // And the stop really wrote nothing: the destination still holds only the version it
        // already had.
        for version in versions.iter().filter(|version| *version != conflict) {
            let described = describe(&router, DESTINATION, package, version).await;
            assert_eq!(
                described.status, 404,
                "case {case:?}: {version} must not have been written, got {described:?}"
            );
        }
    }
}
