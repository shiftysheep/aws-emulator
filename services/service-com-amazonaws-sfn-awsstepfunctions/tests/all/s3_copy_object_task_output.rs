// SPDX-License-Identifier: CC0-1.0

//! The version id a `Task` state's Amazon S3 copy names the version it CREATED by — the other
//! half of the question `tests/all/sdk_task_answer_fidelity.rs` asks of the version the copy
//! was READ from, driven through the same three services on ONE engine and the same harness
//! ([`crate::sdk_task_answer_fidelity::Chain`]), so neither half can drift from the way a
//! client reaches them.
//!
//! The rule under test: a member of the invoked operation's output is reported in the task's
//! result only where the ANSWER carried it, and the version id a copy reports for either side
//! is the id the bucket that holds that version ADDRESSES it by — so `VersionId` ("version ID
//! of the newly created copy", bound to `x-amz-version-id`) is named exactly where the
//! DESTINATION bucket addresses the version the copy created: the unique id it mints while
//! its status is `Enabled` ("All objects added to the bucket receive a unique version ID"),
//! the literal `null` where it carries a versioning status without minting one ("All objects
//! added to the bucket receive the version ID null", both `PutBucketVersioning`), and NO
//! member at all for a destination whose versioning state has never been set, which addresses
//! no version. The two members are independent: each reads its own bucket, so a copy between
//! two buckets with no versioning configuration names neither — the member set a workflow
//! branching on a copy's provenance actually sees.
//!
//! The rows differ along what the rule generalises over: the DESTINATION bucket's versioning
//! state and the ORDER its statuses were applied in (so neither the presence of a
//! configuration nor the first status alone decides what the WRITE receives), crossed with a
//! source bucket that addresses a version and one that does not, which is what holds the two
//! members independent.

use serde_json::{json, Value};

use service_com_amazonaws_s3_amazons3::state::NULL_VERSION_ID;

use crate::sdk_task_answer_fidelity::{
    Chain, SourceVersion, COPY_ANSWER_MEMBERS, SOURCE_BODY, SOURCE_KEY, SOURCE_VERSION_MEMBER,
    VERSION_ID_MEMBER,
};
use crate::state_machine_lifecycle::string;

/// The `Resource` every row's `Task` names.
const COPY_OBJECT_RESOURCE: &str = "arn:aws:states:::aws-sdk:s3:copyObject";

/// One row: the versioning statuses the destination and the source bucket carry, in the order
/// they are applied, and what the copy must then name each version by.
struct Row {
    case: &'static str,
    destination_statuses: &'static [&'static str],
    names_the_copy: SourceVersion,
    source_statuses: &'static [&'static str],
    names_the_source: SourceVersion,
}

