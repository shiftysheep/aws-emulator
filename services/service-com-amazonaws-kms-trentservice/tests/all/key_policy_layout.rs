// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT of a key policy document counts against KMS's key-policy
//! quota, driven over the wire through the shared [`super::harness`].
//!
//! The rule under test: the quota bounds the document's CONTENT, not the layout written
//! around it. The `Policy` member admits tab, line feed, carriage return and space
//! (`^[\u0009\u000A\u000D\u0020-\u00FF]+$`,
//! `smithy_query(query="shape",shape="PolicyType")`) precisely so a document may be laid
//! out any way, and a document that differs from an accepted one only by that layout is
//! the same document — it is stored in one canonical rendering either way. So a valid
//! document padded with layout up to the member's own `@length` maximum of 131072 is
//! accepted, while CONTENT past the quota is refused with `LimitExceededException` and
//! persists nothing.
//!
//! What SIZE the content is counted at — the policy the document states rather than the
//! text it was written in — is the rule of the suite beside this one
//! (`key_policy_counted_size`); here every row states one policy and varies its layout.
//!
//! Asserted on the three operations that accept a key policy — `CreateKey`,
//! `PutKeyPolicy` and `ReplicateKey` — since the quota is one rule for all of them.

use serde_json::{json, Value};
use service_com_amazonaws_kms_trentservice::state::measured_key_policy_characters;

use super::harness::{call, create_key, error_code, error_message, ok, refused, router, text, REGION};

/// KMS's key policy document quota, "Key policy document size: 32 KB" (Quotas in the Key
/// Management Service Developer Guide), spelled out here rather than imported so this
/// assertion cannot follow the implementation if it drifts.
const MAX_KEY_POLICY_BYTES: usize = 32 * 1024;

/// The largest `Policy` the model accepts at all: `PolicyType` is
/// `@length(min: 1, max: 131072)` (`smithy_query(query="shape",shape="PolicyType")`).
const MAX_POLICY_LENGTH: usize = 131_072;

