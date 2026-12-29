// SPDX-License-Identifier: CC0-1.0

//! What an identity policy conditioned on the ORGANIZATION the caller's account belongs to
//! decides, end to end, through the gate every use of a key runs.
//!
//! The rule under test: **this gate answers every condition key it publishes from the state
//! that OWNS the answer, so a statement conditioned on one of them reaches a definite outcome
//! rather than the fail-closed "undecided" an unmodelled key leaves.** The two organization
//! keys are owned by AWS Organizations:
//!
//! * `aws:PrincipalOrgID` carries "the identifier of the organization in AWS Organizations to
//!   which the requesting principal belongs", and `aws:ResourceOrgID` the identifier of the
//!   organization the account that owns the accessed resource belongs to (IAM's global
//!   condition keys). Every key this service holds belongs to the one account this emulator
//!   serves, so both keys carry that account's own organization;
//! * both are "included in the request context only if the principal is a member of an
//!   organization", so an account that belongs to none carries NO value for either — a fact
//!   about the account rather than a key this emulator cannot answer, which is why a clause
//!   over one of them is decided from that absence.
//!
//! Whether the account belongs to one is AWS Organizations' own record: a mount records no
//! membership, and `organizations:CreateOrganization` is what puts the account in one. Both
//! worlds are therefore driven here over the wire, and the same table is decided in each.
//!
//! The rows span what the rule generalises over: WHICH key the clause names (the principal's
//! organization, the resource's, and the organization-PATHS key this gate does not answer),
//! the operator family (string equality, a wildcard pattern, the existence test in both
//! directions), whether the value named is the organization the account really belongs to or
//! another one, and the membership in force (none, and one the account manages).
//!
//! Every principal is made with IAM's own operations beside this service on ONE shared engine
//! ([`super::harness::router_with_identity_services`]), and the key's own policy is the default
//! one, which delegates to the account — so what decides each call is the identity document
//! under test.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    b64, call_as, create_key, error_code, iam_user, router_with_identity_services, text, REGION,
};

/// The plaintext each row seals, which a grant conditioned on the organization admits or does
/// not.
const PAYLOAD: &[u8] = b"organization-conditioned use of a key";

/// A well-formed organization id that is NOT the one the account belongs to: the shape AWS
/// Organizations publishes for one (`Organization$Id`, pattern `^o-[a-z0-9]{10,32}$`).
const ANOTHER_ORGANIZATION: &str = "o-notthisaccount";

/// One row: the case, the `Condition` block its grant stands under — built from the id of the
/// organization the account belongs to — and whether the use is served in each world.
struct Row {
    case: &'static str,
    condition: fn(&str) -> Value,
    /// Whether the use is SERVED while the account belongs to no organization.
    served_while_standalone: bool,
    /// Whether it is served once the account belongs to one.
    served_while_a_member: bool,
}

