// SPDX-License-Identifier: CC0-1.0

//! WHICH part of an unresolvable SSE-KMS key reference the relayed refusal names.
//!
//! The rule under test: a KMS key ARN addresses ONE key at ONE endpoint — the partition, the
//! service namespace and the Region its own fields carry — so a reference naming any of those
//! other than the endpoint the request reached names no key here WHATEVER its `key/` segment
//! says, and the refusal names that FIELD. Only a reference addressed to THIS endpoint is
//! reported by what its segment carries: the key id alone when that segment is in no form KMS
//! issues an id in, and the key ARN itself when the segment IS such a form but no key of this
//! endpoint has it. The ARN's own fields are therefore read BEFORE its resource, in the order
//! they appear — which is the order KMS itself reads them in — so the rejected key reference
//! never appears in a refusal about the endpoint the ARN points at.
//!
//! The forms KMS issues a key id in are the hyphenated 8-4-4-4-12 hexadecimal text of a UUID
//! ("Key ID: 1234abcd-12ab-34cd-56ef-1234567890ab",
//! `smithy_query(query="doc",shape="TagResourceRequest",member="KeyId",
//! model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
//! and `mrk-` before 32 hexadecimal characters ("mrk-1234abcd12ab34cd56ef1234567890ab",
//! `smithy_query(query="doc",shape="ReplicateKeyRequest",member="KeyId",
//! model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`);
//! a segment in neither names no key KMS ever held.
//!
//! Both halves of this service that resolve an SSE-KMS key against KMS are driven over the same
//! rows — the RE-ENCRYPTION of an object S3 already holds (`UpdateObjectEncryption`) and a fresh
//! WRITE that asks for SSE-KMS (`PutObject`) — because they resolve their key through one seam,
//! and a refusal that named the field for one and the segment for the other would be two rules.
//!
//! Every key, bucket and object here is made with KMS's and S3's own operations over one shared
//! engine: nothing reaches into a store to plant a key.

use super::kms_key_references::{created_key, kms_arn, router_with_kms, REGION};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_encryption_update::{head_object, payload, update_object_encryption};

/// The code and status S3 answers with when the KMS call behind an SSE-KMS write or
/// re-encryption fails inside KMS: the KMS exception's name qualified by the service that
/// raised it. Recorded behaviour — the s3 model binds no error shape for the relay.
const KMS_NOT_FOUND_CODE: &str = "KMS.NotFoundException";

/// The `ServerSideEncryption` value a write asking for SSE-KMS sends, and the one an object
/// written with no encryption headers carries
/// (`smithy_query(query="shape",shape="ServerSideEncryption")` publishes both).
const SSE_KMS: &str = "aws:kms";
/// See [`SSE_KMS`].
const SSE_S3: &str = "AES256";

/// The header a fresh write names its KMS key in (`PutObjectRequest$SSEKMSKeyId`).
const KMS_KEY_ID_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The longest `KMSKeyArn` the re-encryption payload admits: `@length(20, 2048)` on the member's
/// target (`smithy_query(query="shape",shape="SSEKMSEncryption")`). A row at that bound is what
/// pins the rule for a segment far longer than any id KMS issues.
const MAX_KEY_ARN_LENGTH: usize = 2048;

/// KMS's own sentence for an ARN that cannot be served at the endpoint the request reached,
/// naming the FIELD of it that points elsewhere.
fn invalid_arn(field: &str) -> String {
    format!("Invalid arn {field}")
}

/// KMS's own sentence, as S3 relays it, for a key ARN OF THIS ENDPOINT whose `key/` segment is
/// in no form KMS issues an id in: the segment alone, with nothing of the ARN around it.
fn invalid_key_id(key_id: &str) -> String {
    format!("Invalid keyId {key_id}")
}

/// KMS's own sentence for a key this endpoint could have held but has no key for: the key named
/// by the ARN the request gave.
fn key_does_not_exist(key_arn: &str) -> String {
    format!("Key '{key_arn}' does not exist")
}

/// A key ARN of this account at ANOTHER endpoint — another partition, another Region, or both.
///
/// The sibling helper names this endpoint's own ARNs (`super::kms_key_references::kms_arn`); this
/// one is what writes the ARNs whose FIELDS point away from it, which is what the rows vary.
fn key_arn_at(partition: &str, region: &str, key_id: &str) -> String {
    format!(
        "arn:{partition}:kms:{region}:{}:key/{key_id}",
        engine::emulator_account_id()
    )
}

