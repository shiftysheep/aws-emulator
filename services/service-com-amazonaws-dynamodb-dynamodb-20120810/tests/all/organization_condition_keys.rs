// SPDX-License-Identifier: CC0-1.0

//! What an identity policy conditioned on the ORGANIZATION the caller's account belongs to
//! decides, end to end, through the gate every data-plane call of this service runs.
//!
//! The rule under test: **this gate answers every condition key it publishes from the state
//! that OWNS the answer, so a statement conditioned on one of them reaches a definite outcome
//! rather than the fail-closed "undecided" an unmodelled key leaves.** The two organization
//! keys are owned by AWS Organizations:
//!
//! * `aws:PrincipalOrgID` carries "the identifier of the organization in AWS Organizations to
//!   which the requesting principal belongs", and `aws:ResourceOrgID` the identifier of the
//!   organization the account that owns the accessed resource belongs to (IAM User Guide, *AWS
//!   global condition context keys*). Every table this service holds belongs to the one account
//!   this emulator serves, so both keys carry that account's own organization;
//! * both are "included in the request context only if the principal is a member of an
//!   organization", so an account that belongs to none carries NO value for either — which is a
//!   fact about the account rather than a key this emulator cannot answer, and is why a clause
//!   over one of them is decided from that absence.
//!
//! Whether the account belongs to one is AWS Organizations' own record: a mount records no
//! membership, and `organizations:CreateOrganization` is what puts the account in one. Both
//! worlds are therefore driven here over the wire, and the same table of documents is decided
//! in each.
//!
//! The rows span what the rule generalises over: WHICH key the clause names (the principal's
//! organization, the resource's, and the organization-PATHS key this gate does not answer),
//! the operator family (string equality, a wildcard pattern, the existence test in both
//! directions), whether the value named is the organization the account really belongs to or
//! another one, and the membership in force (none, and one the account manages).
//!
//! Every principal is made with IAM's and STS's own operations beside this service on ONE
//! shared engine, and every data-plane call presents that session's own access key id.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    describe_when_active, error_code, form_encode, ok, query_form, role_session, ACCOUNT,
    POLICY_VERSION, REGION,
};

/// The table every row reads, its one key attribute and the item held under it.
const TABLE: &str = "organization-condition-keys";
const KEY_ATTRIBUTE: &str = "pk";
const ITEM_KEY: &str = "held";

/// The role every row's document is attached to, and the session of it the reads are signed
/// with.
const ROLE: &str = "organization-condition-keys-role";
const SESSION_NAME: &str = "probe";

/// A well-formed organization id that is NOT the one the account belongs to: the shape AWS
/// Organizations publishes for one (`Organization$Id`, pattern `^o-[a-z0-9]{10,32}$`).
const ANOTHER_ORGANIZATION: &str = "o-notthisaccount";

/// One row: the case, the `Condition` block its grant stands under — built from the id of the
/// organization the account belongs to — whether the read is served while the account belongs
/// to NO organization, and whether it is served once it belongs to one.
struct Row {
    case: &'static str,
    condition: fn(&str) -> Value,
    served_while_standalone: bool,
    served_while_a_member: bool,
}

