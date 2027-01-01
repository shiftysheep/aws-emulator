// SPDX-License-Identifier: CC0-1.0

//! The releases the document control plane's published catalogs NAME, held against the
//! engine-version catalog this front door publishes for that engine.
//!
//! The rule under test: the catalogs this door publishes for one engine are statements about
//! ONE engine, so every release one of them names is a release the engine-version report
//! publishes a record of. Two catalogs name releases of the document engine beside that
//! report:
//!
//! * a published cluster parameter names the earliest release it can apply at
//!   (`Parameter$MinimumEngineVersion`, "the earliest engine version to which the parameter can
//!   apply"), which is a release the engine runs;
//! * an engine-version record names the releases that version can be upgraded to
//!   (`DBEngineVersion$ValidUpgradeTarget`), each of which is a release a cluster can be moved
//!   onto and so one the report itself publishes.
//!
//! A release one of them names and the report does not publish is a hole a client falls into:
//! it reads a parameter that applies from a version it cannot create, or an upgrade path onto a
//! version the catalog does not offer. The rule is asserted over EVERY family of the engine and
//! EVERY release it publishes rather than over the one a recording happened to ask for.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the production router
//! uses (`crate::db_instances::emulator`), so a catalog that only lines up inside the process
//! cannot pass.

use std::collections::BTreeMap;
use std::sync::Arc;

use service_com_amazonaws_rds_amazonrdsv19::state::DOCDB_PARAMETER_GROUP_FAMILIES;
use service_com_amazonaws_rds_amazonrdsv19::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_engine_versions::{versions, Version};
use crate::db_instances::{
    call, emulator, expect_ok, member_names, subtrees, text, texts, REGION,
};
use crate::engine_default_parameters::reported;

/// The engine whose two control planes share this front door's catalogs.
const ENGINE: &str = "docdb";

/// The elements EVERY engine-version record of this engine carries, whichever view of the one
/// door answers the request, in sorted order.
///
/// Source: the members the document control plane's own report declares
/// (`smithy_query(query="shape", shape="DBEngineVersion")` against
/// `services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model`) less the ONE of them the
/// door renders for no release of this engine — the engine-wide description, a release of this
/// engine being described by its version description alone — and the elements the one door
/// renders on every engine-version record beside the modelled ones: the line the release
/// belongs to, the release within that line, whether the door still offers it, and the
/// per-version capability set. The Serverless v2 limits ARE rendered: the capacity window a
/// serverless cluster of this engine scales in is the engine's own, published on every release
/// it carries.
///
/// It is the record ONE door publishes, so it is the same set from both views: the Amazon RDS
/// view, which an SDK document client reaches because it signs `rds`, adds no member of its own
/// model to it (`describe_db_engine_versions::record_is_the_document_control_planes`).
const PUBLISHED_RECORD_ELEMENTS: [&str; 23] = [
    "DBEngineVersionDescription",
    "DBParameterGroupFamily",
    "Engine",
    "EngineVersion",
    "ExportableLogTypes",
    "MajorEngineVersion",
    "MinorEngineVersion",
    "ServerlessV2FeaturesSupport",
    "Status",
    "SupportedCACertificateIdentifiers",
    "SupportsBabelfish",
    "SupportsCertificateRotationWithoutRestart",
    "SupportsCluster",
    "SupportsDataGroups",
    "SupportsGlobalDatabases",
    "SupportsIntegrations",
    "SupportsLimitlessDatabase",
    "SupportsLocalWriteForwarding",
    "SupportsLogExportsToCloudwatchLogs",
    "SupportsParallelQuery",
    "SupportsRDSProxy",
    "SupportsReadReplica",
    "ValidUpgradeTarget",
];

/// The elements EVERY upgrade target of such a record carries, in sorted order: the five its
/// own `UpgradeTarget` declares (`smithy_query(query="shape", shape="UpgradeTarget")` against
/// the same model) and the four the door renders on a target — the target's own line and
/// release within it, and the two upgrade capabilities of reaching it.
const PUBLISHED_TARGET_ELEMENTS: [&str; 9] = [
    "AutoUpgrade",
    "Description",
    "Engine",
    "EngineVersion",
    "IsMajorVersionUpgrade",
    "MajorEngineVersion",
    "MinorEngineVersion",
    "SupportsDataGroups",
    "SupportsSnapshotUpgrade",
];

