// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of this API's package plane: the `PackageDescription`
//! a package read reports is the description stored WITH THAT PACKAGE, served verbatim.
//!
//! "A user-specified description of the package" is a property of the PACKAGE, so a
//! read reports the text that package holds and nothing else — no text derived from the
//! package's name, its type, the software it carries or another package of the same
//! software, and no description re-written for the answer. A package the catalog
//! publishes therefore carries the description the catalog publishes WITH IT, and since
//! one piece of software is published as several packages — one per engine build, each
//! with its own `PackageID` — two packages of one plugin report the description stated
//! for each, not one text shared between them.
//!
//! The rows differ along what the rule generalises over: whether the package is one the
//! service publishes or one the account created, how the catalog describes it (a short
//! per-build line, a whole vendor paragraph), how long the description is (absent,
//! empty, one character, the 1024 characters the member admits at most), what it is
//! written in (punctuation, newlines, non-ASCII), and how many packages of one name
//! there are. The published rows are read from the service rather than restated, so the
//! suite holds the rule over whatever the catalog publishes.
//!
//! A second test is the membership side of the same catalog: every package the catalog
//! publishes — every build of every plugin, not only the newest of each — is reported by
//! `DescribePackages` and resolves on `GetPackageVersionHistory`, so a client that picks
//! a build out of the listing can read its versions.
//!
//! The members asserted are `PackageDetails`'s and `PackageVersionHistory`'s own:
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails,PackageVersionHistory",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::published_packages;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The longest `PackageDetails$PackageDescription` this surface admits, as the member
/// declares it: `@length(0, 1024)`.
const MAX_DESCRIPTION_CHARS: usize = 1024;

/// How many entries one page of the listing below holds.
///
/// Small, so the whole catalog is reported across SEVERAL pages and the rule is
/// asserted on a set that had to be paged rather than on one short answer. It is inside
/// `MaxResults`' own `@range(max: 100)`.
const PAGE: usize = 2;

async fn describe_packages_in(router: &MultiServiceRouter, body: &Value) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/describe",
        Some(body),
    )
    .await
}

