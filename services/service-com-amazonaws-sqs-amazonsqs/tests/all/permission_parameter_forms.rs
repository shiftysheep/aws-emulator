// SPDX-License-Identifier: CC0-1.0

//! What `AddPermission` accepts for the two members that carry the grant itself — the
//! `Label` the permission is identified by and the principals in `AWSAccountIds` — driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared
//! harness in [`super::support`].
//!
//! Two rules are under test, each read off the model rather than off the member's prose.
//!
//! **A `Label` is stored verbatim as the statement's `Sid`.** `AddPermissionRequest$Label`
//! targets a plain `String` and carries no `@length` and no `@pattern`
//! (`smithy_query(query="closure",operation="AddPermission")`), so the "maximum 80
//! characters ... alphanumeric characters, hyphens (-), and underscores (_)" its
//! documentation describes is guidance: a label outside that form identifies the permission
//! just as well, becomes the generated statement's `Sid` unchanged, and is what
//! `RemovePermission` matches byte for byte.
//!
//! **A principal is a bare account number, and anything else is a principal the call could
//! not verify.** The member is "the Amazon Web Services account numbers of the principals
//! who are to receive permission" and "Amazon SQS AddPermission does not support adding a
//! non-account principal", so a value that is not twelve digits is refused 400
//! `InvalidParameterValue` naming the POLICY's principal parameter, with the rejected value
//! copied from the request in square brackets and the reason "Unable to verify." — and the
//! queue's `Policy` is left exactly as it was.
//!
//! The rows span what each rule generalises over: for the label, WHICH part of the
//! documented form it leaves (a character the form excludes, a length past the documented
//! maximum, a non-ASCII script, text that is only whitespace), the length at and past the
//! documented bound, and a near-miss label that must NOT revoke another; for the principal,
//! WHAT KIND of value stands in for the account number (an ARN of several shapes, an
//! address, a service principal, a user name, the wildcard, digits of the wrong length or
//! with separators) and WHERE in the list it stands.

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_PERMISSION_LABEL_LENGTH;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    all_attributes, call, create_ok, emulator, error_code, message_of, ok, OTHER_ACCOUNT,
};

/// The refusal class a parameter value this call will not take is reported under.
const REFUSAL: (u16, &str) = (400, "InvalidParameterValue");

/// The parameter a refused principal is named under — the policy's own principal parameter,
/// not the request member the value arrived on.
const PRINCIPAL_PARAMETER: &str = "PrincipalId";

/// The reason a principal this call cannot resolve to an account is refused with.
const UNVERIFIABLE: &str = "Unable to verify.";

/// The sentence a principal that is no account number earns, spelled out here as AWS words
/// it rather than read off the service's own constants.
fn unverifiable(principal: &str) -> String {
    format!("Value [{principal}] for parameter {PRINCIPAL_PARAMETER} is invalid. Reason: {UNVERIFIABLE}")
}

