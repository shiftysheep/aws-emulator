// SPDX-License-Identifier: CC0-1.0

//! Whether the private CA a request names is resolved before the request's OTHER members
//! are judged.
//!
//! The rule under test: an operation whose subject is the private CA its input names by ARN
//! resolves that authority before the service's own checks of the request's remaining
//! members, so a well-formed ARN that names no CA of the account is refused as the absent
//! authority — HTTP 400 `ResourceNotFoundException` with this service's CA sentence —
//! whatever else in the same request is also unusable. The checks of those other members are
//! not dropped: against an authority that DOES resolve, each one still states its own fault,
//! and each is still ahead of every write.
//!
//! One member is judged AHEAD of the authority rather than after it — the request's tag set,
//! whose keys are judged before anything is resolved — so the tag writes are not rows here;
//! `crate::request_validation_order` is where that ordering is pinned.
//!
//! The rows differ along what the rule generalises over: which operation carries the CA's
//! ARN (paginated reads, a grant, the update and both replica creates), which OTHER member
//! of the request is unusable and how (a continuation token nothing issued, an unsupported
//! principal, an incomplete action set, a status no caller assigns, a request asking for no
//! update at all, a replica Region that is the primary's own), and which way the ARN names
//! no authority (a fresh id, another account, another Region, another partition).
//!
//! Every call goes over the wire through the harness in [`super::private_ca_lifecycle`].

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    invalid_next_token_message, ACTIONS_IN_MODEL_ORDER, CA_NOT_FOUND_MESSAGE,
    INCOMPLETE_PERMISSION_ACTIONS_MESSAGE, REPLICA_REGION_IS_THE_PRIMARYS_MESSAGE, STATUS_DELETED,
    SUPPORTED_PERMISSION_PRINCIPALS, UNSUPPORTED_PRINCIPAL_MESSAGE, UPDATABLE_STATUSES,
};

use crate::private_ca_lifecycle::{active_ca, Emulator, ACCOUNT, REGION};
use crate::resource_policy::error_message;

/// The answer a request naming an authority this service does not hold carries.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// A continuation token no listing of this service ever issued.
const UNISSUED_TOKEN: &str = "not-a-token-at-all";

/// One row: the operation, how the request's other member is unusable, the body that member
/// goes in (built around the CA ARN under test), the error code that member's own check
/// states, and the sentence it states when there is a sentence shared with the handler.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: fn(&str) -> Value,
    own_code: &'static str,
    own_message: Option<String>,
}

/// The Region segment of `arn`, which is the Region a replica of it may not live in.
///
/// An ARN segment never contains `:`, so the fourth field is exactly the Region
/// (`arn:<partition>:acm-pca:<region>:<account>:<resource>`).
fn region_of(arn: &str) -> String {
    arn.split(':').nth(3).unwrap_or_default().to_string()
}

/// A `CreatePermission` body for `arn` naming every action the renewals take.
fn grant_with_every_action(arn: &str, principal: &str) -> Value {
    json!({
        "CertificateAuthorityArn": arn,
        "Principal": principal,
        "Actions": ACTIONS_IN_MODEL_ORDER,
    })
}

/// Every operation of this service that carries a private CA's ARN beside a member the
/// service checks itself, with a request whose other member is unusable.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "ListPermissions with a token nothing issued",
            operation: "ListPermissions",
            body: |arn| json!({"CertificateAuthorityArn": arn, "NextToken": UNISSUED_TOKEN}),
            own_code: "InvalidNextTokenException",
            own_message: Some(invalid_next_token_message("ListPermissions")),
        },
        Row {
            case: "ListTags with a token nothing issued",
            operation: "ListTags",
            body: |arn| json!({"CertificateAuthorityArn": arn, "NextToken": UNISSUED_TOKEN}),
            own_code: "InvalidNextTokenException",
            own_message: Some(invalid_next_token_message("ListTags")),
        },
        Row {
            case: "ListCertificateAuthorityReplicas with a token nothing issued",
            operation: "ListCertificateAuthorityReplicas",
            body: |arn| json!({"CertificateAuthorityArn": arn, "NextToken": UNISSUED_TOKEN}),
            own_code: "InvalidNextTokenException",
            own_message: Some(invalid_next_token_message(
                "ListCertificateAuthorityReplicas",
            )),
        },
        Row {
            case: "ListCertificateAuthorityAssociations with a token nothing issued",
            operation: "ListCertificateAuthorityAssociations",
            body: |arn| json!({"CertificateAuthorityArn": arn, "NextToken": UNISSUED_TOKEN}),
            own_code: "InvalidNextTokenException",
            own_message: Some(invalid_next_token_message(
                "ListCertificateAuthorityAssociations",
            )),
        },
        Row {
            case: "CreatePermission for a principal this service does not support",
            operation: "CreatePermission",
            body: |arn| grant_with_every_action(arn, "not-acm.amazonaws.com"),
            own_code: "ValidationException",
            own_message: Some(UNSUPPORTED_PRINCIPAL_MESSAGE.to_string()),
        },
        Row {
            case: "CreatePermission naming part of the renewal action set",
            operation: "CreatePermission",
            body: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Principal": SUPPORTED_PERMISSION_PRINCIPALS[0],
                    "Actions": [ACTIONS_IN_MODEL_ORDER[0]],
                })
            },
            own_code: "ValidationException",
            own_message: Some(INCOMPLETE_PERMISSION_ACTIONS_MESSAGE.to_string()),
        },
        Row {
            case: "UpdateCertificateAuthority requesting a status no caller assigns",
            operation: "UpdateCertificateAuthority",
            body: |arn| json!({"CertificateAuthorityArn": arn, "Status": STATUS_DELETED}),
            own_code: "InvalidArgsException",
            // The sentence names the status asked for and the statuses this call puts a CA
            // into, which is the catalog the handler reads the rule out of.
            own_message: Some(format!(
                "Status {STATUS_DELETED} cannot be requested for a private CA. Valid statuses \
                 are: {}.",
                UPDATABLE_STATUSES.join(", ")
            )),
        },
        Row {
            case: "UpdateCertificateAuthority asking for no update at all",
            operation: "UpdateCertificateAuthority",
            body: |arn| json!({"CertificateAuthorityArn": arn}),
            own_code: "InvalidArgsException",
            own_message: None,
        },
        Row {
            case: "CreateCertificateAuthorityReplica in the primary's own Region",
            operation: "CreateCertificateAuthorityReplica",
            body: |arn| {
                json!({"CertificateAuthorityArn": arn, "ReplicaRegion": region_of(arn)})
            },
            own_code: "InvalidArgsException",
            own_message: Some(REPLICA_REGION_IS_THE_PRIMARYS_MESSAGE.to_string()),
        },
        Row {
            case: "BatchCreateCertificateAuthorityReplica in the primary's own Region",
            operation: "BatchCreateCertificateAuthorityReplica",
            body: |arn| {
                json!({
                    "CertificateAuthorityArn": arn,
                    "Replicas": [{
                        "ReplicaRegion": region_of(arn),
                        "IdempotencyToken": "ca-existence-first",
                    }],
                })
            },
            own_code: "InvalidArgsException",
            own_message: Some(REPLICA_REGION_IS_THE_PRIMARYS_MESSAGE.to_string()),
        },
    ]
}

