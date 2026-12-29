// SPDX-License-Identifier: CC0-1.0

//! The SOURCE version a served `CopyObject` names, end to end.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — the `x-amz-copy-source-version-id` response header — rather than any handler's
//! internals. Each request is sent through the suite that owns the operation it drives, so no
//! call is spelled a second way here.
//!
//! The rule under test, asserted over a SET of source buckets rather than one recorded request:
//! a served copy ALWAYS names the version of the source object it read
//! (`CopyObjectOutput$CopySourceVersionId` — "version ID of the source object that was copied",
//! bound to `x-amz-copy-source-version-id`). The id it names is the one the source bucket minted
//! for that version — "all objects added to the bucket receive a unique version ID"
//! (`PutBucketVersioning`) — and the literal `null` wherever it minted none: the write made while
//! the status was `Suspended` ("all objects added to the bucket receive the version ID null",
//! same documentation) and the object of a bucket whose versioning state has never been set,
//! which has no version ids of its own (recorded behaviour of this operation's own answer, and
//! the same id a PART copy names its source version by — [`super::multipart_part_copy`] pins that
//! half).
//!
//! That is where this member differs from `x-amz-version-id`, which REPORTS the version the
//! answer resolved and so names none at all for a bucket that has no version ids
//! ([`super::null_version_reporting`] pins that rule): the member here is never absent from a
//! served copy.
//!
//! The rows differ along what the rule generalises over: the source bucket's versioning state
//! and the ORDER the states were applied in (never set, suspended from the start, enabled,
//! enabled then suspended, suspended then enabled again), whether the bucket minted an id for the
//! version the copy reads, how many versions the key holds, and whether the copy addresses the
//! source version explicitly with `?versionId=` or takes the key's current one.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::kms_key_references::copy_object;
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_versioning::set_versioning;

/// The response header `CopySourceVersionId` is bound to
/// (`smithy_query(query="operation",operation="CopyObject",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports `CopySourceVersionId: {httpHeader: "x-amz-copy-source-version-id"}`).
const COPY_SOURCE_VERSION_ID_HEADER: &str = "x-amz-copy-source-version-id";

/// The header a write reports the version it created under, which is where a row reads the id
/// its source bucket minted (when it minted one at all).
const VERSION_ID_HEADER: &str = "x-amz-version-id";

/// The id a bucket addresses a version it minted no id for by: "all objects added to the bucket
/// receive the version ID null" (`PutBucketVersioning`).
const NULL_VERSION_ID: &str = "null";

/// The key every row writes its source object at.
const KEY: &str = "sources/subject.bin";

/// The bytes every source object holds: which id a copy names its source by has nothing to do
/// with what the object holds, so one payload serves every row.
const BODY: &[u8] = b"copy-source-version-subject";

/// One row of the source-bucket table: the case, the bucket it stands up, the versioning
/// statuses applied in order BEFORE the last write, the statuses applied after it, how many
/// versions the key holds, and whether the copy addresses the source version explicitly.
struct SourceRow {
    case: &'static str,
    bucket: &'static str,
    before: &'static [&'static str],
    after: &'static [&'static str],
    /// How many writes the row makes at [`KEY`] — more than one so a row can leave the key
    /// holding several versions, of which the copy reads the current one.
    writes: usize,
    /// Whether the copy names the source version with `?versionId=`, rather than taking the
    /// key's current version.
    addressed_explicitly: bool,
}

fn source_rows() -> Vec<SourceRow> {
    vec![
        SourceRow {
            case: "a source bucket whose versioning was never set",
            bucket: "copy-source-version-plain",
            before: &[],
            after: &[],
            writes: 1,
            addressed_explicitly: false,
        },
        SourceRow {
            case: "a source bucket suspended from the start",
            bucket: "copy-source-version-suspended",
            before: &["Suspended"],
            after: &[],
            writes: 1,
            addressed_explicitly: false,
        },
        SourceRow {
            case: "a versioning-enabled source bucket",
            bucket: "copy-source-version-enabled",
            before: &["Enabled"],
            after: &[],
            writes: 1,
            addressed_explicitly: false,
        },
        SourceRow {
            case: "a versioning-enabled source whose key holds several versions",
            bucket: "copy-source-version-stacked",
            before: &["Enabled"],
            after: &[],
            writes: 3,
            addressed_explicitly: false,
        },
        SourceRow {
            case: "a versioning-enabled source addressed by its version id",
            bucket: "copy-source-version-addressed",
            before: &["Enabled"],
            after: &[],
            writes: 1,
            addressed_explicitly: true,
        },
        SourceRow {
            case: "a source bucket enabled and then suspended",
            bucket: "copy-source-version-resuspended",
            before: &["Enabled", "Suspended"],
            after: &[],
            writes: 1,
            addressed_explicitly: false,
        },
        SourceRow {
            case: "a source suspended for the write and enabled again after it",
            bucket: "copy-source-version-reenabled",
            before: &["Suspended"],
            after: &["Enabled"],
            writes: 1,
            addressed_explicitly: false,
        },
    ]
}

