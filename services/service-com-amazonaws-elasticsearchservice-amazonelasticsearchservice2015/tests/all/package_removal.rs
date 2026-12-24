// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for package REMOVAL — `DeletePackage` and what every later
//! package read reports — driven as real restJson1 requests through the router.
//!
//! RULE: a `DeletePackage` that succeeds takes the package out of the account, so
//! it is part of the set no later read answers from: neither the unfiltered
//! listing, nor a listing filtered by any of its own fields, nor the per-id
//! version-history read reports it, and the name it held is free for another
//! package. A call that removes nothing — an id the account holds no package
//! under in the Region it was signed for, one the SERVICE publishes rather than
//! the account, or a package a domain still holds — changes nothing at all, so
//! every read answers exactly as it did before it.
//!
//! The rows differ along what the rule generalises over: how many revisions the
//! removed package had, how many packages the Region held beside it, how the read
//! that must not report it is shaped (unfiltered, filtered by id, filtered by
//! name, the per-id history read), and how a call fails to address a removable
//! package (never minted, minted in another Region, published by the service,
//! already deleted, still held by a domain).
//!
//! The members asserted are `PackageDetails`'s own:
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::{
    published_packages, PACKAGE_IN_USE_MESSAGE, PACKAGE_NOT_FOUND_MESSAGE,
    PACKAGE_STATUS_AVAILABLE, PACKAGE_STATUS_DELETED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region most rows are signed for.
const REGION: &str = "us-west-2";

/// A second Region, so nothing here can pass by acting on a package another
/// Region holds.
const OTHER_REGION: &str = "eu-west-1";

/// How often a condition the SERVICE owes is looked at again, and how long that
/// looking goes on. The span belongs to the service, so nothing here sleeps on
/// its behalf: the wait is on the CONDITION, and the deadline is a ceiling on it
/// and nothing else — generous, so a loaded host cannot decide any outcome, and
/// no assertion is about how long anything took.
const LOOK: Duration = Duration::from_millis(20);
/// See [`LOOK`].
const SETTLED_BY: Duration = Duration::from_secs(120);

async fn create_package_in(router: &MultiServiceRouter, region: &str, name: &str) -> Answer {
    call_in(
        router,
        region,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": format!("{name}/v1.txt")}
        })),
    )
    .await
}

/// Create one package in `region` and answer the id the service minted for it.
async fn created(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let answer = create_package_in(router, region, name).await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: the create must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.text(name, "/PackageDetails/PackageID")
}

