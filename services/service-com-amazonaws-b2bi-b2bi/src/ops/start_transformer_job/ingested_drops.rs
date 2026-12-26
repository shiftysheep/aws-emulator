// SPDX-License-Identifier: CC0-1.0

//! What a file DROPPED in a capability's input location produces, over the class of drops a
//! partner makes.
//!
//! The rule asserted here: an object written under `<inputLocation key>/<tradingPartnerId>/`
//! of a capability a partnership trades under is taken in by itself — transformed by the
//! transformer that capability names, written under that partner's own prefix inside the
//! capability's `outputLocation`, acknowledged with the X12 documents the partnership asks
//! for, and announced on the account's default event bus naming the transformer AND the
//! partnership — while an object written anywhere else under that bucket is no drop of that
//! partnership's and produces nothing.
//!
//! The rows differ along what the rule generalises over: HOW MANY transaction sets the
//! dropped file holds and whether the capability's transformer splits them into one document
//! each, whether the file is an interchange at all, and whether the object is under the
//! partner's own prefix. Nothing here starts a job through the API: the only thing a row does
//! is write an object and read what came of it.
//!
//! The emulator, the request helpers and the queue the rule delivers to are the ones the job
//! announcement table already builds ([`super::job_events`]), so a drop travels the same real
//! bus to the same real queue.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::job_events::{
    b2bi, collect, emulator, events, given_queue, send, ACKNOWLEDGEMENT_COMPLETED, DETAIL_ACK_KEY,
    DETAIL_ACK_X12_TYPE, DETAIL_FAILURE_CODE, DETAIL_INPUT_FILE, DETAIL_INPUT_KEY, DETAIL_JOB_ID,
    DETAIL_OUTPUT_KEY, DETAIL_SPLIT, DETAIL_VALIDATION_STATUS, EVENT_SOURCE, ONE_TRANSACTION,
    REGION, TA1, TRANSFORMATION_COMPLETED, TRANSFORMATION_FAILED, UNPARSEABLE, X12_997,
};

/// The bucket a partner drops into, and the two prefixes the capability names.
const BUCKET: &str = "b2bi-dropped-files";
const INPUT_PREFIX: &str = "inbox";
const OUTPUT_PREFIX: &str = "outbox";

/// An X12 interchange batching TWO 850 transaction sets, each carrying its own order.
const TWO_ORDERS: &str = "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       \
                          *240101*1200*U*00401*000000010*0*P*>~\
                          GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000010*X*004010~\
                          ST*850*0001~BEG*00*SA*PO-5512-1**20240101~SE*3*0001~\
                          ST*850*0002~BEG*00*SA*PO-5512-2**20240101~SE*3*0002~\
                          GE*2*000000010~IEA*1*000000010~";

/// How the two capabilities below are configured: one splits the interchange into one
/// document per transaction set, the other transforms it whole.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capability {
    Splitting,
    Whole,
}

/// One row: the file a partner drops, under which capability, and what the drop must produce.
struct Row {
    case: &'static str,
    /// Names the dropped object.
    name: &'static str,
    content: &'static str,
    capability: Capability,
    /// Whether the object is dropped under the partner's own prefix. An object outside it is
    /// no drop of that partnership's.
    for_the_partner: bool,
    /// How many documents the drop is transformed into, each announced as a completion.
    completions: usize,
    /// Whether the drop announces a failure instead.
    failure: bool,
    /// The acknowledgment documents the drop must be answered with.
    acknowledged: &'static [&'static str],
    /// The orders each transformed document must hold, one entry per completion.
    orders: &'static [&'static str],
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "two orders batched in one interchange, split by transaction set",
        name: "batch-5512-1.edi",
        content: TWO_ORDERS,
        capability: Capability::Splitting,
        for_the_partner: true,
        completions: 2,
        failure: false,
        acknowledged: &[X12_997, TA1],
        orders: &["PO-5512-1", "PO-5512-2"],
    },
    Row {
        case: "one order transformed as the whole file",
        name: "single-order.edi",
        content: ONE_TRANSACTION,
        capability: Capability::Whole,
        for_the_partner: true,
        completions: 1,
        failure: false,
        acknowledged: &[X12_997, TA1],
        orders: &["PO-1"],
    },
    Row {
        case: "a dropped file that holds no interchange",
        name: "not-an-interchange.edi",
        content: UNPARSEABLE,
        capability: Capability::Whole,
        for_the_partner: true,
        completions: 0,
        failure: true,
        acknowledged: &[],
        orders: &[],
    },
    Row {
        case: "an object outside the partner's own prefix",
        name: "outside.edi",
        content: ONE_TRANSACTION,
        capability: Capability::Splitting,
        for_the_partner: false,
        completions: 0,
        failure: false,
        acknowledged: &[],
        orders: &[],
    },
];

