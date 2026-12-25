// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `CreateSegmentSnapshot` and the reader that serves what it stored
//! (`GetSegmentSnapshot`).
//!
//! The rule under test: a snapshot is the EXPORT of one segment definition's members to the
//! destination the create named, so the create resolves the domain, the definition, the role
//! the export is made under and the destination before it commissions anything — an absent
//! domain or definition is `ResourceNotFoundException` (404), a request leaving out a member
//! the export cannot be made without (`RoleArn`, then `DestinationUri`) is
//! `BadRequestException` (400) naming that member, and so is one whose destination names no
//! Amazon S3 location. A commissioned snapshot is a resource OF its definition, identified by
//! the `SnapshotId` the create minted, which the reader answers with the members the create
//! persisted and the status the clock owes the export; a snapshot id the definition does not
//! hold is 404.
//!
//! The export itself is a write into the account's own object store and the role check a
//! read of this account's IAM, so neither is decided in this assembly: with no Amazon S3
//! mounted, nothing answers the write and the snapshot stays `IN_PROGRESS` — no completion
//! is reported for an export nothing performed. The halves that need those services are
//! pinned in `tests/all/segment_snapshot_export.rs`, which mounts them beside this one.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    DATA_FORMAT_CSV, DATA_FORMAT_JSONL, SEGMENT_SNAPSHOT_IN_PROGRESS,
};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The domain every case below is answered in.
const DOMAIN: &str = "snapshot-domain";

/// The segment definition the snapshots are taken of.
const SEGMENT: &str = "vip";

/// A destination a create names: the bucket this assembly holds nothing of, which is why
/// nothing answers the write here.
const DESTINATION: &str = "s3://segment-exports/out";

/// A role a create names. This assembly mounts no IAM, so nothing answers the trust-policy
/// question and the role establishes nothing either way.
const ROLE: &str = "arn:aws:iam::000000000000:role/segment-export";

/// One row of the round-trip table: the case, the `DataFormat`, the `DestinationUri`, the
/// `RoleArn`, and the `EncryptionKey` the create names when it names one at all.
type SnapshotRow<'a> = (&'a str, &'a str, &'a str, &'a str, Option<&'a str>);

/// One row of the refusal table: the case, the domain and segment the create addresses, the
/// `DestinationUri` and `RoleArn` it carries, and the status, error code and message it must
/// be refused with.
type RefusalRow<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    u16,
    &'a str,
    String,
);

/// `CreateSegmentSnapshot` over the wire:
/// `POST /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots`.
async fn create(emulator: &Emulator, domain: &str, segment: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/segments/{segment}/snapshots"), body)
        .await
}

/// `GetSegmentSnapshot` over the wire:
/// `GET /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots/{SnapshotId}`.
async fn get(emulator: &Emulator, domain: &str, segment: &str, snapshot_id: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/segments/{segment}/snapshots/{snapshot_id}"),
            None,
        )
        .await
}

/// A domain holding one profile and the segment definition `name`, whose criteria hold of
/// every profile carrying an email address at all.
async fn given_segment(emulator: &Emulator, name: &str) {
    emulator.create_domain(DOMAIN, 90).await;
    emulator
        .create_profile(
            DOMAIN,
            json!({ "FirstName": "Ada", "EmailAddress": "ada@example.com" }),
        )
        .await;
    define_segment(emulator, name).await;
}

