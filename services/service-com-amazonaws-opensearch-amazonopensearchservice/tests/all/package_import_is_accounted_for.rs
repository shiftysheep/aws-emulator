// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN a package's content import is accounted for, driven over the
//! real wire path: a `restJson1` HTTP request through the multi-service router into the
//! mounted service, so what is asserted is what a client sees rather than what a handler
//! returns. The harness and the package calls come from [`super::domain_lifecycle`] and
//! [`super::package_associations`]; this suite adds no second copy of either.
//!
//! ONE rule:
//!
//! > the copy a package import starts is OUTSTANDING for a window of its own
//! > (`crate::state::PACKAGE_COPY`): the importing call reports the import it accepted
//! > (`PackageStatus` `COPYING`, naming the revision that was in place before it, if any),
//! > and the first read taken once that window has passed reports the package `AVAILABLE`
//! > at the revision it imported — with no call having asked for the move, so a client's
//! > wait ends on the read that finds it and not on a call it has to make.
//!
//! What a client does with it is why it matters: the documented way to use an imported
//! package is to read it back until it reports itself available and only then to put it on a
//! domain or release it, so the move has to land on the clock — a package waiting for a
//! client-driven step would leave that read loop with nothing to terminate on, and the calls
//! gated on the package being available — the association, a further import, the delete —
//! unreachable.
//!
//! The rows differ along what the rule generalises over: the `PackageType` the package
//! carries (every value of the model's enum), which call performed the import (the create,
//! and the update that imports the next revision), and the read path the package is read
//! back through (the listing filtered by `PackageID`, the listing filtered by `PackageName`,
//! and the unfiltered listing).
//!
//! The last test takes the whole sequence a client runs on a package it has finished with —
//! read it back, release it, read the listing again, release it a second time — so what a
//! client observes after the import is asserted through to the refusal that ends it.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::PACKAGE_TYPE_VALUES;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, PACKAGE_NOT_FOUND, PACKAGE_STATUS_AVAILABLE, PACKAGE_STATUS_COPYING,
    PACKAGE_STATUS_DELETED,
};

use super::domain_lifecycle::{error_code, Answer, Emulator, PREFIX};
use super::package_associations::{
    create_package, member, package_key, settled_package, PACKAGE_BUCKET, PACKAGE_CONTENT,
};

/// `DescribePackages`: `POST /2021-01-01/packages/describe`, carrying whatever filter the
/// case asks for.
async fn describe(emulator: &Emulator, body: Value) -> Answer {
    emulator
        .call("POST", &format!("{PREFIX}/packages/describe"), Some(body))
        .await
}

/// `CreatePackage`: `POST /2021-01-01/packages`, answering with the `PackageDetails` the
/// create reported.
///
/// The object the create IMPORTS is put at the Amazon S3 location the body names first
/// ([`Emulator::given_object`]), because a create whose location holds no object is refused
/// rather than minting a package there is no content for.
async fn create(emulator: &Emulator, name: &str, package_type: &str, case: &str) -> Value {
    emulator.given_object(PACKAGE_BUCKET, &package_key(name), PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages"),
            Some(json!({
                "PackageName": name,
                "PackageType": package_type,
                "PackageSource": {
                    "S3BucketName": PACKAGE_BUCKET,
                    "S3Key": package_key(name),
                },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from CreatePackage, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetails"].clone()
}

/// `UpdatePackage`: `POST /2021-01-01/packages/update` — the call that imports the next
/// revision of a package's content. Answers with the `PackageDetails` it reported.
async fn import_next_revision(emulator: &Emulator, package_id: &str, case: &str) -> Value {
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
        "case {case}: expected 200 from UpdatePackage, got {} with {:?}",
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

/// The entry a read path reports for `package_id`, or `None` where that path reports no
/// such package at all.
///
/// `filter` is the `Filters` member the read carries, which is the axis the rule is read
/// back along: the same record is reached by the id it was minted under, by the name the
/// create gave it, and by no filter at all.
async fn read_back(
    emulator: &Emulator,
    package_id: &str,
    filter: Value,
    case: &str,
) -> Option<Value> {
    let answer = describe(emulator, filter).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from DescribePackages, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a PackageDetailsList array, got {:?}",
                answer.body
            )
        })
        .iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .cloned()
}

/// The read paths one package is read back through, as the `DescribePackages` body each
/// one sends: by the id the create minted, by the name it was given, and unfiltered.
fn read_paths(package_id: &str, name: &str) -> Vec<(String, Value)> {
    vec![
        (
            "filtered by PackageID".to_string(),
            json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] }),
        ),
        (
            "filtered by PackageName".to_string(),
            json!({ "Filters": [{ "Name": "PackageName", "Value": [name] }] }),
        ),
        ("unfiltered".to_string(), json!({ "MaxResults": 100 })),
    ]
}

