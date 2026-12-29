// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIZE a key policy document is counted at against KMS's
//! key-policy quota, driven over the wire through the shared [`super::harness`].
//!
//! The rule under test: the quota bounds the POLICY a document states, not the text the
//! request wrote it in, so two requests stating the same policy are accepted or refused
//! alike and a refusal reports the same counted size for both. Two spellings make the same
//! policy: the layout between a document's tokens (the `Policy` member's pattern admits
//! tab, line feed, carriage return and space,
//! `smithy_query(query="shape",shape="PolicyType")`), and the two forms the policy language
//! names a whole account in — its 12-digit id and that account's root ARN, which are the
//! same principal.
//!
//! So re-spelling a document's principals or laying it out cannot move it across the quota,
//! and the `LimitExceededException` names the counted size rather than the request's own
//! character count. Asserted on `CreateKey` and `PutKeyPolicy`, the operations a caller
//! submits a document to.

use serde_json::json;

use super::harness::{call, error_code, error_message, ok, router, text, REGION};

/// KMS's key policy document quota, "Key policy document size: 32 KB" (Quotas in the Key
/// Management Service Developer Guide), spelled out here rather than imported so these
/// assertions cannot follow the implementation if it drifts.
const QUOTA: usize = 32 * 1024;

/// A key policy whose one statement grants the account `principal` names every KMS action
/// — which keeps the caller's path to a later `PutKeyPolicy` open — padded in its statement
/// id to `padding` characters and written with `layout` after each of its commas.
fn document(principal: &str, padding: usize, layout: &str) -> String {
    let compact = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "p".repeat(padding),
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
    .to_string();
    compact.replace(',', &format!(",{layout}"))
}

/// How much statement id a document needs for the policy it states to count exactly
/// `counted` characters, for a principal written as the bare account id: that spelling is
/// the one the quota counts, and nothing but the id's own padding grows with it.
fn padding_for(account: &str, counted: usize) -> usize {
    counted - document(account, 0, "").chars().count()
}

/// A policy stated in either spelling of its account principal, and in any layout, is one
/// policy at one counted size: at the quota both are accepted, one character past it both
/// are refused, and both refusals name the same size — the counted one, not the longer
/// text the root-ARN spelling or the layout wrote.
#[tokio::test]
async fn one_policy_crosses_the_quota_at_one_size_however_it_is_spelled() {
    let router = router();
    let account = engine::emulator_account_id();
    let root = format!("arn:aws:iam::{account}:root");

    // (case, the principal as the document spells it, the layout between its tokens)
    let spellings: [(&str, &str, &str); 4] = [
        ("the account by its id", account, ""),
        ("the account by its root ARN", &root, ""),
        ("the root ARN, laid out", &root, "\n  "),
        ("the account id, laid out", account, "\t"),
    ];

    for (spelling, principal, layout) in spellings {
        for (size, counted) in [("at the quota", QUOTA), ("one past the quota", QUOTA + 1)] {
            let case = format!("{spelling}, {size}");
            let policy = document(principal, padding_for(account, counted), layout);
            let (status, payload) = call(
                &router,
                REGION,
                "CreateKey",
                &json!({"Description": case.clone(), "Policy": policy}),
            )
            .await;
            if counted <= QUOTA {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a policy counting {counted} characters is within the \
                     quota, got {status} {payload}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&payload).as_str()),
                (400, "LimitExceededException"),
                "case {case:?}: expected HTTP 400 LimitExceededException, got {status} \
                 {payload}"
            );
            assert_eq!(
                error_message(&payload),
                format!(
                    "Keys support only policies up to {QUOTA} characters long in this region. \
                     The supplied policy was {counted} characters long."
                ),
                "case {case:?}: the refusal must name the bound and the counted size"
            );
        }
    }
}

/// The same bound on `PutKeyPolicy`, read back through `GetKeyPolicy`: the document whose
/// policy counts exactly the quota is attached whichever spelling it names the account in,
/// and the one character past it is refused with the counted size and leaves the key the
/// policy it had.
#[tokio::test]
async fn put_key_policy_counts_the_policy_rather_than_the_request_text() {
    let router = router();
    let account = engine::emulator_account_id();
    let root = format!("arn:aws:iam::{account}:root");
    let created = super::harness::create_key(&router, &json!({"Description": "counted"})).await;
    let key_id = text("setup", &created, "KeyId");

    // (case, the principal as the document spells it, the counted size, whether refused)
    let rows: [(&str, &str, usize, bool); 4] = [
        ("the root ARN at the quota", &root, QUOTA, false),
        ("the account id at the quota", account, QUOTA, false),
        ("the root ARN past the quota", &root, QUOTA + 1, true),
        ("the account id past the quota", account, QUOTA + 1, true),
    ];

    for (case, principal, counted, refused) in rows {
        let before = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
        let policy = document(principal, padding_for(account, counted), "");
        let (status, payload) = call(
            &router,
            REGION,
            "PutKeyPolicy",
            &json!({"KeyId": key_id.clone(), "Policy": policy.clone()}),
        )
        .await;
        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the document to be attached, got {status} {payload}"
            );
            let served = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
            assert_eq!(
                text(case, &served, "Policy"),
                super::harness::reported_policy(&policy),
                "case {case:?}: the key must serve back the document it was given"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "LimitExceededException"),
            "case {case:?}: expected HTTP 400 LimitExceededException, got {status} {payload}"
        );
        assert_eq!(
            error_message(&payload),
            format!(
                "Keys support only policies up to {QUOTA} characters long in this region. The \
                 supplied policy was {counted} characters long."
            ),
            "case {case:?}: the refusal must name the bound and the counted size"
        );
        let after = ok(&router, "GetKeyPolicy", &json!({"KeyId": key_id.clone()})).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused PutKeyPolicy must leave the stored policy alone"
        );
    }
}
