// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of a package's revision bookkeeping, driven as real
//! `restJson1` requests through the multi-service router.
//!
//! RULE: `PackageDetails$AvailablePackageVersion` ("The package version",
//! `smithy_query(query="shape",shape="PackageDetails")`) names the revision of the
//! package's content that is IN PLACE at the moment of the call. A call that IMPORTS
//! content reports the copy it performed (`PackageStatus`'s own `COPYING` value) and names
//! the revision that was in place before it — none at all for a package whose first content
//! this is — while every READ of the package after it names the revision that import put in
//! place. The DELETE that takes the package out of the account is not such a read: it
//! answers the record as its last content import left it, so it names the revision that
//! import superseded, exactly as that import's own answer did.
//!
//! The copy itself is work the service performs over a window of its own
//! (`crate::state::PACKAGE_COPY`): the package rests `COPYING` for it, and the first read
//! taken past it reports the revision in place — so a client waits for that CONDITION and
//! no revision is promoted between two of its calls with nothing having landed it.
//!
//! The rows differ along what the rule generalises over: how many revisions the package's
//! content has had (one, two, three). Each row asserts the listing read just before the
//! delete AND the delete's own answer, so what a read reports and what the removal echoes
//! are pinned against each other.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, PACKAGE_STATUS_AVAILABLE, PACKAGE_STATUS_COPYING,
    PACKAGE_STATUS_DELETED,
};

use super::domain_lifecycle::{Answer, Emulator, PREFIX};
use super::package_associations::{
    create_package, member, settled_package, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES,
};

/// `UpdatePackage`: `POST /2021-01-01/packages/update` — the call that imports the next
/// revision of a package's content, issued once a read has found the revision before it in
/// place, because a package whose copy is still outstanding takes no further import.
async fn import_next_revision(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    settled_package(emulator, package_id).await;
    let key = format!("{package_id}-next.txt");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/update"),
            Some(json!({
                "PackageID": package_id,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the import to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetails"].clone()
}

/// `DeletePackage`: `DELETE /2021-01-01/packages/{PackageID}`.
async fn delete(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("{PREFIX}/packages/{package_id}"), None)
        .await
}

/// The `PackageDetails` `DescribePackages` reports for `package_id`, or `None` where the
/// listing no longer reports that package at all.
async fn listed(emulator: &Emulator, package_id: &str, case: &str) -> Option<Value> {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "MaxResults": 100 })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()?
        .iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .cloned()
}

/// One row: how many revisions of the package's content have been imported, which is what
/// decides the revision the package reports as available and the one its last import
/// answered with.
struct Row {
    case: &'static str,
    revisions: u32,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the content a create imported",
            revisions: 1,
        },
        Row {
            case: "a second revision",
            revisions: 2,
        },
        Row {
            case: "a third revision",
            revisions: 3,
        },
    ]
}

#[tokio::test]
async fn a_revision_is_available_to_every_call_after_the_import_that_landed_it() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's revisions are not another's
        // precondition.
        let name = format!("copy-window-{index}");
        let package_id = create_package(&emulator, &name, PACKAGE_TYPES[0]).await;
        let mut reported = Value::Null;
        for _ in 1..row.revisions {
            reported = import_next_revision(&emulator, &package_id, row.case).await;
        }

        // The import's OWN answer reports the copy it performed, naming the revision that
        // was in place before it.
        if row.revisions > 1 {
            let replaced = package_version_label(row.revisions - 1);
            assert_eq!(
                reported["PackageStatus"].as_str(),
                Some(PACKAGE_STATUS_COPYING),
                "case {:?}: the import answers the content import it accepted, got {reported}",
                row.case
            );
            assert_eq!(
                reported["AvailablePackageVersion"].as_str(),
                Some(replaced.as_str()),
                "case {:?}: expected the import to name {replaced:?} as available, got \
                 {reported}",
                row.case
            );
        }

        // Every READ taken once that copy has landed names the revision that import put in
        // place. A listing made just before the delete reports it, which is what the
        // delete's own answer below is pinned against.
        let expected = package_version_label(row.revisions);
        settled_package(&emulator, &package_id).await;
        let before = listed(&emulator, &package_id, row.case)
            .await
            .unwrap_or_else(|| panic!("case {:?}: expected the listing to report it", row.case));
        assert_eq!(
            before["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_AVAILABLE),
            "case {:?}: once the copy has landed the read after it reports the package \
             available, got {before}",
            row.case
        );
        assert_eq!(
            before["AvailablePackageVersion"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected the listing to name {expected:?} as available, got {before}",
            row.case
        );

        let answer = delete(&emulator, &package_id).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected the delete to be accepted, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let details = &answer.body["PackageDetails"];
        assert_eq!(
            member(details, "PackageStatus", row.case),
            PACKAGE_STATUS_DELETED,
            "case {:?}: the delete is done when the call returns, got {details}",
            row.case
        );
        // The delete answers the record as its last content import left it, so it names the
        // revision that import superseded — the one the listing above reported before that
        // import, and none at all for a package the create's import is the only one of.
        let superseded = row
            .revisions
            .checked_sub(1)
            .filter(|revision| *revision > 0)
            .map(package_version_label);
        assert_eq!(
            details["AvailablePackageVersion"].as_str(),
            superseded.as_deref(),
            "case {:?}: expected the delete to name {superseded:?} as available, got {details}",
            row.case
        );
    }
}