/// Assert the rule's read half for `package_id` on every read path: the first read taken
/// once the copy has landed reports the package available at `revision`, the revision the
/// import put in place, and so does every other read path.
async fn every_read_reports(emulator: &Emulator, package_id: &str, name: &str, revision: u32) {
    let expected = package_version_label(revision);
    settled_package(emulator, package_id).await;
    for (path, filter) in read_paths(package_id, name) {
        let case = format!("{name} read back {path}");
        let found = read_back(emulator, package_id, filter, &case)
            .await
            .unwrap_or_else(|| panic!("case {case}: expected the read to report the package"));
        assert_eq!(
            found["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_AVAILABLE),
            "case {case}: expected the copy to have landed on the clock, got {found:?}"
        );
        assert_eq!(
            found["AvailablePackageVersion"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected the revision the import put in place ({expected}), got \
             {found:?}"
        );
    }
}

/// The `PackageType` values this suite imports a package of: the model's own value set
/// (`smithy_query(query="shape",shape="PackageType")`, surfaced as
/// `PACKAGE_TYPE_VALUES`), so the rule is asserted over every type a package can have
/// rather than over the one a recorded call used.
fn package_types() -> Vec<&'static str> {
    PACKAGE_TYPE_VALUES.to_vec()
}

/// RULE: the call that imports a package's content reports that import, and the first read
/// taken once the copy has landed — on every read path — reports the package available at
/// the revision the import put in place.
#[tokio::test]
async fn the_call_that_imports_content_accounts_for_it_and_the_next_read_sees_it() {
    let emulator = Emulator::new();

    for (index, package_type) in package_types().into_iter().enumerate() {
        let name = format!("imported-{index}");

        // === the import a CREATE performs ===
        let case = format!("CreatePackage({package_type})");
        let created = create(&emulator, &name, package_type, &case).await;
        assert_eq!(
            created["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_COPYING),
            "case {case}: the create reports the content import it accepted, got {created:?}"
        );
        assert!(
            created["AvailablePackageVersion"].is_null(),
            "case {case}: a create has no revision to name as in place before it, got {:?}",
            created["AvailablePackageVersion"]
        );
        let package_id = member(&created, "PackageID", &case);

        // Nothing but the client's own reads in between, and no call asking for the move:
        // the read that finds the copy landed reports the revision the create imported.
        every_read_reports(&emulator, &package_id, &name, 1).await;

        // === the import an UPDATE performs ===
        let case = format!("UpdatePackage({package_type})");
        let updated = import_next_revision(&emulator, &package_id, &case).await;
        assert_eq!(
            updated["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_COPYING),
            "case {case}: the update reports the content import it accepted, got {updated:?}"
        );
        assert_eq!(
            updated["AvailablePackageVersion"].as_str(),
            Some(package_version_label(1).as_str()),
            "case {case}: an import names the revision that was in place before it, got \
             {updated:?}"
        );

        every_read_reports(&emulator, &package_id, &name, 2).await;
    }
}

/// RULE, the half a client acts on: because the copy lands on the clock, the whole sequence
/// a client runs on a package — read it back, release it, read the listing again, release it
/// a second time — is served from the read that found it available on, ending in the refusal
/// an id that resolves to no package earns.
#[tokio::test]
async fn the_sequence_a_client_runs_after_an_import_is_served_from_the_next_call_on() {
    let emulator = Emulator::new();

    for (index, package_type) in package_types().into_iter().enumerate() {
        let name = format!("released-{index}");
        let case = format!("the sequence on a {package_type} package");
        let package_id = create_package(&emulator, &name, package_type).await;

        // The read a client takes before it acts: the package it just imported, available.
        every_read_reports(&emulator, &package_id, &name, 1).await;

        // The release, which is complete when the call answers.
        let released = delete(&emulator, &package_id).await;
        assert_eq!(
            released.status, 200,
            "case {case}: expected 200 from DeletePackage, got {} with {:?}",
            released.status, released.body
        );
        assert_eq!(
            member(&released.body["PackageDetails"], "PackageStatus", &case),
            PACKAGE_STATUS_DELETED,
            "case {case}: expected the delete to report the package released, got {:?}",
            released.body
        );

        // The same reads report no such package any more.
        for (path, filter) in read_paths(&package_id, &name) {
            let case = format!("{case}, read back {path} after the release");
            assert!(
                read_back(&emulator, &package_id, filter, &case)
                    .await
                    .is_none(),
                "case {case}: expected the released package to be reported by no read"
            );
        }

        // And a second release of the same id is refused as an id that resolves to no
        // package, with the sentence this service states for that condition.
        let refused = delete(&emulator, &package_id).await;
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: expected ValidationException from the second delete, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.body["message"].as_str(),
            Some(PACKAGE_NOT_FOUND),
            "case {case}: expected the sentence for an id that resolves to no package, got {:?}",
            refused.body
        );
    }
}