/// Well-formed ARNs of this service that name no authority it holds, each absent in its own
/// way. Every one matches `Arn`'s modelled pattern and length, so the request reaches the
/// handler.
fn absent_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "an id no CA was minted with",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 3f6c81d2-7a5b-4e19-9b2c-18d4e7a60f35"
            ),
        ),
        (
            "another account's CA",
            format!("arn:aws:acm-pca:{REGION}:111122223333:certificate-authority/abcdef"),
        ),
        (
            "another Region's CA",
            format!("arn:aws:acm-pca:us-gov-west-1:{ACCOUNT}:certificate-authority/abcdef"),
        ),
        (
            "another partition's CA",
            format!("arn:aws-cn:acm-pca:cn-north-1:{ACCOUNT}:certificate-authority/abcdef"),
        ),
    ]
}

/// A request whose ARN names no authority is refused for THAT, whatever else it gets wrong:
/// every row answers the one not-found sentence, never the other member's fault.
#[tokio::test]
async fn an_absent_ca_is_reported_before_any_other_member_is_judged() {
    let emulator = Emulator::new();
    // An authority exists, so each refusal below is about the ARN in the request rather than
    // about an empty store.
    let (_neighbour, _certificate) = active_ca(&emulator, "existence-first-neighbour").await;

    for (arn_case, arn) in absent_arns() {
        for row in rows() {
            let case = format!("{}: {arn_case}", row.case);
            let answer = emulator
                .refused(&case, row.operation, &(row.body)(&arn), NOT_FOUND)
                .await;
            let message = error_message(&answer, &case);
            assert_eq!(
                message, CA_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the CA not-found sentence, got {message:?}"
            );
            // Nothing of the other member's fault is stated: the request failed on the CA.
            if let Some(own) = &row.own_message {
                assert_ne!(
                    &message, own,
                    "case {case:?}: the absent CA must not be reported as the other member's \
                     fault, got {message:?}"
                );
            }
        }
    }
}

/// The other half of the rule: the checks of those members still run, and still state their
/// own fault, once the ARN resolves to an authority this service holds.
#[tokio::test]
async fn a_resolvable_ca_still_has_every_other_member_judged() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "existence-first-resolvable").await;

    for row in rows() {
        let case = format!("{}: an authority that resolves", row.case);
        let answer = emulator
            .refused(&case, row.operation, &(row.body)(&arn), row.own_code)
            .await;
        let message = error_message(&answer, &case);
        assert_ne!(
            message, CA_NOT_FOUND_MESSAGE,
            "case {case:?}: a CA that resolves is not reported absent, got {message:?}"
        );
        if let Some(own) = &row.own_message {
            assert_eq!(
                &message, own,
                "case {case:?}: expected {own:?}, got {message:?}"
            );
        }
    }

    // And none of those refusals wrote anything: the authority still carries no tag, holds no
    // grant and has no replica.
    let case = "the authority after the refusals";
    let tags = emulator
        .ok(case, "ListTags", &json!({"CertificateAuthorityArn": arn}))
        .await;
    assert_eq!(
        tags.get("Tags").and_then(Value::as_array).map(Vec::len),
        Some(0),
        "case {case:?}: a refused tag write stores nothing, got {tags:?}"
    );
    let permissions = emulator
        .ok(
            case,
            "ListPermissions",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        permissions
            .get("Permissions")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {case:?}: a refused grant records nothing, got {permissions:?}"
    );
    let replicas = emulator
        .ok(
            case,
            "ListCertificateAuthorityReplicas",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        replicas
            .get("Replicas")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {case:?}: a refused replica request creates nothing, got {replicas:?}"
    );
}