/// A key policy document that leaves the account — and so the calling principal — the
/// path to a later `PutKeyPolicy` the policy-lockout safety check requires, with `sid`
/// as its statement id.
fn document(sid: &str) -> String {
    let root = format!("arn:aws:iam::{}:root", engine::emulator_account_id());
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": sid,
            "Effect": "Allow",
            "Principal": {"AWS": root},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// `document` padded with `filler` repeated until the whole text is exactly `length`
/// characters — the layout the `Policy` member's pattern admits, written after the
/// document rather than inside it.
fn padded(document: &str, filler: char, length: usize) -> String {
    assert!(
        length >= document.len(),
        "a policy of {length} characters is shorter than the document being padded ({})",
        document.len()
    );
    let mut padded = document.to_string();
    padded.extend(std::iter::repeat_n(filler, length - document.len()));
    padded
}

/// A valid key policy padded with layout is accepted by every operation that takes one,
/// up to the member's own maximum, and the key serves the document back without the
/// padding.
///
/// The rows differ along what the rule generalises over: WHICH layout character pads the
/// document (each of the four the pattern admits) and HOW FAR it pads it — past the
/// quota, to the member's maximum, and one character short of it.
#[tokio::test]
async fn a_policy_padded_with_layout_is_within_the_quota() {
    let router = router();

    // (case, the layout character, the padded length)
    let rows: [(&str, char, usize); 6] = [
        ("spaces past the quota", ' ', MAX_KEY_POLICY_BYTES + 1),
        ("spaces to the maximum", ' ', MAX_POLICY_LENGTH),
        ("spaces one short of the maximum", ' ', MAX_POLICY_LENGTH - 1),
        ("line feeds to the maximum", '\n', MAX_POLICY_LENGTH),
        ("carriage returns past the quota", '\r', MAX_KEY_POLICY_BYTES * 2),
        ("tabs to the maximum", '\t', MAX_POLICY_LENGTH),
    ];

    for (case, filler, length) in rows {
        let bare = document("PaddedPolicy");
        let policy = padded(&bare, filler, length);
        assert_eq!(
            policy.len(),
            length,
            "case {case}: the padded document must be exactly {length} characters"
        );

        // CreateKey: the key is created and its metadata comes back in full.
        let metadata = create_key(
            &router,
            &json!({"Description": "a policy at the length limit", "Policy": policy.clone()}),
        )
        .await;
        let key_id = text(case, &metadata, "KeyId");
        assert_eq!(
            text(case, &metadata, "KeyState"),
            "Enabled",
            "case {case}: expected an Enabled key, got {metadata}"
        );

        // The stored document is the policy itself, with the layout gone.
        let served = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
        assert_eq!(
            text(case, &served, "Policy"),
            super::harness::reported_policy(&bare),
            "case {case}: the stored document must be the padded one's content"
        );

        // PutKeyPolicy: the same document is accepted on an existing key.
        let (status, payload) = call(
            &router,
            REGION,
            "PutKeyPolicy",
            &json!({"KeyId": key_id.clone(), "Policy": policy.clone()}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected PutKeyPolicy to accept the padded document, got {status} \
             {payload}"
        );

        // ReplicateKey: and on the replica of a multi-Region key.
        let primary = create_key(
            &router,
            &json!({"Description": "padded replica policy", "MultiRegion": true}),
        )
        .await;
        let (status, payload) = call(
            &router,
            REGION,
            "ReplicateKey",
            &json!({
                "KeyId": text(case, &primary, "KeyId"),
                "ReplicaRegion": "us-west-2",
                "Policy": policy,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected ReplicateKey to accept the padded document, got {status} \
             {payload}"
        );
    }
}

/// Content past the quota is refused with `LimitExceededException` whatever layout it is
/// written in, and the key keeps the policy it had.
///
/// The rows differ in how far past the quota the CONTENT goes and in how much layout is
/// written around it, including a document whose content is exactly at the quota and
/// whose layout takes the whole text past it — the case that separates the two
/// measurements.
#[tokio::test]
async fn content_past_the_quota_is_refused_whatever_the_layout() {
    let router = router();
    let metadata = create_key(&router, &json!({"Description": "quota"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    // (case, the document, whether it is refused)
    let at_quota = policy_of_content_len(MAX_KEY_POLICY_BYTES);
    let rows: Vec<(&str, String, bool)> = vec![
        ("content at the quota", at_quota.clone(), false),
        (
            "content at the quota with layout past it",
            padded(&at_quota, ' ', MAX_POLICY_LENGTH),
            false,
        ),
        (
            "content one byte past the quota",
            policy_of_content_len(MAX_KEY_POLICY_BYTES + 1),
            true,
        ),
        (
            "content well past the quota",
            policy_of_content_len(MAX_KEY_POLICY_BYTES + 4_096),
            true,
        ),
        (
            "content past the quota, laid out",
            padded(
                &policy_of_content_len(MAX_KEY_POLICY_BYTES + 1),
                '\n',
                MAX_POLICY_LENGTH,
            ),
            true,
        ),
    ];

    for (case, policy, refused_row) in rows {
        // Read the document the key holds NOW: an accepted row above replaced it, and
        // what a refused row must leave alone is whatever is there at that moment.
        let before = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
        let (status, payload) = call(
            &router,
            REGION,
            "PutKeyPolicy",
            &json!({"KeyId": key_id.clone(), "Policy": policy}),
        )
        .await;
        if refused_row {
            assert_eq!(
                (status, error_code(&payload).as_str()),
                (400, "LimitExceededException"),
                "case {case}: expected HTTP 400 LimitExceededException, got {status} {payload}"
            );
            assert!(
                error_message(&payload).contains(&MAX_KEY_POLICY_BYTES.to_string()),
                "case {case}: the refusal must name the bound, got {:?}",
                error_message(&payload)
            );
            let after = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
            assert_eq!(
                after, before,
                "case {case}: a refused PutKeyPolicy must leave the stored policy alone"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case}: expected the document to be accepted, got {status} {payload}"
            );
        }
    }

    // And the same bound holds on CreateKey, which persists nothing when it refuses.
    let (status, code, message) = refused(
        &router,
        REGION,
        "CreateKey",
        &json!({"Policy": policy_of_content_len(MAX_KEY_POLICY_BYTES + 1)}),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "LimitExceededException"),
        "case CreateKey past the quota: expected HTTP 400 LimitExceededException, got \
         {status} {code} ({message:?})"
    );
}

/// A valid key policy document whose COUNTED size is exactly `len` characters, grown by
/// padding its statement id with content rather than with layout.
///
/// The padding is measured the way the quota counts a document — the policy it states,
/// which writes the statement's account principal as the account it names rather than as
/// the root ARN this document spells it with (`measured_key_policy_characters`, whose own
/// rule is unit-tested in the crate) — so what this suite asserts is the accept/refuse
/// boundary, not the counting.
fn policy_of_content_len(len: usize) -> String {
    let empty = document("");
    let wrapper = measured_key_policy_characters(&empty);
    assert!(
        len >= wrapper,
        "a policy counting {len} characters is shorter than the smallest document this \
         builds ({wrapper})"
    );
    let grown = document(&"A".repeat(len - wrapper));
    let counted = measured_key_policy_characters(&grown);
    assert_eq!(
        counted, len,
        "the grown key policy must count exactly {len} characters, got {counted}"
    );
    grown
}

/// The answers above come from the stored state rather than from the request: a key
/// created with a padded policy reports the same metadata a later reader sees.
#[tokio::test]
async fn a_key_created_with_a_padded_policy_reads_back_the_same() {
    let router = router();
    let policy = padded(&document("RoundTrip"), ' ', MAX_POLICY_LENGTH);
    let created = create_key(
        &router,
        &json!({"Description": "padded policy round trip", "Policy": policy}),
    )
    .await;
    let key_id = text("round trip", &created, "KeyId");
    let described: Value = super::harness::describe(&router, &key_id).await;
    assert_eq!(
        described, created,
        "case round trip: DescribeKey must report exactly what CreateKey returned"
    );
}