/// The labels (statement `Sid`s) the queue at `url` reports, in policy order — empty when it
/// reports no policy at all.
async fn labels_of(router: &MultiServiceRouter, url: &str) -> Vec<String> {
    let Some(policy) = all_attributes(router, url).await.get("Policy").cloned() else {
        return Vec::new();
    };
    let parsed: Value = serde_json::from_str(&policy)
        .unwrap_or_else(|error| panic!("case the policy of {url}: expected JSON, got {policy:?} ({error})"));
    parsed
        .get("Statement")
        .and_then(Value::as_array)
        .map(|statements| {
            statements
                .iter()
                .filter_map(|statement| {
                    statement
                        .get("Sid")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Grant `SendMessage` to one account on the queue at `url` under `label`.
async fn grant(router: &MultiServiceRouter, url: &str, label: &str) -> (u16, Value) {
    call(
        router,
        "AddPermission",
        &json!({
            "QueueUrl": url,
            "Label": label,
            "AWSAccountIds": [OTHER_ACCOUNT],
            "Actions": ["SendMessage"],
        }),
    )
    .await
}

/// Every label row: the case and the label it grants under. Each is outside the documented
/// form in a different way, beside the two that sit at and just past the documented length.
fn label_rows() -> Vec<(&'static str, String)> {
    vec![
        ("a label holding periods", "Perm.with.dots".to_string()),
        (
            "a label at the documented maximum",
            "l".repeat(MAX_PERMISSION_LABEL_LENGTH),
        ),
        (
            "a label one character past the documented maximum",
            "l".repeat(MAX_PERMISSION_LABEL_LENGTH + 1),
        ),
        (
            "a label far past the documented maximum",
            "l".repeat(MAX_PERMISSION_LABEL_LENGTH * 4),
        ),
        ("a label holding spaces", "not a label!".to_string()),
        ("a label holding a slash", "team/alpha".to_string()),
        ("a label holding a colon", "team:alpha".to_string()),
        ("a label in a non-ASCII script", "étiquette-dépôt".to_string()),
        ("a label of one character", "l".to_string()),
    ]
}

/// A `Label` outside the documented form is accepted, becomes the generated statement's `Sid`
/// unchanged, and is revoked by that exact label — the grant AWS would hold under that `Sid`
/// exists here too.
#[tokio::test]
async fn a_label_outside_the_documented_form_is_stored_verbatim() {
    let router = emulator();
    let url = create_ok(&router, "verbatim-labels", &json!({})).await;

    let mut held: Vec<String> = Vec::new();
    for (case, label) in label_rows() {
        let (status, answer) = grant(&router, &url, &label).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the grant to be served, got {status} with {answer}"
        );
        held.push(label.clone());
        assert_eq!(
            labels_of(&router, &url).await,
            held,
            "case {case}: expected every label granted so far as the statements' Sids, with \
             {label:?} last"
        );
    }

    // Revoking takes the statement the label identifies and no other, so each label is
    // matched byte for byte rather than by the form it happens to have.
    for (case, label) in label_rows() {
        let answer = ok(
            &router,
            "RemovePermission",
            json!({"QueueUrl": url, "Label": label}),
        )
        .await;
        held.retain(|granted| *granted != label);
        assert_eq!(
            labels_of(&router, &url).await,
            held,
            "case revoking {case}: expected {held:?} to remain, got {answer}"
        );
    }
    assert!(
        labels_of(&router, &url).await.is_empty(),
        "case after every revoke: a queue left with no statement carries no policy"
    );
}

/// A label is matched byte for byte: a near miss of a label the policy holds revokes nothing
/// and is refused, and the statement it nearly named is still there afterwards.
#[tokio::test]
async fn a_near_miss_of_a_stored_label_revokes_nothing() {
    let router = emulator();
    let url = create_ok(&router, "byte-for-byte-labels", &json!({})).await;

    let label = "Perm.with.dots";
    let (status, answer) = grant(&router, &url, label).await;
    assert_eq!(
        status, 200,
        "case the grant every near miss is judged against: expected HTTP 200, got {status} \
         with {answer}"
    );

    // (case, the label the revoke names)
    let misses: &[(&str, &str)] = &[
        ("a trailing space", "Perm.with.dots "),
        ("a leading space", " Perm.with.dots"),
        ("the hyphenated spelling", "Perm-with-dots"),
        ("a different case", "perm.with.dots"),
        ("one period dropped", "Perm.withdots"),
        ("a trailing period", "Perm.with.dots."),
    ];
    for (case, named) in misses {
        let (status, answer) = call(
            &router,
            "RemovePermission",
            &json!({"QueueUrl": url, "Label": named}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string()),
            "case {case}: expected a {} {}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
        assert_eq!(
            labels_of(&router, &url).await,
            vec![label.to_string()],
            "case {case}: a revoke that named no statement must leave the policy as it was"
        );
    }
}

/// Every principal row: the case and the value supplied where an account number belongs.
/// Each is a value AWS cannot resolve to an account, and none is twelve digits.
fn principal_rows() -> Vec<(&'static str, String)> {
    vec![
        (
            "the account's own root ARN",
            format!("arn:aws:iam::{OTHER_ACCOUNT}:root"),
        ),
        (
            "an IAM user ARN",
            format!("arn:aws:iam::{OTHER_ACCOUNT}:user/alice"),
        ),
        (
            "an IAM role ARN",
            format!("arn:aws:iam::{OTHER_ACCOUNT}:role/publisher"),
        ),
        ("an IPv4 address", "198.51.100.7".to_string()),
        ("an IPv4 range", "198.51.100.0/24".to_string()),
        ("a service principal", "sqs.amazonaws.com".to_string()),
        ("a user name", "an-iam-user".to_string()),
        ("the wildcard", "*".to_string()),
        ("one digit short of an account number", "12345678901".to_string()),
        ("one digit past an account number", "1234567890123".to_string()),
        (
            "an account number written with separators",
            "1234-5678-9012".to_string(),
        ),
        ("an account number with a space", "12345678901 ".to_string()),
        ("no text at all", String::new()),
    ]
}

/// A principal that is not a bare account number is refused for the policy's own principal
/// parameter, with the rejected value interpolated in brackets and the reason AWS gives, and
/// the queue's policy is left exactly as it was.
#[tokio::test]
async fn a_principal_that_is_no_account_number_cannot_be_verified() {
    let router = emulator();
    let url = create_ok(&router, "unverifiable-principals", &json!({})).await;

    // The grant every refusal is judged against: a bare account number IS accepted, so the
    // refusals below are about the principal's form and not about the call.
    let (status, answer) = grant(&router, &url, "granted").await;
    assert_eq!(
        status, 200,
        "case a bare account number: expected the grant to be served, got {status} with {answer}"
    );
    let before = labels_of(&router, &url).await;

    for (case, principal) in principal_rows() {
        let (status, answer) = call(
            &router,
            "AddPermission",
            &json!({
                "QueueUrl": url,
                "Label": format!("refused-{case}"),
                "AWSAccountIds": [&principal],
                "Actions": ["SendMessage"],
            }),
        )
        .await;
        let expected = unverifiable(&principal);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
        assert_eq!(
            labels_of(&router, &url).await,
            before,
            "case {case}: a refused grant must leave the policy as it was"
        );
    }
}

/// The refused principal the sentence names is the one the REQUEST supplied, wherever it
/// stands among the accounts the grant names: the value is the message's only variable part,
/// so a grant naming several still says which one was refused.
#[tokio::test]
async fn the_refusal_names_the_principal_the_request_supplied() {
    let router = emulator();
    let url = create_ok(&router, "which-principal-was-refused", &json!({})).await;

    let good = OTHER_ACCOUNT;
    let bad = "arn:aws:iam::123456789012:root";
    // (case, the principals the grant names, the one the refusal must name)
    let rows: Vec<(&str, Vec<&str>, &str)> = vec![
        ("the only principal", vec![bad], bad),
        ("the first of two", vec![bad, good], bad),
        ("the second of two", vec![good, bad], bad),
        (
            "the last of several",
            vec![good, good, "198.51.100.7"],
            "198.51.100.7",
        ),
        (
            "the first of two unverifiable ones",
            vec!["sqs.amazonaws.com", "198.51.100.7"],
            "sqs.amazonaws.com",
        ),
    ];

    for (case, principals, named) in rows {
        let (status, answer) = call(
            &router,
            "AddPermission",
            &json!({
                "QueueUrl": url,
                "Label": format!("mixed-{case}"),
                "AWSAccountIds": principals,
                "Actions": ["SendMessage"],
            }),
        )
        .await;
        let expected = unverifiable(named);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
        assert!(
            labels_of(&router, &url).await.is_empty(),
            "case {case}: a refused grant must write no statement at all"
        );
    }
}