/// The rows of the table (see the module docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The positive control: the same grant with no clause at all is served in both
            // worlds, so every other row's outcome follows from its clause and from nothing
            // about the table, the role or the session.
            case: "an unconditioned grant",
            condition: |_organization| json!({}),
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
            // The existence operator asks whether the request CARRIES the key, which only a
            // principal of an account that belongs to an organization does.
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
            // The table belongs to the account this emulator serves, so the organization that
            // owns the resource is that account's own.
            case: "a grant scoped to the organization that owns the table",
            condition: |organization| json!({"StringEquals": {"aws:ResourceOrgID": organization}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a grant that asks the resource organization key to be absent",
            condition: |_organization| json!({"Null": {"aws:ResourceOrgID": "true"}}),
            served_while_standalone: true,
            served_while_a_member: false,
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
    let (router, _engine) = emulator_with_identity_services();
    seed_table(&router).await;
    let session = role_session(
        &router,
        "the session every row reads as",
        ROLE,
        SESSION_NAME,
        None,
    )
    .await;

    // World one: the account belongs to no organization, which is what a mount records.
    for row in rows() {
        assert_row(&router, &session, &row, ANOTHER_ORGANIZATION, false).await;
    }

    // World two: the account manages an organization of its own, recorded by that service's
    // own `CreateOrganization`.
    let organization = created_organization(&router).await;
    for row in rows() {
        assert_row(&router, &session, &row, &organization, true).await;
    }
}

/// Attach `row`'s grant to the role and assert the read it admits, or does not, for the world
/// `a_member` describes.
async fn assert_row(
    router: &MultiServiceRouter,
    session: &str,
    row: &Row,
    organization: &str,
    a_member: bool,
) {
    let world = if a_member {
        "a member of an organization"
    } else {
        "an account in no organization"
    };
    let case = format!("{} as {world}", row.case);
    let condition = (row.condition)(organization);
    let mut statement = json!({
        "Effect": "Allow",
        "Action": "dynamodb:GetItem",
        "Resource": table_arn(),
    });
    if condition != json!({}) {
        statement["Condition"] = condition.clone();
    }
    let document = json!({"Version": POLICY_VERSION, "Statement": [statement]}).to_string();
    let (status, body) = query_form(
        router,
        "iam",
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=inline&\
             PolicyDocument={}",
            form_encode(ROLE),
            form_encode(&document)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the row's document must be stored, got {status} with {body}"
    );

    let (status, answered) = get_item_as(router, session).await;
    let expected = if a_member {
        row.served_while_a_member
    } else {
        row.served_while_standalone
    };
    if expected {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the conditioned grant to admit the read, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered["Item"][KEY_ATTRIBUTE]["S"].as_str(),
            Some(ITEM_KEY),
            "case {case:?}: expected the item the table holds, got {answered}"
        );
    } else {
        assert_eq!(
            status, 400,
            "case {case:?}: expected the read to be refused, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "AccessDeniedException",
            "case {case:?}: expected the modelled authorization refusal, got {answered}"
        );
    }
}

/// The ARN every row's document names the table by.
fn table_arn() -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/{TABLE}")
}

/// One emulator serving this service beside IAM, STS and AWS Organizations over ONE shared
/// engine: the role and its session are those services' own records, and the organization the
/// account belongs to is AWS Organizations' own.
fn emulator_with_identity_services() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite signs nothing: the `Authorization` header carries only the credential scope,
    // which is where a service reads the caller's access key id — as the shared harness does.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Create [`TABLE`] and write the one item every row reads, as the account's own credential.
async fn seed_table(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "AttributeDefinitions": [{"AttributeName": KEY_ATTRIBUTE, "AttributeType": "S"}],
            "KeySchema": [{"AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    // A create is owed its clock span before the table serves data-plane calls, so the wait is
    // for the CONDITION the shared harness polls for rather than for a span.
    describe_when_active(router, "the table every row reads", TABLE).await;
    ok(
        router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {KEY_ATTRIBUTE: {"S": ITEM_KEY}},
        }),
    )
    .await;
}

/// `GetItem` for that one item, presented as signed with `access_key_id`.
async fn get_item_as(router: &MultiServiceRouter, access_key_id: &str) -> (u16, Value) {
    let body = json!({
        "TableName": TABLE,
        "Key": {KEY_ATTRIBUTE: {"S": ITEM_KEY}},
    });
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("dynamodb.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", "DynamoDB_20120810.GetItem")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/dynamodb/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The id of an organization this account MANAGES, created by sending AWS Organizations' own
/// `CreateOrganization` over the wire — so the membership the gate reads is the record that
/// service persisted and its own `DescribeOrganization` reports.
async fn created_organization(router: &MultiServiceRouter) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("organizations.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSOrganizationsV20161128.CreateOrganization",
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/organizations/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from_static(b"{}"))
        .expect("a well-formed request");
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