/// One capability a partnership trades under, as this suite created it.
struct Traded {
    transformer_id: String,
    transformer_arn: String,
    partnership_arn: String,
    trading_partner_id: String,
}

/// Create the transformer, capability and partnership of one configuration, and answer what
/// a drop under it is announced with.
async fn given_traded_capability(
    router: &MultiServiceRouter,
    profile_id: &str,
    name: &str,
    split: bool,
) -> Traded {
    let case = name;
    let mut input_conversion = json!({
        "fromFormat": "X12",
        "formatOptions": { "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" } }
    });
    if split {
        input_conversion["advancedOptions"] =
            json!({ "x12": { "splitOptions": { "splitBy": "TRANSACTION" } } });
    }
    let transformer = b2bi(
        router,
        case,
        "CreateTransformer",
        json!({ "name": name, "inputConversion": input_conversion }),
    )
    .await;
    let transformer_id = transformer["transformerId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a transformerId, got {transformer}"))
        .to_string();
    b2bi(
        router,
        case,
        "UpdateTransformer",
        json!({ "transformerId": &transformer_id, "status": "active" }),
    )
    .await;
    let capability = b2bi(
        router,
        case,
        "CreateCapability",
        json!({
            "name": name,
            "type": "edi",
            "configuration": { "edi": {
                "capabilityDirection": "INBOUND",
                "type": { "x12Details": { "transactionSet": "X12_850", "version": "VERSION_4010" } },
                "inputLocation": { "bucketName": BUCKET, "key": INPUT_PREFIX },
                "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX },
                "transformerId": &transformer_id
            } }
        }),
    )
    .await;
    let partnership = b2bi(
        router,
        case,
        "CreatePartnership",
        json!({
            "profileId": profile_id,
            "name": name,
            "email": format!("{name}@example.com"),
            "capabilities": [capability["capabilityId"].clone()],
        }),
    )
    .await;
    Traded {
        transformer_arn: transformer["transformerArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a transformerArn, got {transformer}"))
            .to_string(),
        transformer_id,
        partnership_arn: partnership["partnershipArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a partnershipArn, got {partnership}"))
            .to_string(),
        trading_partner_id: partnership["tradingPartnerId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a tradingPartnerId, got {partnership}")
            })
            .to_string(),
    }
}

/// The body of the object at `key`, which must be stored.
async fn stored_object(router: &MultiServiceRouter, case: &str, key: &str) -> String {
    let (status, held) = send(
        router,
        "s3",
        "GET",
        &format!("/{BUCKET}/{key}"),
        &[],
        Vec::new(),
    )
    .await;
    let body = String::from_utf8_lossy(&held).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: the object {key:?} must be stored, got {status} {body}"
    );
    body
}