/// One more segment definition of the same domain, with the criteria above.
async fn define_segment(emulator: &Emulator, name: &str) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{DOMAIN}/segment-definitions/{name}"),
            json!({
                "DisplayName": name,
                "SegmentGroups": {
                    "Include": "ALL",
                    "Groups": [{
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [{ "ProfileAttributes": {
                            "EmailAddress": { "DimensionType": "CONTAINS", "Values": ["@"] },
                        }}],
                    }],
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateSegmentDefinition 200, got {status} {body:?}"
    );
}

/// RULE: a create that resolves to a segment and a destination commissions a snapshot and
/// answers the identifier it minted, which the reader serves with the members the create
/// persisted.
///
/// The rows differ along what the rule generalises over: the `DataFormat` asked for, the
/// shape of the destination (a prefix, the bucket root, a nested prefix), the form of the
/// role (plain, held under a path) and whether the request names an encryption key at all —
/// a role this emulator's IAM holds nothing under establishes nothing, so such a create is
/// served.
///
/// Every row asks for a format this emulator can write, so in this assembly the export is
/// owed and unanswered and the snapshot stays `IN_PROGRESS` however long the case takes; the
/// format with no writer is pinned in the router suite, where the export really runs.
#[tokio::test]
async fn a_commissioned_snapshot_is_read_back_with_what_the_create_persisted() {
    let emulator = Emulator::new();
    given_segment(&emulator, SEGMENT).await;

    let rows: [SnapshotRow<'_>; 4] = [
        ("comma separated rows under a prefix", DATA_FORMAT_CSV, DESTINATION, ROLE, None),
        (
            "json lines under a nested prefix, with a key",
            DATA_FORMAT_JSONL,
            "s3://segment-exports/out/2026/q1",
            ROLE,
            Some("arn:aws:kms:us-east-1:000000000000:key/22222222-3333-4444-5555-666677778888"),
        ),
        (
            "json lines at the bucket root",
            DATA_FORMAT_JSONL,
            "s3://segment-exports",
            ROLE,
            None,
        ),
        (
            "a role held under a path",
            DATA_FORMAT_CSV,
            DESTINATION,
            "arn:aws:iam::000000000000:role/service-role/segment-export",
            None,
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, data_format, destination, role_arn, encryption_key) in rows {
        let mut body = json!({
            "DataFormat": data_format,
            "DestinationUri": destination,
            "RoleArn": role_arn,
        });
        if let Some(key) = encryption_key {
            body["EncryptionKey"] = json!(key);
        }
        let (status, created) = create(&emulator, DOMAIN, SEGMENT, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSegmentSnapshot 200, got {status} {created:?}"
        );
        let snapshot_id = created
            .get("SnapshotId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no SnapshotId in {created:?}"))
            .to_string();
        assert_eq!(
            snapshot_id.len(),
            32,
            "case {case:?}: expected the modelled 32-character id, got {snapshot_id:?}"
        );
        assert!(
            !minted.contains(&snapshot_id),
            "case {case:?}: expected a fresh id, got {snapshot_id:?} twice"
        );
        minted.push(snapshot_id.clone());

        let (status, read) = get(&emulator, DOMAIN, SEGMENT, &snapshot_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentSnapshot 200, got {status} {read:?}"
        );
        let expected = json!({
            "SnapshotId": snapshot_id,
            "DataFormat": data_format,
            "DestinationUri": destination,
            // Nothing answered the export in this assembly, so the snapshot is still owed
            // it: no terminal status and no message are reported for work nothing did.
            "Status": SEGMENT_SNAPSHOT_IN_PROGRESS,
        });
        for (member, value) in expected.as_object().expect("an object") {
            assert_eq!(
                read.get(member),
                Some(value),
                "case {case:?}: expected {member} to be {value:?}, got {read:?}"
            );
        }
        assert_eq!(
            read.get("StatusMessage"),
            None,
            "case {case:?}: expected no status message, got {read:?}"
        );
        assert_eq!(
            read.get("EncryptionKey").and_then(Value::as_str),
            encryption_key,
            "case {case:?}: expected the key the create carried, got {read:?}"
        );
        assert_eq!(
            read.get("RoleArn").and_then(Value::as_str),
            Some(role_arn),
            "case {case:?}: expected the role the create carried, got {read:?}"
        );
    }
}

/// RULE: the destination a snapshot RECORDS is the canonical Amazon S3 location its export is
/// written under, so a `DestinationUri` naming one place in any spelling is read back as that
/// place: a trailing key separator divides a prefix from what goes under it and is no part of
/// the location itself.
///
/// The rows differ along what the rule generalises over: the depth of the path (a prefix, a
/// nested one, the bucket root) and how the request spelled its end (no separator, one, more
/// than one). A client therefore joins the destination it reads back with a key and gets the
/// path the exported object really has.
#[tokio::test]
async fn a_snapshot_records_the_destination_its_export_is_written_under() {
    let emulator = Emulator::new();
    given_segment(&emulator, SEGMENT).await;

    // (case, the `DestinationUri` the create carries, the destination the read must report)
    let rows: [(&str, &str, &str); 6] = [
        (
            "a prefix as the request spelled it",
            "s3://segment-exports/out",
            "s3://segment-exports/out",
        ),
        (
            "the same prefix with a trailing separator",
            "s3://segment-exports/out/",
            "s3://segment-exports/out",
        ),
        (
            "a nested prefix with a trailing separator",
            "s3://segment-exports/out/2026/q1/",
            "s3://segment-exports/out/2026/q1",
        ),
        (
            "a prefix carrying more than one trailing separator",
            "s3://segment-exports/out//",
            "s3://segment-exports/out",
        ),
        ("the bucket root", "s3://segment-exports", "s3://segment-exports"),
        (
            "the bucket root written with a separator",
            "s3://segment-exports/",
            "s3://segment-exports",
        ),
    ];

    for (case, requested, recorded) in rows {
        let (status, created) = create(
            &emulator,
            DOMAIN,
            SEGMENT,
            json!({
                "DataFormat": DATA_FORMAT_JSONL,
                "DestinationUri": requested,
                "RoleArn": ROLE,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSegmentSnapshot 200, got {status} {created:?}"
        );
        let snapshot_id = created
            .get("SnapshotId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no SnapshotId in {created:?}"))
            .to_string();

        let (status, read) = get(&emulator, DOMAIN, SEGMENT, &snapshot_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentSnapshot 200, got {status} {read:?}"
        );
        assert_eq!(
            read.get("DestinationUri").and_then(Value::as_str),
            Some(recorded),
            "case {case:?}: expected the destination {recorded:?} the export is written \
             under, got {read:?}"
        );
    }
}

/// RULE: the create resolves every resource and value it is handed before it commissions
/// anything — an absent domain or segment definition is `ResourceNotFoundException` (404),
/// a request leaving out a member the export cannot be made without is `BadRequestException`
/// (400) naming that member, and so is one whose destination names no Amazon S3 location.
///
/// The rows differ along what the rule generalises over: which resource is missing, which
/// required member is left out (and which one is reported when both are), and which way the
/// destination fails to name a place (another scheme, a name S3 holds no bucket under, empty
/// of a bucket, no location at all).
#[tokio::test]
async fn a_create_that_cannot_be_carried_out_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    given_segment(&emulator, SEGMENT).await;

    let rows: [RefusalRow<'_>; 10] = [
        (
            "a domain this emulator does not hold",
            "absent-domain",
            SEGMENT,
            Some(DESTINATION),
            Some(ROLE),
            404,
            "ResourceNotFoundException",
            "Domain absent-domain is not found".to_string(),
        ),
        (
            "a definition the domain does not hold",
            DOMAIN,
            "absent-segment",
            Some(DESTINATION),
            Some(ROLE),
            404,
            "ResourceNotFoundException",
            "Segment definition with name absent-segment not found".to_string(),
        ),
        (
            "no role at all",
            DOMAIN,
            SEGMENT,
            Some(DESTINATION),
            None,
            400,
            "BadRequestException",
            "RoleArn is required parameter".to_string(),
        ),
        (
            "no destination at all",
            DOMAIN,
            SEGMENT,
            None,
            Some(ROLE),
            400,
            "BadRequestException",
            "DestinationUri is required parameter".to_string(),
        ),
        (
            // Both are required, and the role is the one the create resolves first, so that
            // is the member the refusal names.
            "neither the role nor the destination",
            DOMAIN,
            SEGMENT,
            None,
            None,
            400,
            "BadRequestException",
            "RoleArn is required parameter".to_string(),
        ),
        (
            "a destination written with another scheme",
            DOMAIN,
            SEGMENT,
            Some("https://segment-exports/out"),
            Some(ROLE),
            400,
            "BadRequestException",
            "DestinationUri https://segment-exports/out is not a valid Amazon S3 location"
                .to_string(),
        ),
        (
            "a destination whose authority Amazon S3 holds no bucket under",
            DOMAIN,
            SEGMENT,
            Some("s3://Segment_Exports/out"),
            Some(ROLE),
            400,
            "BadRequestException",
            "DestinationUri s3://Segment_Exports/out is not a valid Amazon S3 location"
                .to_string(),
        ),
        (
            "a destination carrying no bucket",
            DOMAIN,
            SEGMENT,
            Some("s3:///out"),
            Some(ROLE),
            400,
            "BadRequestException",
            "DestinationUri s3:///out is not a valid Amazon S3 location".to_string(),
        ),
        (
            "a destination that is no location at all",
            DOMAIN,
            SEGMENT,
            Some("out"),
            Some(ROLE),
            400,
            "BadRequestException",
            "DestinationUri out is not a valid Amazon S3 location".to_string(),
        ),
        (
            // The resources are resolved before the members are, so an absent definition is
            // reported even when the request also leaves a required member out.
            "a definition the domain does not hold and no role either",
            DOMAIN,
            "absent-segment",
            None,
            None,
            404,
            "ResourceNotFoundException",
            "Segment definition with name absent-segment not found".to_string(),
        ),
    ];

    for (case, domain, segment, destination, role_arn, status_expected, code, message) in rows {
        let mut body = json!({ "DataFormat": DATA_FORMAT_CSV });
        if let Some(destination) = destination {
            body["DestinationUri"] = json!(destination);
        }
        if let Some(role_arn) = role_arn {
            body["RoleArn"] = json!(role_arn);
        }
        let (status, refused) = create(&emulator, domain, segment, body).await;
        assert_eq!(
            status, status_expected,
            "case {case:?}: expected {status_expected}, got {status} {refused:?}"
        );
        assert!(
            error_code(&refused).ends_with(code),
            "case {case:?}: expected {code}, got {:?}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            error_message(&refused)
        );
    }
}

/// RULE: a snapshot is reachable only under the segment definition it was taken of and the
/// domain that definition belongs to; anything else the read is addressed with is a resource
/// that does not exist.
#[tokio::test]
async fn a_snapshot_is_read_only_under_the_segment_it_was_taken_of() {
    let emulator = Emulator::new();
    given_segment(&emulator, SEGMENT).await;
    // A second definition of the same domain, so a snapshot of one is asked for under the
    // other.
    define_segment(&emulator, "churn-risk").await;

    let (status, created) = create(
        &emulator,
        DOMAIN,
        SEGMENT,
        json!({
            "DataFormat": DATA_FORMAT_CSV,
            "DestinationUri": DESTINATION,
            "RoleArn": ROLE,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateSegmentSnapshot 200, got {status} {created:?}"
    );
    let snapshot_id = created
        .get("SnapshotId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: no SnapshotId in {created:?}"))
        .to_string();

    let absent_id = "ffffffffffffffffffffffffffffffff";
    let rows: [(&str, &str, &str, &str, String); 5] = [
        (
            "the snapshot under its own segment",
            DOMAIN,
            SEGMENT,
            &snapshot_id,
            String::new(),
        ),
        (
            "the same snapshot under another segment of the domain",
            DOMAIN,
            "churn-risk",
            &snapshot_id,
            format!("Segment snapshot {snapshot_id} not found"),
        ),
        (
            "an id no create minted",
            DOMAIN,
            SEGMENT,
            absent_id,
            format!("Segment snapshot {absent_id} not found"),
        ),
        (
            "a segment definition the domain does not hold",
            DOMAIN,
            "absent-segment",
            &snapshot_id,
            "Segment definition with name absent-segment not found".to_string(),
        ),
        (
            "a domain this emulator does not hold",
            "absent-domain",
            SEGMENT,
            &snapshot_id,
            "Domain absent-domain is not found".to_string(),
        ),
    ];

    for (case, domain, segment, id, message) in rows {
        let (status, body) = get(&emulator, domain, segment, id).await;
        if message.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            error_message(&body)
        );
    }
}