/// What one engine-version record publishes, by element: the record's own elements with their
/// reported text, and its upgrade targets as the releases they name.
///
/// Read off the ANSWER rather than off a projection, so an element a view adds of its own shows
/// up here; the targets are reduced to the releases they name because each target's own
/// elements are asserted on its own.
fn published_elements(record: &Version) -> BTreeMap<String, Vec<String>> {
    member_names(&record.xml)
        .into_iter()
        .map(|name| {
            let values = match name.as_str() {
                "ValidUpgradeTarget" => subtrees(&record.xml, "UpgradeTarget")
                    .iter()
                    .map(|target| text(target, "EngineVersion"))
                    .collect(),
                _ => texts(&record.scalars, &name),
            };
            (name, values)
        })
        .collect()
}

/// The element names of `carried`, sorted, so a set is compared as a set.
fn sorted_names<T>(carried: &BTreeMap<String, T>) -> Vec<String> {
    carried.keys().cloned().collect()
}

/// [`PUBLISHED_RECORD_ELEMENTS`] and [`PUBLISHED_TARGET_ELEMENTS`] as owned, sorted names.
fn published(names: &[&str]) -> Vec<String> {
    let mut sorted: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    sorted
}

#[tokio::test]
async fn both_views_publish_one_record_per_release_of_this_engine() {
    let router = both_views();
    let own = expect_ok(
        "the view an SDK document client reaches",
        call(&router, "DescribeDBEngineVersions", &[("Engine", ENGINE)]).await,
    );
    let document = document_view_report(&router).await;

    let expected_record = published(&PUBLISHED_RECORD_ELEMENTS);
    let expected_target = published(&PUBLISHED_TARGET_ELEMENTS);

    // The record each view publishes for each release, by release, so the two views are
    // compared release for release and not merely report for report.
    let mut by_view: Vec<BTreeMap<String, BTreeMap<String, Vec<String>>>> = Vec::new();
    let mut targets_seen = 0_usize;
    for (view, body) in [
        ("the view an SDK document client reaches", &own),
        ("the document control plane's own view", &document),
    ] {
        let mut records: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        let reported = versions(body);
        assert_eq!(
            reported.len(),
            PUBLISHED.len(),
            "case {view:?}: expected one record per published release, got {body}"
        );
        for record in &reported {
            let case = format!("{view} / {}", record.engine_version);
            let carried = published_elements(record);
            assert_eq!(
                sorted_names(&carried),
                expected_record,
                "case {case:?}: expected the elements this door publishes on a record of this \
                 engine, got {}",
                record.xml
            );
            for target in subtrees(&record.xml, "UpgradeTarget") {
                targets_seen += 1;
                let reached = text(&target, "EngineVersion");
                let mut names = member_names(&target);
                names.sort();
                assert_eq!(
                    names,
                    expected_target,
                    "case {case:?} -> {reached}: expected the elements this door publishes on an \
                     upgrade target of this engine, got {target}"
                );
            }
            records.insert(record.engine_version.clone(), carried);
        }
        by_view.push(records);
    }
    assert!(
        targets_seen > 0,
        "case \"the engine's upgrade paths\": this engine publishes an in-place upgrade path, so \
         the rule over a target cannot be vacuous"
    );

    // ONE record per release: what the two views publish for a release is the same record,
    // element for element and value for value.
    let (first, second) = (&by_view[0], &by_view[1]);
    for (release, record) in first {
        let other = second.get(release).unwrap_or_else(|| {
            panic!("case {release:?}: both views publish a record of every release of this engine")
        });
        assert_eq!(
            record, other,
            "case {release:?}: the one door publishes ONE record of a release, so both of its \
             views must answer the same elements with the same values"
        );
    }
}