/// Stand `row` up and answer the id its source bucket minted for the version the copy will
/// read — `None` for a row whose write minted none, which is every state but `Enabled`.
///
/// The id is read off the WRITE's own answer rather than from the store, so what the copy is
/// asserted against is an id the service itself handed out.
async fn stand_up(router: &MultiServiceRouter, row: &SourceRow) -> Option<String> {
    let case = row.case;
    bucket(router, row.bucket).await;
    for status in row.before {
        set_versioning(router, row.bucket, status).await;
    }
    let mut minted = None;
    for write in 0..row.writes {
        let written = put_object(router, row.bucket, KEY, BODY, &[]).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: write {write} must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
        minted = written.header(VERSION_ID_HEADER);
    }
    for status in row.after {
        set_versioning(router, row.bucket, status).await;
    }
    minted
}

#[tokio::test]
async fn a_served_copy_always_names_the_source_version_it_read() {
    let router = router();
    let destination = "copy-source-version-destination";
    bucket(&router, destination).await;

    for row in source_rows() {
        let case = row.case;
        let minted = stand_up(&router, &row).await;
        // A bucket that is not versioning-enabled mints no id, so its write reports none — and
        // the copy then names that version by the `null` id it is addressed by.
        let expected = minted.clone().unwrap_or_else(|| NULL_VERSION_ID.to_string());
        if row.addressed_explicitly {
            assert!(
                minted.is_some(),
                "case {case:?}: a row that addresses the source version explicitly needs the \
                 bucket to have minted one, got {minted:?}"
            );
        }
        let source = match (row.addressed_explicitly, &minted) {
            (true, Some(version_id)) => {
                format!("/{}/{KEY}?versionId={version_id}", row.bucket)
            }
            _ => format!("/{}/{KEY}", row.bucket),
        };
        let copied: Answer = copy_object(
            &router,
            destination,
            &format!("{}/copied.bin", row.bucket),
            &source,
            &[],
        )
        .await;
        assert_eq!(
            copied.status, 200,
            "case {case:?}: the copy must be served, got {} with body {:?}",
            copied.status,
            text(&copied)
        );
        let named = copied.header(COPY_SOURCE_VERSION_ID_HEADER);
        assert_eq!(
            named.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: the copy must name the source version it read as {expected:?}, got \
             {named:?}"
        );
    }
}

/// RULE, stated as the invariant that makes the member machine-readable: the header is on EVERY
/// served copy, whichever bucket the source is in and whichever bucket the copy writes into — so
/// a client reading copy provenance never has to tell "no source version" from "no header".
///
/// The rows differ along the DESTINATION bucket's own versioning state, which decides
/// `x-amz-version-id` and is what this member must stay independent of.
#[tokio::test]
async fn every_served_copy_carries_the_member_whatever_the_destination_holds() {
    let router = router();
    let source_bucket = "copy-source-version-independent";
    bucket(&router, source_bucket).await;
    let written = put_object(&router, source_bucket, KEY, BODY, &[]).await;
    assert_eq!(
        written.status, 200,
        "the source object must be stored first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (case, destination, statuses) in [
        (
            "a destination whose versioning was never set",
            "copy-destination-plain",
            &[] as &[&str],
        ),
        (
            "a suspended destination",
            "copy-destination-suspended",
            &["Suspended"],
        ),
        (
            "a versioning-enabled destination",
            "copy-destination-enabled",
            &["Enabled"],
        ),
    ] {
        bucket(&router, destination).await;
        for status in statuses {
            set_versioning(&router, destination, status).await;
        }
        let copied = copy_object(
            &router,
            destination,
            "copied.bin",
            &format!("/{source_bucket}/{KEY}"),
            &[],
        )
        .await;
        assert_eq!(
            copied.status, 200,
            "case {case:?}: the copy must be served, got {} with body {:?}",
            copied.status,
            text(&copied)
        );
        let named = copied.header(COPY_SOURCE_VERSION_ID_HEADER);
        assert_eq!(
            named.as_deref(),
            Some(NULL_VERSION_ID),
            "case {case:?}: the source version is named {NULL_VERSION_ID:?} however the \
             destination is versioned, got {named:?}"
        );
    }
}