/// A `key/` segment of nothing but zeros, as long as the endpoint `partition`/`region` leaves
/// room for inside [`MAX_KEY_ARN_LENGTH`]: a reference at the member's published maximum, whose
/// segment is far past any id KMS issues.
fn longest_segment_at(partition: &str, region: &str) -> String {
    let around = key_arn_at(partition, region, "").len();
    "0".repeat(MAX_KEY_ARN_LENGTH - around)
}

/// One row: the case, the key ARN the call names, the sentence the refusal must carry, and the
/// value the refusal must NOT carry (the rejected segment, for a row the field is named for).
struct Row {
    case: String,
    target: String,
    message: String,
    withheld: Option<String>,
}

/// The table: every row is inside the payload member's published pattern
/// (`^arn:aws[a-zA-Z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key/[a-zA-Z0-9-]+$`,
/// `smithy_query(query="shape",shape="SSEKMSEncryption")`) and names this account, so neither
/// the ARN-format refusal nor the ownership one is what is under test. The rows differ along
/// WHICH field points away from the endpoint (none, the Region, the partition, or both at once)
/// and along what the `key/` segment carries (a word in no issued form, the multi-Region prefix
/// with too few characters, a maximal run of zeros, and an id KMS could have issued).
fn rows(held_segment: &str) -> Vec<Row> {
    let unissued = "not-a-key-id";
    let also_unissued = "mrk-0f1e2d3c";
    let unminted = "4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f9";
    let longest_here = longest_segment_at("aws", REGION);
    let longest_elsewhere = longest_segment_at("aws", "eu-west-1");
    vec![
        Row {
            case: "this endpoint's own ARN, a segment in no issued form".to_string(),
            target: kms_arn(&format!("key/{unissued}")),
            message: invalid_key_id(unissued),
            withheld: None,
        },
        Row {
            case: "this endpoint's own ARN, the multi-Region prefix before too few characters"
                .to_string(),
            target: kms_arn(&format!("key/{also_unissued}")),
            message: invalid_key_id(also_unissued),
            withheld: None,
        },
        Row {
            case: "this endpoint's own ARN at the member's maximum length".to_string(),
            target: kms_arn(&format!("key/{longest_here}")),
            message: invalid_key_id(&longest_here),
            withheld: None,
        },
        Row {
            case: "this endpoint's own ARN, an id KMS could have issued that no key has"
                .to_string(),
            target: kms_arn(&format!("key/{unminted}")),
            message: key_does_not_exist(&kms_arn(&format!("key/{unminted}"))),
            withheld: None,
        },
        Row {
            case: "another Region, the same unissued segment".to_string(),
            target: key_arn_at("aws", "eu-west-1", unissued),
            message: invalid_arn("eu-west-1"),
            withheld: Some(unissued.to_string()),
        },
        Row {
            case: "another Region, at the member's maximum length".to_string(),
            target: key_arn_at("aws", "eu-west-1", &longest_elsewhere),
            message: invalid_arn("eu-west-1"),
            withheld: Some(longest_elsewhere),
        },
        Row {
            case: "a second other Region, so nothing is keyed to one Region".to_string(),
            target: key_arn_at("aws", "ap-southeast-2", also_unissued),
            message: invalid_arn("ap-southeast-2"),
            withheld: Some(also_unissued.to_string()),
        },
        Row {
            case: "another Region, an id KMS could have issued".to_string(),
            target: key_arn_at("aws", "eu-west-1", unminted),
            message: invalid_arn("eu-west-1"),
            withheld: Some(unminted.to_string()),
        },
        Row {
            case: "another Region, the id of the key this endpoint really holds".to_string(),
            target: key_arn_at("aws", "eu-west-1", held_segment),
            message: invalid_arn("eu-west-1"),
            withheld: None,
        },
        Row {
            case: "another partition, an unissued segment".to_string(),
            target: key_arn_at("aws-cn", REGION, unissued),
            message: invalid_arn("aws-cn"),
            withheld: Some(unissued.to_string()),
        },
        Row {
            // Partition AND Region both point away: the partition is the first field of the
            // address, so it is the one the refusal names.
            case: "another partition and another Region at once".to_string(),
            target: key_arn_at("aws-us-gov", "us-gov-west-1", also_unissued),
            message: invalid_arn("aws-us-gov"),
            withheld: Some(also_unissued.to_string()),
        },
    ]
}