/// A copy's result names the version it CREATED exactly where the destination bucket
/// addresses that version by an id, independently of what the source bucket addresses.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_task_names_the_created_version_only_when_the_destination_addresses_one() {
    let rows: &[Row] = &[
        Row {
            // The recorded case's own shape on the destination side: neither bucket carries a
            // versioning configuration, so the result names neither version.
            case: "a destination whose versioning was never set",
            destination_statuses: &[],
            names_the_copy: SourceVersion::Absent,
            source_statuses: &[],
            names_the_source: SourceVersion::Absent,
        },
        Row {
            case: "a destination suspended from the start",
            destination_statuses: &["Suspended"],
            names_the_copy: SourceVersion::Null,
            source_statuses: &[],
            names_the_source: SourceVersion::Absent,
        },
        Row {
            case: "a versioning-enabled destination",
            destination_statuses: &["Enabled"],
            names_the_copy: SourceVersion::Minted,
            source_statuses: &[],
            names_the_source: SourceVersion::Absent,
        },
        Row {
            // The write lands while the bucket is SUSPENDED, so it receives the `null` id
            // however the bucket was configured before it.
            case: "a destination enabled and then suspended",
            destination_statuses: &["Enabled", "Suspended"],
            names_the_copy: SourceVersion::Null,
            source_statuses: &[],
            names_the_source: SourceVersion::Absent,
        },
        Row {
            case: "a destination suspended and then enabled again",
            destination_statuses: &["Suspended", "Enabled"],
            names_the_copy: SourceVersion::Minted,
            source_statuses: &[],
            names_the_source: SourceVersion::Absent,
        },
        Row {
            // The two members are read off two buckets: a versioned SOURCE names the version
            // the copy read without the destination naming one it created.
            case: "a destination whose versioning was never set, out of a versioned source",
            destination_statuses: &[],
            names_the_copy: SourceVersion::Absent,
            source_statuses: &["Enabled"],
            names_the_source: SourceVersion::Minted,
        },
        Row {
            case: "a versioning-enabled destination out of a versioned source",
            destination_statuses: &["Enabled"],
            names_the_copy: SourceVersion::Minted,
            source_statuses: &["Enabled"],
            names_the_source: SourceVersion::Minted,
        },
    ];

    let chain = Chain::new();

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let source = format!("copy-created-version-source-{index}");
        chain.bucket(&source).await;
        for status in row.source_statuses {
            chain.versioning(&source, status).await;
        }
        chain.object(&source, SOURCE_KEY, SOURCE_BODY).await;

        let destination = format!("copy-created-version-target-{index}");
        chain.bucket(&destination).await;
        for status in row.destination_statuses {
            chain.versioning(&destination, status).await;
        }

        let key = format!("copies/created-version-{index}.csv");
        let described = chain
            .ran(
                &format!("created-version-{index}"),
                COPY_OBJECT_RESOURCE,
                &json!({
                    "Bucket": destination,
                    "Key": key,
                    "CopySource": format!("{source}/{SOURCE_KEY}"),
                }),
            )
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the copy to be served, got {described:?}"
        );
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|error| panic!("case {case:?}: expected a result document: {error}"));
        let carried = output.as_object().unwrap_or_else(|| {
            panic!("case {case:?}: expected the operation's own members, got {output}")
        });

        // The member SET the result carries: the copy's own answer members, beside each
        // version id the bucket that holds it addresses it by.
        let mut members: Vec<&str> = carried.keys().map(String::as_str).collect();
        members.sort_unstable();
        let mut expected: Vec<&str> = COPY_ANSWER_MEMBERS.to_vec();
        if row.names_the_copy != SourceVersion::Absent {
            expected.push(VERSION_ID_MEMBER);
        }
        if row.names_the_source != SourceVersion::Absent {
            expected.push(SOURCE_VERSION_MEMBER);
        }
        expected.sort_unstable();
        assert_eq!(
            members, expected,
            "case {case:?}: expected exactly the members {expected:?}, got {members:?} out of \
             {output}"
        );

        // And the id the copy names its own version by, which is the one a read of that
        // version is addressed by.
        let named = carried.get(VERSION_ID_MEMBER).and_then(Value::as_str);
        match row.names_the_copy {
            SourceVersion::Absent => assert_eq!(
                named, None,
                "case {case:?}: a destination that addresses no version names none, got \
                 {named:?}"
            ),
            SourceVersion::Null => assert_eq!(
                named,
                Some(NULL_VERSION_ID),
                "case {case:?}: expected the created version named {NULL_VERSION_ID:?}, got \
                 {named:?}"
            ),
            SourceVersion::Minted => {
                let minted = named.unwrap_or_else(|| {
                    panic!("case {case:?}: expected the id the bucket generated, got {output}")
                });
                assert!(
                    !minted.is_empty() && minted != NULL_VERSION_ID,
                    "case {case:?}: expected an id the bucket generated for the version it \
                     stored, got {minted:?}"
                );
            }
        }
        if let Some(named) = named {
            let addressed = chain
                .read(&destination, &key, &format!("?versionId={named}"))
                .await;
            assert_eq!(
                (addressed.0, addressed.1.as_str()),
                (200, SOURCE_BODY),
                "case {case:?}: expected {named:?} to address the version the copy created, got \
                 {addressed:?}"
            );
        }

        // The copy is an object S3 really holds, whatever the result named: the key's current
        // version carries the source's own bytes.
        let held = chain.read(&destination, &key, "").await;
        assert_eq!(
            (held.0, held.1.as_str()),
            (200, SOURCE_BODY),
            "case {case:?}: expected the copy to hold the source's bytes, got {held:?}"
        );
    }
}