async fn history_in(router: &MultiServiceRouter, package_id: &str) -> Answer {
    call_in(
        router,
        REGION,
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

/// One member of an entry, as text.
fn text(entry: &Value, case: &str, member: &str) -> String {
    entry
        .pointer(&format!("/{member}"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: entry has no string {member}, got {entry}"))
        .to_string()
}

/// Every page of an unfiltered describe, walked to the end, so a catalog larger than
/// one page is read whole.
async fn whole_listing(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let body = match &token {
            Some(token) => json!({"MaxResults": PAGE, "NextToken": token}),
            None => json!({"MaxResults": PAGE}),
        };
        let answer = describe_packages_in(router, &body).await;
        let page = reported(&answer, case);
        assert!(
            page.len() <= PAGE,
            "case {case:?}: a page must hold at most the {PAGE} entries asked for, got {}",
            page.len()
        );
        entries.extend(page);
        token = answer
            .body
            .pointer("/NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return entries;
        }
    }
}

/// Create one package, with the description the row states (and with none at all where
/// the row states none), answering the id the service minted for it.
async fn create_described(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    description: Option<&str>,
) -> String {
    let mut body = json!({
        "PackageName": name,
        "PackageType": "TXT-DICTIONARY",
        "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": format!("{name}/v1.txt")}
    });
    if let Some(description) = description {
        body["PackageDescription"] = json!(description);
    }
    let answer = call_in(router, REGION, "POST", "/2015-01-01/packages", Some(&body)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the create must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.text(case, "/PackageDetails/PackageID")
}

/// The description the service holds for each package it publishes, keyed by the id it
/// publishes that package under.
fn published_descriptions() -> BTreeMap<String, Option<String>> {
    published_packages()
        .into_iter()
        .map(|package| (package.package_id, package.package_description))
        .collect()
}

/// RULE: every package a read reports carries the description stored for that package,
/// character for character — the catalog's own for a published package, the create's own
/// for one the account made — and no package is described by another's text.
#[tokio::test]
async fn every_reported_package_carries_the_description_stored_for_it() {
    let router = router();

    // What the service holds: the published catalog, read from the service itself, and
    // the packages these rows create.
    let mut expected: BTreeMap<String, Option<String>> = published_descriptions();
    assert!(
        !expected.is_empty(),
        "the service must publish a catalog at all, got {expected:?}"
    );

    let longest = "d".repeat(MAX_DESCRIPTION_CHARS);
    // (case, package name, the description the create stores)
    let created: [(&str, &str, Option<&str>); 5] = [
        ("no description at all", "described-none", None),
        ("an empty description", "described-empty", Some("")),
        ("a one-character description", "described-one", Some("x")),
        (
            "punctuation, a newline and non-ASCII",
            "described-wide",
            Some("Synonyme für die Suche — \"de-DE\", v2.0\nzeile zwei"),
        ),
        (
            "the longest description the member admits",
            "described-longest",
            Some(longest.as_str()),
        ),
    ];
    for (case, name, description) in created {
        let id = create_described(&router, case, name, description).await;
        expected.insert(id, description.map(str::to_string));
    }

    let entries = whole_listing(&router, "the whole catalog").await;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in &entries {
        let id = text(entry, "an entry of the listing", "PackageID");
        let stored = expected.get(&id).unwrap_or_else(|| {
            panic!("the listing reports {id:?}, which the service holds no package under: {entry}")
        });
        match stored {
            Some(stored) => {
                let reported = entry
                    .pointer("/PackageDescription")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {id:?}: expected PackageDescription {stored:?}, got {entry}")
                    });
                assert_eq!(
                    reported, stored,
                    "case {id:?}: expected the description stored for this package, got \
                     {reported:?}"
                );
            }
            // "A user-specified description of the package": a package nobody described
            // reports no description rather than a text written for it.
            None => assert!(
                entry
                    .pointer("/PackageDescription")
                    .is_none_or(Value::is_null),
                "case {id:?}: a package stored with no description reports none, got {entry}"
            ),
        }
        assert!(
            seen.insert(id.clone()),
            "case {id:?}: the listing reports one package once, got {} entries",
            entries.len()
        );
    }

    let held: BTreeSet<String> = expected.keys().cloned().collect();
    assert_eq!(
        seen, held,
        "the listing must report every package the service holds, paged to the end"
    );

    // The read changed nothing a later caller sees: the same listing again reports the
    // same packages described the same way. Compared on what this rule is about — the
    // id and its description — because a package the clock still owes its copy moves to
    // AVAILABLE between two walks, which is a change the clock owed and not a read's.
    let described = |entries: &[Value]| -> BTreeMap<String, Option<String>> {
        entries
            .iter()
            .map(|entry| {
                (
                    text(entry, "an entry of the listing", "PackageID"),
                    entry
                        .pointer("/PackageDescription")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                )
            })
            .collect()
    };
    let again = whole_listing(&router, "the whole catalog, read again").await;
    assert_eq!(
        described(&again),
        described(&entries),
        "a second listing must report the packages the first one did, described the same way"
    );
}

/// RULE: one plugin is published as SEVERAL packages — one per engine build, each under
/// its own `PackageID` — and every one of them is reported by the listing, resolves on
/// the history route, and carries the description published for that build rather than
/// a text shared with its siblings.
#[tokio::test]
async fn each_build_of_one_plugin_is_published_and_described_on_its_own() {
    let router = router();

    // The published packages grouped by the software they carry, read from the service.
    let mut builds_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for package in published_packages() {
        builds_of
            .entry(package.package_name.clone())
            .or_default()
            .push(package.package_id.clone());
    }
    let descriptions = published_descriptions();
    assert!(
        builds_of
            .values()
            .any(|ids| ids.len() > 1),
        "the catalog must publish some plugin through more than one package, got {builds_of:?}"
    );

    let listed: BTreeMap<String, Value> = whole_listing(&router, "the published catalog")
        .await
        .into_iter()
        .map(|entry| (text(&entry, "a published entry", "PackageID"), entry))
        .collect();

    for (name, ids) in &builds_of {
        let mut described: BTreeSet<String> = BTreeSet::new();
        for id in ids {
            let case = format!("{name} published as {id}");
            let entry = listed.get(id).unwrap_or_else(|| {
                panic!("case {case:?}: every published package must be listed, got {listed:?}")
            });
            assert_eq!(
                &text(entry, &case, "PackageName"),
                name,
                "case {case:?}: the entry must name the software it carries"
            );
            let stored = descriptions
                .get(id)
                .cloned()
                .flatten()
                .unwrap_or_else(|| panic!("case {case:?}: the catalog describes every package"));
            assert_eq!(
                text(entry, &case, "PackageDescription"),
                stored,
                "case {case:?}: expected the description published with this build, got {entry}"
            );
            described.insert(stored);

            // The membership and the per-id read are one catalog: an id the listing
            // names resolves to that package's versions, newest first.
            let history = history_in(&router, id).await;
            assert_eq!(
                history.status, 200,
                "case {case:?}: a published id must resolve to its history, got {} {}",
                history.status, history.body
            );
            assert_eq!(
                history.at(&case, "/PackageID"),
                &json!(id),
                "case {case:?}: the history must echo the id it was read by, got {}",
                history.body
            );
            let rows = history
                .at(&case, "/PackageVersionHistoryList")
                .as_array()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: PackageVersionHistoryList is not a list, got {}",
                        history.body
                    )
                })
                .clone();
            assert!(
                !rows.is_empty(),
                "case {case:?}: a published package has at least its first version, got {}",
                history.body
            );
            let stamps: Vec<f64> = rows
                .iter()
                .map(|row| {
                    row.pointer("/CreatedAt")
                        .and_then(Value::as_f64)
                        .unwrap_or_else(|| panic!("case {case:?}: a row has no CreatedAt: {row}"))
                })
                .collect();
            assert!(
                stamps.windows(2).all(|pair| pair[0] >= pair[1]),
                "case {case:?}: the history is reported newest first, got {stamps:?}"
            );
            assert_eq!(
                text(entry, &case, "AvailablePackageVersion"),
                text(&rows[0], &case, "PackageVersion"),
                "case {case:?}: the available version is the newest one in the history"
            );
        }
        // Where the catalog describes a plugin's builds differently, each description
        // reaches the client: a plugin published as several packages whose descriptions
        // all collapse to one text would show a single description here.
        let stated: BTreeSet<String> = ids
            .iter()
            .filter_map(|id| descriptions.get(id).cloned().flatten())
            .collect();
        assert_eq!(
            described, stated,
            "case {name:?}: expected each build's own published description, got {described:?}"
        );
        // Read off the WIRE alone, so the rule is not asserted against the same records
        // the answer is projected from: as many distinct descriptions reach the client as
        // there are packages of this plugin that are described differently.
        let on_the_wire: BTreeSet<String> = ids
            .iter()
            .filter_map(|id| listed.get(id))
            .map(|entry| text(entry, name, "PackageDescription"))
            .collect();
        assert_eq!(
            on_the_wire.len(),
            stated.len(),
            "case {name:?}: expected {} distinct descriptions across this plugin's {} \
             packages, got {on_the_wire:?}",
            stated.len(),
            ids.len()
        );
    }

    // At least one plugin of the catalog is published as several packages that are
    // described differently, so the equality above is a rule about distinct texts and
    // not a count of one.
    let described_differently = builds_of.values().any(|ids| {
        ids.iter()
            .filter_map(|id| listed.get(id))
            .map(|entry| text(entry, "a published entry", "PackageDescription"))
            .collect::<BTreeSet<String>>()
            .len()
            > 1
    });
    assert!(
        described_differently,
        "some plugin of the catalog must be published as packages the listing describes \
         differently, got {listed:?}"
    );
}