/// The rows of the table (see the module docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The positive control: the same grant with no clause at all is served in both
            // worlds, so every other row's outcome follows from its clause alone.
            case: "an unconditioned grant",
            condition: |_organization| json!(null),
            served_while_standalone: true,
            served_while_a_member: true,
        },
        Row {
            case: "a grant scoped to the organization the account belongs to",
            condition: |organization| json!({"StringEquals": {"aws:PrincipalOrgID": organization}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a grant scoped to another organization",
            condition: |_organization| {
                json!({"StringEquals": {"aws:PrincipalOrgID": ANOTHER_ORGANIZATION}})
            },
            served_while_standalone: false,
            served_while_a_member: false,
        },
        Row {
            case: "a grant scoped to every organization id by pattern",
            condition: |_organization| json!({"StringLike": {"aws:PrincipalOrgID": "o-*"}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a grant that asks the organization key to be carried",
            condition: |_organization| json!({"Null": {"aws:PrincipalOrgID": "false"}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a grant that asks the organization key to be absent",
            condition: |_organization| json!({"Null": {"aws:PrincipalOrgID": "true"}}),
            served_while_standalone: true,
            served_while_a_member: false,
        },
        Row {
            // The key belongs to the account this emulator serves, so the organization that
            // owns the resource is that account's own.
            case: "a grant scoped to the organization that owns the key",
            condition: |organization| json!({"StringEquals": {"aws:ResourceOrgID": organization}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            // The negative control: where in an organization's hierarchy the account sits is
            // not a fact this gate answers, so the clause stays UNDECIDED and the grant it
            // stands under grants nothing — in either world.
            case: "a grant over a key this gate does not answer",
            condition: |organization| {
                json!({
                    "ForAnyValue:StringLike": {
                        "aws:PrincipalOrgPaths": format!("{organization}/*"),
                    },
                })
            },
            served_while_standalone: false,
            served_while_a_member: false,
        },
    ]
}

/// RULE: every row's grant reaches a definite outcome in both worlds, decided by the
/// membership AWS Organizations holds for this account.
#[tokio::test]
async fn an_identity_policy_is_decided_against_the_organization_the_account_belongs_to() {
    let router = router_with_identity_services();
    let created = create_key(&router, &json!({})).await;
    let key_arn = text("the key every row uses", &created, "Arn");

    // World one: the account belongs to no organization, which is what a mount records.
    for (index, row) in rows().into_iter().enumerate() {
        assert_row(&router, &key_arn, &row, index, ANOTHER_ORGANIZATION, false).await;
    }

    // World two: the account manages an organization of its own, recorded by that service's
    // own `CreateOrganization`.
    let organization = created_organization(&router).await;
    for (index, row) in rows().into_iter().enumerate() {
        assert_row(&router, &key_arn, &row, index, &organization, true).await;
    }
}

/// Make the principal `row`'s document is attached to and assert the use it admits, or does
/// not, for the world `a_member` describes.
async fn assert_row(
    router: &MultiServiceRouter,
    key_arn: &str,
    row: &Row,
    index: usize,
    organization: &str,
    a_member: bool,
) {
    let world = if a_member {
        "a member of an organization"
    } else {
        "an account in no organization"
    };
    let case = format!("{} as {world}", row.case);
    let mut statement = json!({
        "Effect": "Allow",
        "Action": "kms:Encrypt",
        "Resource": key_arn,
    });
    let condition = (row.condition)(organization);
    if !condition.is_null() {
        statement["Condition"] = condition;
    }
    let document = json!({"Version": "2012-10-17", "Statement": [statement]}).to_string();
    // One principal per row and per world: each carries exactly the document under test, so
    // nothing a previous row attached can decide this one.
    let user = format!("organization-key-{index}-{}", u8::from(a_member));
    let (access_key_id, _arn) = iam_user(router, &user, Some(&document)).await;

    let (status, answered) = call_as(
        router,
        REGION,
        &access_key_id,
        "Encrypt",
        &json!({"KeyId": key_arn, "Plaintext": b64(PAYLOAD)}),
    )
    .await;
    let served = if a_member {
        row.served_while_a_member
    } else {
        row.served_while_standalone
    };
    if served {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the conditioned grant to admit the use, got {status} with \
             {answered}"
        );
        assert!(
            answered["CiphertextBlob"].is_string(),
            "case {case:?}: expected a sealed payload, got {answered}"
        );
    } else {
        assert_eq!(
            status, 400,
            "case {case:?}: expected the use to be refused, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "AccessDeniedException",
            "case {case:?}: expected the modelled authorization refusal, got {answered}"
        );
    }
}

/// The id of an organization this account MANAGES, created by sending AWS Organizations' own
/// `CreateOrganization` over the wire — so the membership the gate reads is the record that
/// service persisted and its own `DescribeOrganization` reports.
async fn created_organization(router: &MultiServiceRouter) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://organizations.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSOrganizationsV20161128.CreateOrganization",
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/organizations/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from_static(b"{}"))
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case \"the organization the account belongs to\": a standalone account may create one, \
         got {status} with {parsed}"
    );
    parsed["Organization"]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case \"the organization the account belongs to\": expected the created \
                 organization's id, got {parsed}"
            )
        })
        .to_string()
}