/// Every assertion a relayed refusal must satisfy: the class, the sentence, and the absence of
/// the rejected segment from a refusal that is about the endpoint rather than the key.
fn assert_relayed(row: &Row, operation: &str, answer: &super::bucket_lifecycle::Answer) {
    let case = &row.case;
    assert_eq!(
        answer.status, 400,
        "case {case:?} on {operation}: a relayed KMS failure is HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        KMS_NOT_FOUND_CODE,
        "case {case:?} on {operation}: expected {KMS_NOT_FOUND_CODE:?}, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        row.message,
        "case {case:?} on {operation}: expected {:?}, got {:?}",
        row.message,
        answer.error_message()
    );
    if let Some(withheld) = &row.withheld {
        assert!(
            !answer.error_message().contains(withheld.as_str()),
            "case {case:?} on {operation}: a refusal naming the endpoint field must not carry \
             the rejected segment, got {:?}",
            answer.error_message()
        );
    }
}

#[tokio::test]
async fn a_re_encryption_names_the_endpoint_field_before_the_key_segment() {
    let router = router_with_kms();
    let name = "encryption-update-endpoint-fields";
    bucket(&router, name).await;
    let object_key = "subject.bin";
    let stored = put_object(&router, name, object_key, b"held", &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object to re-encrypt must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // A key this endpoint really holds: its own id is one row's segment (that same key written
    // at another endpoint), and the ARN as this endpoint holds it is the served control below.
    let (held_id, held) = created_key(&router, "encryption-update-endpoint-fields").await;

    for row in rows(&held_id) {
        let answer =
            update_object_encryption(&router, name, object_key, "", &payload(&row.target, None))
                .await;
        assert_relayed(&row, "UpdateObjectEncryption", &answer);

        // Nothing was re-encrypted: the object still carries what it was stored with.
        let read = head_object(&router, name, object_key).await;
        assert_eq!(
            read.header("x-amz-server-side-encryption").as_deref(),
            Some(SSE_S3),
            "case {:?}: a refused update must leave the object's encryption alone, got {:?}",
            row.case,
            read.header("x-amz-server-side-encryption")
        );
    }

    // The same call naming that key as THIS endpoint holds it is served, so every row above
    // failed on the field or the segment under test and not on the harness.
    let served =
        update_object_encryption(&router, name, object_key, "", &payload(&held, None)).await;
    assert_eq!(
        served.status, 200,
        "the key this endpoint holds must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
}

#[tokio::test]
async fn a_fresh_sse_kms_write_names_the_endpoint_field_before_the_key_segment() {
    let router = router_with_kms();
    let name = "encryption-write-endpoint-fields";
    bucket(&router, name).await;
    let (held_id, held) = created_key(&router, "encryption-write-endpoint-fields").await;

    for (index, row) in rows(&held_id).iter().enumerate() {
        let object_key = format!("written/{index}.bin");
        let written = put_object(
            &router,
            name,
            &object_key,
            b"bytes",
            &[
                ("x-amz-server-side-encryption", SSE_KMS),
                (KMS_KEY_ID_HEADER, row.target.as_str()),
            ],
        )
        .await;
        assert_relayed(row, "PutObject", &written);

        // Nothing was stored: a refused write leaves the key empty.
        let read = get_object(&router, name, &object_key, "", &[]).await;
        assert_eq!(
            read.status,
            404,
            "case {:?}: a refused write stores nothing, so the read must answer 404, got {} with \
             body {:?}",
            row.case,
            read.status,
            text(&read)
        );
    }

    // The control, as above: that same key named at the endpoint that holds it is written.
    let object_key = "written/held.bin";
    let written = put_object(
        &router,
        name,
        object_key,
        b"bytes",
        &[
            ("x-amz-server-side-encryption", SSE_KMS),
            (KMS_KEY_ID_HEADER, held.as_str()),
        ],
    )
    .await;
    assert_eq!(
        written.status, 200,
        "the key this endpoint holds must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let read = get_object(&router, name, object_key, "", &[]).await;
    assert_eq!(
        read.header(KMS_KEY_ID_HEADER).as_deref(),
        Some(held.as_str()),
        "the stored object must report the key it was encrypted under, got {:?}",
        read.header(KMS_KEY_ID_HEADER)
    );
}
