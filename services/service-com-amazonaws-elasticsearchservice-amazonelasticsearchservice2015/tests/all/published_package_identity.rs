// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT the published package catalog publishes OF each
//! package it holds — the id it is addressed by and the instants its content
//! versions were published at — driven as real restJson1 requests through the
//! router.
//!
//! RULE: a package the SERVICE publishes carries the id and the publication
//! instants the catalog STATES for that build, not values derived from what the
//! package is or from the clock of the read: every account in every Region reads
//! the same id for the same build and resolves that build by it, and reads the
//! same instant for each numbered version of its content, down to the
//! millisecond this API reports an instant at. So the listing's `CreatedAt` and
//! `LastUpdatedAt` are the first and the last published instant of that build's
//! content, the history read reports one entry per published version with that
//! version's own instant, and an id the catalog states no build for resolves to
//! nothing.
//!
//! The cases are driven from the CATALOG itself — the published table of the
//! surface that states it, `state::PUBLISHED_PACKAGES` of
//! `service-com-amazonaws-opensearch-amazonopensearchservice`, a package being one
//! resource of the service published through two API versions — so every build
//! the catalog states is a row here and a build added or corrected there is
//! covered without this file being edited. The rows differ along what the rule
//! generalises over: the plugin, the engine release the build is for, how many
//! versions of its content the catalog publishes and whether their instants
//! differ from one another, and the Region the read is signed for.
//!
//! The members asserted are `PackageDetails`'s and `PackageVersionHistory`'s own:
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails,PackageVersionHistory",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::PACKAGE_NOT_FOUND_MESSAGE;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    PublishedBuild, PublishedPackage, PUBLISHED_PACKAGES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region most rows are signed for.
const REGION: &str = "us-west-2";

/// A second Region, so nothing here can pass by publishing a catalog of one
/// Region's own.
const OTHER_REGION: &str = "ap-southeast-2";

/// How many milliseconds one second holds — the scale the catalog states a
/// publication instant on, and the precision this API reports one at.
const MILLIS_PER_SECOND: f64 = 1_000.0;

/// Every build the catalog states, as (the plugin's name, the build), in the
/// order the CATALOG publishes them: the plugins by name, and each plugin's
/// builds newest engine release first.
fn published_builds() -> Vec<(&'static str, &'static PublishedBuild)> {
    let mut plugins: Vec<&'static PublishedPackage> = PUBLISHED_PACKAGES.iter().collect();
    plugins.sort_by_key(|plugin| plugin.name);
    plugins
        .into_iter()
        .flat_map(|plugin| {
            plugin
                .releases()
                .into_iter()
                .rev()
                .filter_map(|release| Some((plugin.name, plugin.build_for(release)?)))
                .collect::<Vec<(&'static str, &'static PublishedBuild)>>()
        })
        .collect()
}

async fn describe_in(router: &MultiServiceRouter, region: &str, body: &Value) -> Answer {
    call_in(
        router,
        region,
        "POST",
        "/2015-01-01/packages/describe",
        Some(body),
    )
    .await
}

async fn history_in(router: &MultiServiceRouter, region: &str, package_id: &str) -> Answer {
    call_in(
        router,
        region,
        "GET",
        &format!("/2015-01-01/packages/{package_id}/history"),
        None,
    )
    .await
}

/// The `PackageDetails` entries a describe reported.
fn reported(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the describe must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/PackageDetailsList")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: PackageDetailsList is not a list, got {}",
                answer.body
            )
        })
        .clone()
}

/// The one entry a listing of `region` reports for `package_id`.
async fn entry_for(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    package_id: &str,
) -> Value {
    let entries = reported(
        &describe_in(
            router,
            region,
            &json!({"Filters": [{"Name": "PackageID", "Value": [package_id]}]}),
        )
        .await,
        case,
    );
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the catalog must publish exactly one package under {package_id}, got \
         {entries:?}"
    );
    entries[0].clone()
}

/// A timestamp member of a record, as the epoch-seconds number the wire carries.
fn instant(value: &Value, member: &str, case: &str) -> f64 {
    value
        .pointer(&format!("/{member}"))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} timestamp in {value}"))
}

/// A stated publication instant as the epoch-seconds number the wire carries it
/// as: the catalog states whole milliseconds, which is the precision this API
/// reports, so the two are equal and not merely close.
fn published_instant(millis: u64) -> f64 {
    millis as f64 / MILLIS_PER_SECOND
}

