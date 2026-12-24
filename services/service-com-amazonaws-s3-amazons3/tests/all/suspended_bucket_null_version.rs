// SPDX-License-Identifier: CC0-1.0

//! The ONE null version a key keeps while a bucket's versioning status moves, end to end.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and versioning suites in this crate own), so what is pinned is the wire
//! behaviour: the version ids a write reports and the entries a version listing carries.
//!
//! The rule under test, asserted over a SET of transition paths rather than one call: a bucket
//! that is not versioning-enabled gives every object it stores "the version ID null"
//! (`PutBucketVersioning`, *Suspended*), and a key holds at most ONE such version — a write
//! made while the status is suspended (or while the bucket has no status at all) DISPLACES the
//! null version the key already held, wherever in the key's history it sits, while every
//! version minted while versioning was enabled stays. A second `null` entry is a version no
//! address resolves to: a client reconciling a key's versions sees an object version that does
//! not exist.
//!
//! The rows differ along the path the bucket's status takes before the second null write (no
//! status then suspended, enabled then suspended, and the same with a minted version in
//! between), along how many enabled-era versions stand in front of the null one, and along
//! whether the null version is displaced by a WRITE or by a DELETE.

use std::collections::BTreeSet;

use service_com_amazonaws_s3_amazons3::state::NULL_VERSION_ID;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::router;
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_versioning::{
    delete_object, list_object_versions, set_versioning, version_listing_of, VersionListing,
};

/// The key every row of this suite writes.
const KEY: &str = "reconciled.bin";

/// The version ids the bucket reports for `KEY`, newest first, as a client reading the listing
/// sees them.
async fn listed_versions(router: &MultiServiceRouter, name: &str, case: &str) -> Vec<String> {
    let answer = list_object_versions(router, name, "").await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: the version listing must be served, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
    version_listing_of(&answer)
        .entries()
        .into_iter()
        .map(|(_, version_id)| version_id)
        .collect()
}

/// Write `body` to [`KEY`], answering the version id the store reported for it — the empty
/// string for a write the bucket gave no id, which is the null version.
async fn write(router: &MultiServiceRouter, name: &str, case: &str, body: &[u8]) -> String {
    let written = put_object(router, name, KEY, body, &[]).await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    written.header("x-amz-version-id").unwrap_or_default()
}

#[tokio::test]
async fn a_key_keeps_one_null_version_however_its_bucket_changed_status() {
    let router = router();

    // (case, the statuses the bucket takes between the two null writes, how many minted
    // versions stand between them)
    let rows: [(&str, &[&str], usize); 4] = [
        ("no versioning status at all", &[], 0),
        ("suspended from the start", &["Suspended"], 0),
        (
            "enabled and then suspended, one minted version between",
            &["Enabled", "Suspended"],
            1,
        ),
        (
            "enabled and then suspended, three minted versions between",
            &["Enabled", "Suspended"],
            3,
        ),
    ];

    for (index, (case, statuses, minted_between)) in rows.iter().enumerate() {
        let name = format!("null-version-transition-{index}");
        bucket(&router, &name).await;

        // The first null version: a write made while the bucket is not versioning-enabled.
        let first = write(&router, &name, case, b"the first null version").await;
        assert_eq!(
            first,
            String::new(),
            "case {case:?}: a bucket that is not versioning-enabled mints no id, got {first:?}"
        );

        // Then the statuses the row names, with the minted versions it asks for written while
        // the status is Enabled.
        let mut minted: Vec<String> = Vec::new();
        for status in *statuses {
            set_versioning(&router, &name, status).await;
            if *status == "Enabled" {
                for round in 0..*minted_between {
                    let id = write(
                        &router,
                        &name,
                        case,
                        format!("minted version {round}").as_bytes(),
                    )
                    .await;
                    assert_ne!(
                        id,
                        String::new(),
                        "case {case:?}: a versioning-enabled bucket mints an id for every write"
                    );
                    minted.push(id);
                }
            }
        }

        // And the second null write, which displaces the first null version rather than adding
        // a second one beside it.
        let second = write(&router, &name, case, b"the second null version").await;
        assert_eq!(
            second,
            String::new(),
            "case {case:?}: a bucket that is not versioning-enabled mints no id, got {second:?}"
        );

        let listed = listed_versions(&router, &name, case).await;
        let nulls = listed
            .iter()
            .filter(|version_id| *version_id == NULL_VERSION_ID)
            .count();
        assert_eq!(
            nulls, 1,
            "case {case:?}: the key keeps exactly one null version, got {listed:?}"
        );
        // Every version minted while versioning was enabled is still there, and nothing else is.
        let mut expected: BTreeSet<String> = minted.iter().cloned().collect();
        expected.insert(NULL_VERSION_ID.to_string());
        let reported: BTreeSet<String> = listed.iter().cloned().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the minted versions beside the one null version, got \
             {listed:?}"
        );
        // The null version is the CURRENT one: the write that displaced it was the last.
        assert_eq!(
            listed.first().map(String::as_str),
            Some(NULL_VERSION_ID),
            "case {case:?}: the latest write is the current version, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_in_a_suspended_bucket_leaves_one_null_entry_for_the_key() {
    let router = router();
    let name = "null-version-displaced-by-a-delete";
    bucket(&router, name).await;

    // A null version, a minted version in front of it, and then a delete made while the status
    // is suspended: "a DELETE request ... removes the null version (if there is one) and inserts
    // a delete marker with version ID null" (`PutBucketVersioning`, *Suspended*).
    let case = "a delete displaces the null version";
    write(&router, name, case, b"the null version").await;
    set_versioning(&router, name, "Enabled").await;
    let minted = write(&router, name, case, b"a minted version").await;
    set_versioning(&router, name, "Suspended").await;
    let deleted = delete_object(&router, name, KEY, "").await;
    assert_eq!(
        deleted.status, 204,
        "case {case:?}: the delete must be served, got {} with body {:?}",
        deleted.status,
        text(&deleted)
    );

    let answer = list_object_versions(&router, name, "").await;
    let listing = version_listing_of(&answer);
    let listed = listing.entries();
    let nulls = listed
        .iter()
        .filter(|(_, version_id)| version_id == NULL_VERSION_ID)
        .count();
    assert_eq!(
        nulls, 1,
        "case {case:?}: the key keeps exactly one null entry, got {listed:?}"
    );
    let entry = listing
        .entry_for(NULL_VERSION_ID)
        .unwrap_or_else(|| panic!("case {case:?}: the null entry must be listed, got {listed:?}"));
    assert_eq!(
        VersionListing::entry(&entry, "IsLatest"),
        "true",
        "case {case:?}: the delete marker it laid is the current version, got {listed:?}"
    );
    assert!(
        listed
            .iter()
            .any(|(_, version_id)| *version_id == minted),
        "case {case:?}: the version minted while versioning was enabled stays, got {listed:?}"
    );
}