/// Every file a partner drops is taken in, transformed and announced; nothing else is.
#[tokio::test]
async fn a_dropped_file_is_taken_in_transformed_and_announced() {
    let router = emulator();
    let (status, body) = send(
        &router,
        "s3",
        "PUT",
        &format!("/{BUCKET}"),
        &[],
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup: the bucket must be created, got {status} {}",
        String::from_utf8_lossy(&body)
    );
    let profile = b2bi(
        &router,
        "setup",
        "CreateProfile",
        json!({
            "name": "dropped-files",
            "phone": "555-555-0100",
            "businessName": "Dropped Files Corp",
            "logging": "DISABLED"
        }),
    )
    .await;
    let profile_id = profile["profileId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a profileId, got {profile}"))
        .to_string();

    // The rule every drop's announcement is read off, created BEFORE any object is dropped.
    let (url, queue_arn) = given_queue(&router, "setup", "dropped-files-queue").await;
    events(
        &router,
        "setup",
        "PutRule",
        json!({
            "Name": "dropped-files-rule",
            "EventBusName": "default",
            "EventPattern": json!({ "source": [EVENT_SOURCE] }).to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    events(
        &router,
        "setup",
        "PutTargets",
        json!({
            "Rule": "dropped-files-rule",
            "EventBusName": "default",
            "Targets": [{ "Id": "queue", "Arn": queue_arn }],
        }),
    )
    .await;

    let splitting = given_traded_capability(&router, &profile_id, "splitting", true).await;
    let whole = given_traded_capability(&router, &profile_id, "whole", false).await;
    let traded = |capability: Capability| match capability {
        Capability::Splitting => &splitting,
        Capability::Whole => &whole,
    };
    // Where each row's object goes: under the partner's own prefix, or beside it.
    let dropped_at = |row: &Row| {
        if row.for_the_partner {
            format!(
                "{INPUT_PREFIX}/{}/{}",
                traded(row.capability).trading_partner_id,
                row.name
            )
        } else {
            format!("{INPUT_PREFIX}/{}", row.name)
        }
    };

    // The object OUTSIDE the partner's prefix is written FIRST, so every look that took the
    // drops below in had already listed it.
    let mut wanted = 0usize;
    for row in ROWS.iter().filter(|row| !row.for_the_partner).chain(
        ROWS.iter().filter(|row| row.for_the_partner),
    ) {
        let case = row.case;
        let (status, body) = send(
            &router,
            "s3",
            "PUT",
            &format!("/{BUCKET}/{}", dropped_at(row)),
            &[],
            row.content.as_bytes().to_vec(),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the dropped object must be stored, got {status} {}",
            String::from_utf8_lossy(&body)
        );
        wanted += row.completions + usize::from(row.failure) + row.acknowledged.len();
    }

    let delivered = collect(&router, "every drop", &url, wanted).await;
    assert_eq!(
        delivered.len(),
        wanted,
        "expected {wanted} announcement(s) of the dropped files, got {delivered:?}"
    );

    for row in ROWS {
        let case = row.case;
        let dropped = dropped_at(row);
        let about: Vec<&Value> = delivered
            .iter()
            .filter(|envelope| envelope.pointer(DETAIL_INPUT_KEY) == Some(&json!(dropped)))
            .collect();
        let expected = row.completions + usize::from(row.failure) + row.acknowledged.len();
        assert_eq!(
            about.len(),
            expected,
            "case {case:?}: expected {expected} announcement(s) naming {dropped:?}, got \
             {delivered:?}"
        );
        let of = traded(row.capability);
        for envelope in &about {
            assert_eq!(
                envelope["source"],
                json!(EVENT_SOURCE),
                "case {case:?}: expected the source {EVENT_SOURCE}, got {envelope}"
            );
            // A drop is traded under a partnership, so the announcement is about the
            // transformer that ran it AND that partnership.
            let resources = envelope["resources"].as_array().cloned().unwrap_or_default();
            for resource in [&of.transformer_arn, &of.partnership_arn] {
                assert!(
                    resources.contains(&json!(resource)),
                    "case {case:?}: expected {resource} among the resources, got {envelope}"
                );
            }
            assert_eq!(
                envelope.pointer(DETAIL_INPUT_FILE).cloned(),
                Some(json!({
                    "bucket": BUCKET,
                    "object-key": &dropped,
                    "object-size-bytes": row.content.len(),
                })),
                "case {case:?}: every announcement names the file that was dropped, got \
                 {envelope}"
            );
            // The job the drop ran is a job this service reports, under the transformer
            // that ran it.
            let job_id = envelope
                .pointer(DETAIL_JOB_ID)
                .and_then(Value::as_str)
                .unwrap_or_default();
            let reported = b2bi(
                &router,
                case,
                "GetTransformerJob",
                json!({ "transformerId": &of.transformer_id, "transformerJobId": job_id }),
            )
            .await;
            let expected_status = if row.failure { "failed" } else { "succeeded" };
            assert_eq!(
                reported["status"],
                json!(expected_status),
                "case {case:?}: the announced job {job_id:?} must be reported {expected_status}, \
                 got {reported}"
            );
        }

        // One completion per transformed document, each naming the object it wrote under
        // the partner's own output prefix and holding exactly one of the orders.
        let completions: Vec<&Value> = about
            .iter()
            .copied()
            .filter(|envelope| envelope["detail-type"] == json!(TRANSFORMATION_COMPLETED))
            .collect();
        assert_eq!(
            completions.len(),
            row.completions,
            "case {case:?}: expected {} completion(s), got {about:?}",
            row.completions
        );
        let partner_output = format!("{OUTPUT_PREFIX}/{}/", of.trading_partner_id);
        let mut held: Vec<String> = Vec::new();
        for completion in &completions {
            assert_eq!(
                completion.pointer(DETAIL_VALIDATION_STATUS).cloned(),
                Some(json!("SUCCEEDED")),
                "case {case:?}: a document with no finding against it validates, got \
                 {completion}"
            );
            let key = completion
                .pointer(DETAIL_OUTPUT_KEY)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                key.starts_with(&partner_output),
                "case {case:?}: the transformed document must be written under \
                 {partner_output:?}, got {key:?}"
            );
            // A split run says WHICH of the file's transaction sets the document holds.
            let split = completion.pointer(DETAIL_SPLIT).cloned();
            if row.capability == Capability::Splitting {
                let split = split.unwrap_or(Value::Null);
                assert_eq!(
                    split["total-split-count"],
                    json!(row.completions),
                    "case {case:?}: every split counts the whole file, got {completion}"
                );
                assert_eq!(
                    split["split-is-valid"],
                    json!(true),
                    "case {case:?}: a split holding a valid document says so, got {completion}"
                );
                let number = split["split-number"].as_u64().unwrap_or_default();
                assert!(
                    (1..=u64::try_from(row.completions).unwrap_or_default()).contains(&number),
                    "case {case:?}: a split is numbered within the file, got {completion}"
                );
            } else {
                assert!(
                    split.is_none(),
                    "case {case:?}: a file transformed whole is no split, got {completion}"
                );
            }
            held.push(stored_object(&router, case, &key).await);
        }
        // Each order of the interchange is in exactly one of the documents the drop wrote.
        for order in row.orders {
            let holding = held
                .iter()
                .filter(|document| document.contains(order))
                .count();
            assert_eq!(
                holding, 1,
                "case {case:?}: the order {order:?} must be in exactly one of the \
                 {} document(s) the drop wrote, got {held:?}",
                held.len()
            );
        }

        // Each acknowledgment the drop is answered with names the ORIGINAL file, is written
        // under the partner's own ACK prefix, and holds the document it names.
        let mut announced: Vec<String> = Vec::new();
        for envelope in about
            .iter()
            .filter(|envelope| envelope["detail-type"] == json!(ACKNOWLEDGEMENT_COMPLETED))
        {
            announced.push(
                envelope
                    .pointer(DETAIL_ACK_X12_TYPE)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            );
            let key = envelope
                .pointer(DETAIL_ACK_KEY)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                key.starts_with(&format!("{partner_output}ACK/")),
                "case {case:?}: an acknowledgment is written under the partner's ACK prefix, \
                 got {key:?}"
            );
            let document = stored_object(&router, case, &key).await;
            let segment = if key.ends_with(".997") { "AK1" } else { "TA1" };
            assert!(
                document.starts_with("ISA") && document.contains(segment),
                "case {case:?}: the announced acknowledgment {key:?} must hold the EDI \
                 document it names, got {document:?}"
            );
        }
        announced.sort();
        let mut expected: Vec<String> = row.acknowledged.iter().map(|at| at.to_string()).collect();
        expected.sort();
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the acknowledgments {expected:?}, got {about:?}"
        );

        // A drop that holds no interchange announces the failure, and no completion.
        let failures = about
            .iter()
            .filter(|envelope| envelope["detail-type"] == json!(TRANSFORMATION_FAILED))
            .count();
        assert_eq!(
            failures,
            usize::from(row.failure),
            "case {case:?}: expected {} failure announcement(s), got {about:?}",
            usize::from(row.failure)
        );
        for failed in about
            .iter()
            .filter(|envelope| envelope["detail-type"] == json!(TRANSFORMATION_FAILED))
        {
            assert_eq!(
                failed.pointer(DETAIL_FAILURE_CODE).cloned(),
                Some(json!("FILE_TRANSFORM_FAILED")),
                "case {case:?}: a failure says which class of failure it is, got {failed}"
            );
        }
    }
}