/// The releases this front door publishes for [`ENGINE`], OLDEST FIRST, as `(release, the line
/// it belongs to, the release within that line, its parameter-group family, the releases it can
/// be upgraded to in place)`.
///
/// Stated here INDEPENDENTLY of the catalog the handlers answer from
/// (`service_common::docdb_engine_catalog`), so a catalog that drifts from the published one
/// fails here: every release the recorded engine-version report of this engine carries, each
/// with the line and family that report states for it, and the upgrade path the report publishes
/// on its record — every later release of its own line, and every release of a later major line
/// this engine upgrades in place to (5.0 and up), so a 3.6 record's targets skip the 4.0 ones.
const PUBLISHED: [(&str, &str, &str, &str, &[&str]); 9] = [
    (
        "3.6.0",
        "3.6",
        "0",
        "docdb3.6",
        &["5.0.0", "5.0.1", "5.0.2", "8.0.0", "8.0.1"],
    ),
    (
        "4.0.0",
        "4.0",
        "0",
        "docdb4.0",
        &["4.0.1", "4.0.2", "5.0.0", "5.0.1", "5.0.2", "8.0.0", "8.0.1"],
    ),
    (
        "4.0.1",
        "4.0",
        "1",
        "docdb4.0",
        &["4.0.2", "5.0.0", "5.0.1", "5.0.2", "8.0.0", "8.0.1"],
    ),
    (
        "4.0.2",
        "4.0",
        "2",
        "docdb4.0",
        &["5.0.0", "5.0.1", "5.0.2", "8.0.0", "8.0.1"],
    ),
    (
        "5.0.0",
        "5.0",
        "0",
        "docdb5.0",
        &["5.0.1", "5.0.2", "8.0.0", "8.0.1"],
    ),
    ("5.0.1", "5.0", "1", "docdb5.0", &["5.0.2", "8.0.0", "8.0.1"]),
    ("5.0.2", "5.0", "2", "docdb5.0", &["8.0.0", "8.0.1"]),
    ("8.0.0", "8.0", "0", "docdb8.0", &["8.0.1"]),
    ("8.0.1", "8.0", "1", "docdb8.0", &[]),
];

/// Both views of the one front door on ONE engine: this service, and the document control
/// plane's own view of the same door, which an `rds`-keyed request does not reach.
fn both_views() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not the subject of these tests; the credential scope is what routes a
    // request, as in every other suite of this target.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_docdb_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// `DescribeDBEngineVersions` as the DOCUMENT control plane's own view answers it: the same
/// awsQuery call under the routing key that names THAT view, which is the only way to reach it.
async fn document_view_report(router: &MultiServiceRouter) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("https://docdb.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/docdb/aws4_request, \
                 SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(
            "Action=DescribeDBEngineVersions&Version=2014-10-31".to_string(),
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case \"the document view's own report\": expected HTTP 200 from the view that answers a \
         docdb-keyed request"
    );
    String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body")
}

/// Every engine-version record this door publishes for [`ENGINE`], in reported order.
async fn published_releases(router: &MultiServiceRouter) -> Vec<Version> {
    let body = expect_ok(
        "the engine's published versions",
        call(router, "DescribeDBEngineVersions", &[("Engine", ENGINE)]).await,
    );
    let published = versions(&body);
    assert!(
        published.len() > 1,
        "case \"the engine's published versions\": the rule generalises over the release, so \
         the catalog has to publish more than one, got {body}"
    );
    published
}

/// The `(parameter, the earliest release it applies at)` pairs the cluster-level engine-default
/// report of `family` publishes.
async fn minimum_releases(
    router: &MultiServiceRouter,
    family: &str,
) -> Vec<(String, Option<String>)> {
    let case = format!("the cluster defaults of {family}");
    let body = expect_ok(
        &case,
        call(
            router,
            "DescribeEngineDefaultClusterParameters",
            &[("DBParameterGroupFamily", family)],
        )
        .await,
    );
    let rows = reported(&body);
    assert!(
        !rows.is_empty(),
        "case {case:?}: a family of this engine publishes cluster parameters, got {body}"
    );
    rows.into_iter()
        .map(|row| (row.name, row.minimum_engine_version))
        .collect()
}