/// RULE: every build the catalog publishes is reported under the id the catalog
/// STATES for it, with its stated publication instants, in every Region.
#[tokio::test]
async fn a_published_package_carries_the_id_and_instants_the_catalog_states() {
    let router = router();
    let builds = published_builds();
    assert!(
        !builds.is_empty(),
        "the catalog must publish a build at all, got {builds:?}"
    );

    for (name, build) in builds {
        let case = format!("{name} for {}", build.engine_version);
        let first = build
            .versions
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: a build publishes its first version"))
            .published_at;
        let last = build
            .versions
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: a build publishes its newest version"))
            .published_at;

        for region in [REGION, OTHER_REGION] {
            let case = format!("{case} in {region}");
            let entry = entry_for(&router, region, &case, build.package_id).await;
            assert_eq!(
                entry.pointer("/PackageName"),
                Some(&json!(name)),
                "case {case:?}: the id must publish that plugin's package, got {entry}"
            );
            // "Timestamp which tells creation date of the package" and the last
            // update of it: the first and the last version the catalog publishes
            // of this build's content.
            assert_eq!(
                instant(&entry, "CreatedAt", &case),
                published_instant(first),
                "case {case:?}: CreatedAt must be the instant the first published version was \
                 published, got {entry}"
            );
            assert_eq!(
                instant(&entry, "LastUpdatedAt", &case),
                published_instant(last),
                "case {case:?}: LastUpdatedAt must be the instant the newest published version \
                 was published, got {entry}"
            );
            assert_eq!(
                entry.pointer("/AvailablePackageVersion"),
                Some(&json!(format!("v{}", build.versions.len()))),
                "case {case:?}: the newest published version must be the available one, got \
                 {entry}"
            );

            // The same build read by the same id: the version history the
            // catalog publishes for it, newest first, each entry carrying the
            // instant that version was published at.
            let read = history_in(&router, region, build.package_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: an id the catalog publishes must resolve, got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.at(&case, "/PackageID"),
                &json!(build.package_id),
                "case {case:?}: the history must echo the id it was read by, got {}",
                read.body
            );
            let versions = read
                .at(&case, "/PackageVersionHistoryList")
                .as_array()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: PackageVersionHistoryList is not a list, got {}",
                        read.body
                    )
                })
                .clone();
            assert_eq!(
                versions.len(),
                build.versions.len(),
                "case {case:?}: the history must hold one entry per published version, got \
                 {versions:?}"
            );
            // Newest first, so the published instants are walked the other way
            // round than the catalog states them.
            for (position, (entry, published)) in versions
                .iter()
                .zip(build.versions.iter().rev())
                .enumerate()
            {
                let case = format!("{case}, history entry {position}");
                let label = format!("v{}", build.versions.len() - position);
                assert_eq!(
                    entry.pointer("/PackageVersion"),
                    Some(&json!(label)),
                    "case {case:?}: the versions must descend from the newest, got {entry}"
                );
                assert_eq!(
                    instant(entry, "CreatedAt", &case),
                    published_instant(published.published_at),
                    "case {case:?}: the entry must carry the instant that version was published \
                     at, got {entry}"
                );
                // "A message associated with the package version": the note the vendor
                // published that revision with, and a null for a revision the catalog
                // publishes no note for.
                assert_eq!(
                    entry
                        .pointer("/CommitMessage")
                        .and_then(Value::as_str),
                    published.commit_message,
                    "case {case:?}: expected the note the catalog states for that revision, got \
                     {entry}"
                );
            }
        }
    }
}

/// RULE: the catalog publishes the SAME ids on every read and in every Region,
/// and resolves nothing by an id it states no build for.
#[tokio::test]
async fn a_published_id_is_the_catalog_s_own_and_only_the_catalog_s() {
    let router = router();
    let stated: Vec<&'static str> = published_builds()
        .iter()
        .map(|(_, build)| build.package_id)
        .collect();

    // The ids the listing publishes are exactly the ids the catalog states, in
    // the catalog's own order, and two reads of it agree — in either Region.
    for region in [REGION, OTHER_REGION] {
        for look in ["first read", "second read"] {
            let case = format!("{region}, {look}");
            let listed: Vec<String> = reported(&describe_in(&router, region, &json!({})).await, &case)
                .iter()
                .filter_map(|entry| {
                    entry
                        .pointer("/PackageID")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect();
            assert_eq!(
                listed, stated,
                "case {case:?}: an account that created nothing must be shown exactly the ids the \
                 catalog states"
            );
        }
    }

    // Rows differ along HOW an id misses the catalog: both forms a `PackageID`
    // takes, neither of them an id the catalog states a build for.
    for (case, package_id) in [
        (
            "the long form a published id carries",
            "pkg-0000000000000000000000000000000000000001",
        ),
        ("the short form an id can take", "pkg-00000000000000ff"),
        ("the numeric form an id can take", "F1234567890"),
    ] {
        assert!(
            !stated.contains(&package_id),
            "case {case:?}: {package_id} must be an id the catalog states no build for"
        );
        let read = history_in(&router, REGION, package_id).await;
        assert_eq!(
            read.status, 400,
            "case {case:?}: an id the catalog states no build for resolves to nothing, got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.text(case, "/message"),
            PACKAGE_NOT_FOUND_MESSAGE,
            "case {case:?}: unexpected message, got {}",
            read.body
        );
    }
}