/// Give the package `package_id` new content, which mints its next revision.
async fn revise(router: &MultiServiceRouter, package_id: &str, revision: usize) {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/update",
        Some(&json!({
            "PackageID": package_id,
            "PackageSource": {
                "S3BucketName": "pkg-bucket",
                "S3Key": format!("{package_id}/v{revision}.txt")
            },
            "CommitMessage": format!("revision {revision}")
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {package_id:?}: the update must answer 200, got {} {}",
        answer.status, answer.body
    );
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

async fn delete_in(router: &MultiServiceRouter, region: &str, package_id: &str) -> Answer {
    call_in(
        router,
        region,
        "DELETE",
        &format!("/2015-01-01/packages/{package_id}"),
        None,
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

/// Every page of a describe of `region`, walked to the end, so a catalog larger
/// than one page is reported whole.
async fn whole_listing(router: &MultiServiceRouter, region: &str, case: &str) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let body = match &token {
            Some(token) => json!({"NextToken": token}),
            None => json!({}),
        };
        let answer = describe_in(router, region, &body).await;
        entries.extend(reported(&answer, case));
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

/// The ids a listing of `region` reports.
async fn listed_ids(router: &MultiServiceRouter, region: &str, case: &str) -> Vec<String> {
    whole_listing(router, region, case)
        .await
        .iter()
        .filter_map(|entry| {
            entry
                .pointer("/PackageID")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// A listing of `region` selecting on one field.
async fn filtered(
    router: &MultiServiceRouter,
    region: &str,
    field: &str,
    value: &str,
    case: &str,
) -> Vec<Value> {
    let answer = describe_in(
        router,
        region,
        &json!({"Filters": [{"Name": field, "Value": [value]}]}),
    )
    .await;
    reported(&answer, case)
}

/// Wait until the package `package_id` is reported `AVAILABLE` — the condition,
/// looked for again until it holds or [`SETTLED_BY`] passes — and answer the
/// entry that read saw, which nothing of the service's then has left to move.
async fn available(router: &MultiServiceRouter, case: &str, package_id: &str) -> Value {
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let entries = filtered(router, REGION, "PackageID", package_id, case).await;
        let entry = entries.first().cloned();
        if entry
            .as_ref()
            .and_then(|entry| entry.pointer("/PackageStatus"))
            == Some(&json!(PACKAGE_STATUS_AVAILABLE))
        {
            return entry.unwrap_or_default();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {package_id} never reached {PACKAGE_STATUS_AVAILABLE}, last reported \
             {entry:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// One package the account creates and then removes.
struct RemovalCase {
    label: &'static str,
    /// The package the case removes.
    name: &'static str,
    /// How many updates it takes before the removal, so the rows differ along
    /// the length of the history that goes with the package.
    updates: usize,
    /// Packages the Region also holds, which the removal must leave alone.
    kept: &'static [&'static str],
}

/// RULE: a removed package is reported by no later read, however that read is
/// shaped, and the name it held is free again.
#[tokio::test]
async fn a_removed_package_is_reported_by_no_later_read() {
    let rows: [RemovalCase; 3] = [
        RemovalCase {
            label: "the create's version alone, nothing else in the Region",
            name: "dict-only-one",
            updates: 0,
            kept: &[],
        },
        RemovalCase {
            label: "two revisions, one other package kept",
            name: "dict-two-versions",
            updates: 1,
            kept: &["dict-kept-alpha"],
        },
        RemovalCase {
            label: "several revisions, several other packages kept",
            name: "dict-many-versions",
            updates: 3,
            kept: &["dict-kept-beta", "dict-kept-gamma"],
        },
    ];

    for row in rows {
        let case = row.label;
        let router = router();
        let published: Vec<String> = published_packages()
            .into_iter()
            .map(|package| package.package_id)
            .collect();

        let id = created(&router, REGION, row.name).await;
        for revision in 0..row.updates {
            available(&router, case, &id).await;
            revise(&router, &id, revision + 2).await;
        }
        let before = available(&router, case, &id).await;
        let mut kept_ids: Vec<String> = Vec::new();
        for name in row.kept {
            kept_ids.push(created(&router, REGION, name).await);
        }

        // The removal answers the record it took out: the same package, in the
        // terminal status the removal left it in.
        let removed = delete_in(&router, REGION, &id).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: the delete of {id} must answer 200, got {} {}",
            removed.status, removed.body
        );
        assert_eq!(
            removed.text(case, "/PackageDetails/PackageID"),
            id,
            "case {case:?}: the delete must report the package it removed, got {}",
            removed.body
        );
        assert_eq!(
            removed.text(case, "/PackageDetails/PackageName"),
            row.name,
            "case {case:?}: the delete must report the removed package's name, got {}",
            removed.body
        );
        assert_eq!(
            removed.text(case, "/PackageDetails/PackageStatus"),
            PACKAGE_STATUS_DELETED,
            "case {case:?}: a package that is gone is in a terminal status, got {}",
            removed.body
        );
        assert_eq!(
            removed
                .body
                .pointer("/PackageDetails/AvailablePackageVersion")
                .and_then(Value::as_str),
            (row.updates > 0).then(|| format!("v{}", row.updates)).as_deref(),
            "case {case:?}: the delete must report the version the content it took away \
             superseded, got {}",
            removed.body
        );

        // The record the delete answers from is the one the read just before it
        // reported — the package was settled, so nothing of the service's was
        // left to move it — with only the removal's own members changed.
        for member in [
            "PackageID",
            "PackageName",
            "PackageType",
            "PackageDescription",
            "CreatedAt",
        ] {
            assert_eq!(
                removed.body.pointer(&format!("/PackageDetails/{member}")),
                before.pointer(&format!("/{member}")),
                "case {case:?}: the delete must report {member} as the read before it did, got \
                 {} and {before}",
                removed.body
            );
        }

        // No later read reports it, however the read is shaped.
        let ids = listed_ids(&router, REGION, case).await;
        assert!(
            !ids.contains(&id),
            "case {case:?}: the listing must not report the removed {id}, got {ids:?}"
        );
        for (shape, field, value) in [
            ("filtered by id", "PackageID", id.as_str()),
            ("filtered by name", "PackageName", row.name),
        ] {
            let selected = filtered(&router, REGION, field, value, case).await;
            assert!(
                selected.is_empty(),
                "case {case:?}: a listing {shape} must report no removed package, got {selected:?}"
            );
        }
        let read = history_in(&router, REGION, &id).await;
        assert_eq!(
            read.status, 400,
            "case {case:?}: the history of a removed package must be refused, got {} {}",
            read.status, read.body
        );
        assert!(
            read.error_type.contains("ValidationException"),
            "case {case:?}: the refusal must be ValidationException, got {:?} / {}",
            read.error_type,
            read.body
        );
        assert_eq!(
            read.text(case, "/message"),
            PACKAGE_NOT_FOUND_MESSAGE,
            "case {case:?}: unexpected message, got {}",
            read.body
        );

        // The removal took that package and nothing else: the Region's other
        // packages and the whole published catalog are still reported.
        for kept in &kept_ids {
            assert!(
                ids.contains(kept),
                "case {case:?}: the Region's other packages must still be reported, got {ids:?}"
            );
        }
        for each in &published {
            assert!(
                ids.contains(each),
                "case {case:?}: the published catalog must still be reported, got {ids:?}"
            );
        }

        // The name is free again, and the package created under it is a package
        // of its own rather than the removed one coming back.
        let again = created(&router, REGION, row.name).await;
        assert_ne!(
            again, id,
            "case {case:?}: a package created under the freed name is its own package"
        );
        let selected = filtered(&router, REGION, "PackageName", row.name, case).await;
        assert_eq!(
            selected.len(),
            1,
            "case {case:?}: exactly the new package carries the freed name, got {selected:?}"
        );
    }
}

/// RULE: a call that removes nothing changes nothing — every read answers
/// exactly as it did before it.
#[tokio::test]
async fn a_delete_that_removes_nothing_leaves_every_read_as_it_was() {
    let router = router();
    let here = created(&router, REGION, "dict-held-here").await;
    let elsewhere = created(&router, OTHER_REGION, "dict-held-elsewhere").await;
    let gone = created(&router, REGION, "dict-already-deleted").await;
    assert_eq!(
        delete_in(&router, REGION, &gone).await.status,
        200,
        "the package this case deletes once must be removed"
    );
    let published = published_packages()
        .into_iter()
        .next()
        .expect("the service publishes a catalog")
        .package_id;

    // Rows differ along HOW the call fails to address a package this account can
    // remove in this Region.
    let rows: [(&str, &str); 5] = [
        ("an id never minted", "pkg-0000000000000000000000000000000000000001"),
        ("the form an account's own id can also take", "F1234567890"),
        ("a package another Region holds", elsewhere.as_str()),
        ("a package already deleted", gone.as_str()),
        ("a package the SERVICE publishes", published.as_str()),
    ];

    let before = listed_ids(&router, REGION, "before").await;
    let before_elsewhere = listed_ids(&router, OTHER_REGION, "before elsewhere").await;
    for (case, package_id) in rows {
        let answer = delete_in(&router, REGION, package_id).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {package_id} must be refused, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains("ValidationException"),
            "case {case:?}: the refusal must be ValidationException, got {:?} / {}",
            answer.error_type,
            answer.body
        );
        assert_eq!(
            answer.text(case, "/message"),
            PACKAGE_NOT_FOUND_MESSAGE,
            "case {case:?}: unexpected message, got {}",
            answer.body
        );

        assert_eq!(
            listed_ids(&router, REGION, case).await,
            before,
            "case {case:?}: a delete that removes nothing leaves this Region's listing as it was"
        );
        assert_eq!(
            listed_ids(&router, OTHER_REGION, case).await,
            before_elsewhere,
            "case {case:?}: and leaves every other Region's listing as it was"
        );
        assert_eq!(
            history_in(&router, REGION, &here).await.status,
            200,
            "case {case:?}: the package this Region does hold is still readable"
        );
    }

    // The published package the rows named is still part of the catalog, and
    // still readable by the id the catalog publishes it under: a published
    // package is the SERVICE's, so no account's delete can take it away.
    assert!(
        before.contains(&published),
        "the published catalog must still be reported, got {before:?}"
    );
    assert_eq!(
        history_in(&router, REGION, &published).await.status,
        200,
        "a published package must still be readable by its own id"
    );
}

/// RULE: a package a domain still holds is not removed — the call is refused and
/// the package, the domain and the link between them are left as they were.
#[tokio::test]
async fn a_package_a_domain_still_holds_is_not_removed() {
    let router = router();
    let domain_name = "pkg-removal-domain";
    let created_domain = call_in(
        &router,
        REGION,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({
            "DomainName": domain_name,
            "ElasticsearchVersion": "7.10",
            "ElasticsearchClusterConfig": {
                "InstanceType": "t2.small.elasticsearch",
                "InstanceCount": 1
            },
            "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 10}
        })),
    )
    .await;
    assert_eq!(
        created_domain.status, 200,
        "the domain create must answer 200, got {} {}",
        created_domain.status, created_domain.body
    );

    let id = created(&router, REGION, "dict-on-a-domain").await;
    available(&router, "associated", &id).await;

    // A domain takes a package only once it is on the latest service software,
    // which the clock owes it: the associate is tried again until it is accepted
    // or the deadline passes.
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let answer = call_in(
            &router,
            REGION,
            "POST",
            &format!("/2015-01-01/packages/associate/{id}/{domain_name}"),
            None,
        )
        .await;
        if answer.status == 200 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the associate was never accepted, last answer {} {}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(LOOK).await;
    }

    let refused = delete_in(&router, REGION, &id).await;
    assert_eq!(
        refused.status, 400,
        "a package a domain holds must be refused as invalid input, got {} {}",
        refused.status, refused.body
    );
    assert!(
        refused.error_type.contains("ValidationException"),
        "the refusal must be ValidationException, got {:?} / {}",
        refused.error_type,
        refused.body
    );
    assert_eq!(
        refused.text("in use", "/message"),
        PACKAGE_IN_USE_MESSAGE,
        "unexpected message, got {}",
        refused.body
    );

    // Nothing moved: the package is still reported, still readable, and the
    // domain still holds it.
    let ids = listed_ids(&router, REGION, "in use").await;
    assert!(
        ids.contains(&id),
        "a refused delete leaves the package reported, got {ids:?}"
    );
    assert_eq!(
        history_in(&router, REGION, &id).await.status,
        200,
        "a refused delete leaves the package readable"
    );
    let on_domain = call_in(
        &router,
        REGION,
        "GET",
        &format!("/2015-01-01/domain/{domain_name}/packages"),
        None,
    )
    .await;
    assert_eq!(
        on_domain
            .at("in use", "/DomainPackageDetailsList")
            .as_array()
            .map(Vec::len),
        Some(1),
        "a refused delete leaves the association on the domain, got {}",
        on_domain.body
    );
}