/// RULE: a dropped object is taken in EXACTLY ONCE — the claim on it is what a later look at
/// the same location meets — the memory of what was taken in is bounded, and a claim it holds
/// is never given up.
#[test]
fn a_dropped_object_is_taken_in_exactly_once() {
    let mut state = crate::state::ComAmazonawsB2biB2biState::default();
    for case in ["in/one.edi", "in/two.edi", "in/nested/three.edi"] {
        assert!(
            state.claim_ingested_object(BUCKET, case),
            "case {case:?}: the first look takes the claim"
        );
        assert!(
            !state.claim_ingested_object(BUCKET, case),
            "case {case:?}: a later look meets the claim and takes nothing in"
        );
    }
    // The same key in ANOTHER bucket is another object.
    assert!(
        state.claim_ingested_object("another-bucket", "in/one.edi"),
        "an object of another bucket is claimed on its own"
    );
    // …and the memory is bounded: past the ceiling nothing further is claimed, and every
    // claim already held is still held, so no file is ever taken in twice.
    for number in 0..crate::state::MAX_INGESTED_OBJECTS {
        state.claim_ingested_object(BUCKET, &format!("in/bulk-{number}.edi"));
    }
    let held = state.ingested_objects.len();
    assert_eq!(
        held,
        crate::state::MAX_INGESTED_OBJECTS,
        "the claims are bounded by {}, got {held}",
        crate::state::MAX_INGESTED_OBJECTS
    );
    assert!(
        !state.claim_ingested_object(BUCKET, "in/one-more.edi"),
        "past the ceiling no further file is taken in"
    );
    for case in ["in/one.edi", "in/two.edi", "in/nested/three.edi"] {
        assert!(
            !state.claim_ingested_object(BUCKET, case),
            "case {case:?}: a claim already held is never given up"
        );
    }
}