#[tokio::test]
async fn every_release_a_published_parameter_applies_from_is_a_published_release() {
    let router = emulator();
    let published: Vec<String> = published_releases(&router)
        .await
        .into_iter()
        .map(|version| version.engine_version)
        .collect();

    for family in DOCDB_PARAMETER_GROUP_FAMILIES {
        for (parameter, minimum) in minimum_releases(&router, family).await {
            let case = format!("{family}, {parameter}");
            let Some(minimum) = minimum else {
                // An entry the catalog names no introducing release for applies from before
                // any release this door publishes, which names no release at all.
                continue;
            };
            assert!(
                published.contains(&minimum),
                "case {case:?}: expected the release this parameter applies from ({minimum}) to \
                 be one the engine-version report publishes, got {published:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_upgrade_target_of_a_published_release_is_itself_published() {
    let router = emulator();
    let published = published_releases(&router).await;
    let releases: Vec<String> = published
        .iter()
        .map(|version| version.engine_version.clone())
        .collect();

    let mut targeted = 0_usize;
    for version in &published {
        for target in subtrees(&version.xml, "UpgradeTarget") {
            let target_version = text(&target, "EngineVersion");
            let case = format!("{} -> {target_version}", version.engine_version);
            assert!(
                releases.contains(&target_version),
                "case {case:?}: expected the upgrade target to be a release this report \
                 publishes, got {releases:?}"
            );
            assert_eq!(
                text(&target, "Engine"),
                ENGINE,
                "case {case:?}: an upgrade target of this engine is a release of the same \
                 engine, got {target}"
            );
            targeted += 1;
        }
    }
    assert!(
        targeted > 0,
        "case \"the engine's upgrade paths\": this engine publishes an in-place upgrade path, \
         so some record has to name a target, got {releases:?}"
    );
}

#[tokio::test]
async fn every_published_release_names_a_family_whose_cluster_defaults_this_door_serves() {
    let router = emulator();
    let served: Vec<&str> = DOCDB_PARAMETER_GROUP_FAMILIES.to_vec();

    for version in published_releases(&router).await {
        let case = format!("{} / {}", version.engine_version, version.parameter_group_family);
        assert!(
            served.contains(&version.parameter_group_family.as_str()),
            "case {case:?}: expected the release's parameter-group family to be one this door \
             publishes cluster defaults for, got {served:?}"
        );
        // And the family's own report is served for it, carrying the family back.
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeEngineDefaultClusterParameters",
                &[("DBParameterGroupFamily", &version.parameter_group_family)],
            )
            .await,
        );
        assert_eq!(
            text(&body, "DBParameterGroupFamily"),
            version.parameter_group_family,
            "case {case:?}: the report echoes the family it answered for, got {body}"
        );
        assert!(
            !texts(&body, "ParameterName").is_empty(),
            "case {case:?}: the family publishes cluster parameters, got {body}"
        );
    }
}

#[tokio::test]
async fn both_views_of_the_door_publish_the_releases_this_engine_names() {
    let router = both_views();
    // The report each view answers: this service's under the shared `rds` key an SDK document
    // client signs, and the document control plane's own under the key that names it. The
    // catalog a view answers is not that view's to invent, so both are held to the one table.
    let own = expect_ok(
        "the view an SDK document client reaches",
        call(&router, "DescribeDBEngineVersions", &[("Engine", ENGINE)]).await,
    );
    let document = document_view_report(&router).await;

    for (view, body) in [
        ("the view an SDK document client reaches", &own),
        ("the document control plane's own view", &document),
    ] {
        let reported = versions(body);
        assert_eq!(
            reported
                .iter()
                .map(|version| version.engine_version.clone())
                .collect::<Vec<String>>(),
            PUBLISHED
                .iter()
                .map(|(release, ..)| (*release).to_string())
                .collect::<Vec<String>>(),
            "case {view:?}: expected the releases this engine publishes, oldest first, got {body}"
        );
        for (record, (release, major, minor, family, targets)) in reported.iter().zip(PUBLISHED) {
            let case = format!("{view} / {release}");
            assert_eq!(
                (
                    record.major_engine_version.as_str(),
                    text(&record.scalars, "MinorEngineVersion"),
                    record.parameter_group_family.as_str(),
                ),
                (major, minor.to_string(), family),
                "case {case:?}: expected the line, the release within it and the family this \
                 engine publishes for it, got {}",
                record.scalars
            );
            let reached: Vec<String> = subtrees(&record.xml, "UpgradeTarget")
                .into_iter()
                .map(|target| text(&target, "EngineVersion"))
                .collect();
            assert_eq!(
                reached,
                targets
                    .iter()
                    .map(|target| (*target).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the releases this one can be upgraded to in place, got \
                 {}",
                record.xml
            );
        }
    }
}
