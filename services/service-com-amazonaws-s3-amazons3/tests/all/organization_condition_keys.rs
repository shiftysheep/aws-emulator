// SPDX-License-Identifier: CC0-1.0

//! What a policy conditioned on the ORGANIZATION the caller's account belongs to decides,
//! end to end, through the gate every request of this service runs.
//!
//! The rule under test: **this gate answers every condition key it publishes from the state
//! that OWNS the answer, so a statement conditioned on one of them reaches a definite outcome
//! rather than the fail-closed "undecided" an unmodelled key leaves.** The two organization
//! keys are owned by AWS Organizations:
//!
//! * `aws:PrincipalOrgID` carries "the identifier of the organization in AWS Organizations to
//!   which the requesting principal belongs", and `aws:ResourceOrgID` the identifier of the
//!   organization the account that owns the accessed resource belongs to (AWS General
//!   Reference, *Global condition context keys*). This emulator serves ONE account and that
//!   account owns every bucket it holds — the fact `aws:ResourceAccount` is answered from — so
//!   both keys carry that account's own organization;
//! * both are "included in the request context only if the principal is a member of an
//!   organization", so an account that belongs to none carries NO value for either — a fact
//!   about the account rather than a key this emulator cannot answer, which is why a clause
//!   over one of them is decided from that absence.
//!
//! Whether the account belongs to one is AWS Organizations' own record: a mount records no
//! membership, and `organizations:CreateOrganization` is what puts the account in one. Both
//! worlds are therefore driven here over the wire, and the same tables are decided in each.
//!
//! The rows span what the rule generalises over: WHICH key the clause names (the principal's
//! organization, the resource's, and the organization-PATHS key this gate does not answer),
//! the operator family (string equality, a wildcard pattern, the existence test in both
//! directions), whether the value named is the organization the account really belongs to or
//! another one, WHICH document carries the clause (the bucket's own policy and the calling
//! identity's), the effect that document states (a `Deny` of the bucket owner, a grant to an
//! IAM user) and the membership in force (none, and one the account manages).
//!
//! The harness is [`super::credential_scoped_authorization`]'s, shared rather than re-derived:
//! S3 beside IAM, STS and AWS Organizations over ONE shared engine.

use serde_json::{json, Value};

use super::credential_scoped_authorization::{Emulator, ACCOUNT_KEY};

/// The bucket every row acts on, the object it reads and what that object holds.
const BUCKET: &str = "organization-condition-keys";
const KEY: &str = "reports/held.csv";
const BODY: &[u8] = b"the object the organization perimeter is written over";

/// The code S3 answers an authorization refusal with (Amazon S3 "Error responses":
/// `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";

/// A well-formed organization id that is NOT the one the account belongs to: the shape AWS
/// Organizations publishes for one (`Organization$Id`, pattern `^o-[a-z0-9]{10,32}$`).
const ANOTHER_ORGANIZATION: &str = "o-notthisaccount";

/// One row: the case, the `Condition` block the statement stands under — built from the id of
/// the organization the account belongs to — and what the read answers in each world.
struct Row {
    case: &'static str,
    condition: fn(&str) -> Value,
    /// Whether the read is SERVED while the account belongs to no organization.
    served_while_standalone: bool,
    /// Whether it is served once the account belongs to one.
    served_while_a_member: bool,
}

/// The rows the bucket's own policy is written over: each is one conditioned `Deny` of the
/// object read, naming the account's root — the one statement that refuses the bucket owner
/// itself, so a row's answer is decided by its clause and by nothing else.
fn deny_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a deny that asks the organization key to be absent",
            condition: |_organization| json!({"Null": {"aws:PrincipalOrgID": "true"}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a deny that asks the organization key to be carried",
            condition: |_organization| json!({"Null": {"aws:PrincipalOrgID": "false"}}),
            served_while_standalone: true,
            served_while_a_member: false,
        },
        Row {
            case: "a deny naming the organization the account belongs to",
            condition: |organization| json!({"StringEquals": {"aws:PrincipalOrgID": organization}}),
            served_while_standalone: true,
            served_while_a_member: false,
        },
        Row {
            case: "a deny naming another organization",
            condition: |_organization| {
                json!({"StringEquals": {"aws:PrincipalOrgID": ANOTHER_ORGANIZATION}})
            },
            served_while_standalone: true,
            served_while_a_member: true,
        },
        Row {
            case: "a deny naming every organization id by pattern",
            condition: |_organization| json!({"StringLike": {"aws:PrincipalOrgID": "o-*"}}),
            served_while_standalone: true,
            served_while_a_member: false,
        },
        Row {
            // The bucket belongs to the account this emulator serves, so the organization that
            // owns the resource is that account's own.
            case: "a deny naming the organization that owns the bucket",
            condition: |organization| json!({"StringEquals": {"aws:ResourceOrgID": organization}}),
            served_while_standalone: true,
            served_while_a_member: false,
        },
        Row {
            case: "a deny that asks the resource organization key to be absent",
            condition: |_organization| json!({"Null": {"aws:ResourceOrgID": "true"}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            // The negative control: where in an organization's hierarchy the account sits is
            // not a fact this gate answers, so the clause stays UNDECIDED — and this service
            // does not let an undecided `Deny` refuse, in either world.
            case: "a deny over a key this gate does not answer",
            condition: |organization| {
                json!({
                    "ForAnyValue:StringLike": {
                        "aws:PrincipalOrgPaths": format!("{organization}/*"),
                    },
                })
            },
            served_while_standalone: true,
            served_while_a_member: true,
        },
    ]
}

/// The rows the calling IDENTITY's own policy is written over: each is one conditioned grant of
/// the object read to an IAM user that carries no other document, so the read is served only
/// where the clause holds.
fn grant_rows() -> Vec<Row> {
    vec![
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
            case: "a grant that asks the organization key to be carried",
            condition: |_organization| json!({"Null": {"aws:PrincipalOrgID": "false"}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
        Row {
            case: "a grant scoped to the organization that owns the bucket",
            condition: |organization| json!({"StringEquals": {"aws:ResourceOrgID": organization}}),
            served_while_standalone: false,
            served_while_a_member: true,
        },
    ]
}

/// RULE: a `Deny` in the BUCKET's own policy conditioned on either organization key reaches a
/// definite outcome, decided by the membership AWS Organizations holds for this account.
#[tokio::test]
async fn a_bucket_policy_is_decided_against_the_organization_the_account_belongs_to() {
    let emulator = Emulator::new();
    seed_bucket(&emulator).await;

    for row in deny_rows() {
        let document = denying(&emulator, (row.condition)(ANOTHER_ORGANIZATION)).await;
        assert_read(&emulator, ACCOUNT_KEY, &row, false, &document).await;
    }

    let organization = emulator.created_organization().await;
    for row in deny_rows() {
        let document = denying(&emulator, (row.condition)(&organization)).await;
        assert_read(&emulator, ACCOUNT_KEY, &row, true, &document).await;
    }
}

/// RULE: the same for a GRANT in the calling identity's own policy — the shape a data-perimeter
/// permission is really written in, which an undecided key withholds entirely.
#[tokio::test]
async fn an_identity_policy_is_decided_against_the_organization_the_account_belongs_to() {
    let emulator = Emulator::new();
    seed_bucket(&emulator).await;
    let (user, access_key_id) = reader(&emulator).await;

    for row in grant_rows() {
        let document = granting(&emulator, &user, (row.condition)(ANOTHER_ORGANIZATION)).await;
        assert_read(&emulator, &access_key_id, &row, false, &document).await;
    }

    let organization = emulator.created_organization().await;
    for row in grant_rows() {
        let document = granting(&emulator, &user, (row.condition)(&organization)).await;
        assert_read(&emulator, &access_key_id, &row, true, &document).await;
    }
}

/// Read the object as `access_key_id` and assert the outcome the row states for this world.
async fn assert_read(
    emulator: &Emulator,
    access_key_id: &str,
    row: &Row,
    a_member: bool,
    document: &str,
) {
    let world = if a_member {
        "a member of an organization"
    } else {
        "an account in no organization"
    };
    let case = format!("{} as {world}", row.case);
    let served = if a_member {
        row.served_while_a_member
    } else {
        row.served_while_standalone
    };
    let read = emulator
        .s3(access_key_id, "GET", &format!("/{BUCKET}/{KEY}"), b"")
        .await;
    if served {
        assert_eq!(
            (read.status, read.body.as_str()),
            (200, String::from_utf8_lossy(BODY).as_ref()),
            "case {case:?}: expected the object the policy {document} leaves readable, got {} \
             with {}",
            read.status,
            read.body
        );
    } else {
        assert_eq!(
            read.status, 403,
            "case {case:?}: expected the policy {document} to refuse the read, got {} with {}",
            read.status, read.body
        );
        assert_eq!(
            read.error_code(),
            ACCESS_DENIED,
            "case {case:?}: expected S3's own refusal class, got {}",
            read.body
        );
    }
}

/// Create [`BUCKET`] and write [`KEY`] into it, as the account's own credential.
async fn seed_bucket(emulator: &Emulator) {
    let created = emulator
        .s3(ACCOUNT_KEY, "PUT", &format!("/{BUCKET}"), b"")
        .await;
    assert_eq!(
        created.status, 200,
        "the bucket every row reads must be created, got {} with {}",
        created.status, created.body
    );
    let written = emulator
        .s3(ACCOUNT_KEY, "PUT", &format!("/{BUCKET}/{KEY}"), BODY)
        .await;
    assert_eq!(
        written.status, 200,
        "the object every row reads must be stored, got {} with {}",
        written.status, written.body
    );
}

/// Store a bucket policy whose one statement DENIES the object read to the account's own root
/// — the principal every credential of this account is also named by — under `condition`, and
/// answer the document stored.
async fn denying(emulator: &Emulator, condition: Value) -> String {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ConditionedDeny",
            "Effect": "Deny",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id())},
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            "Condition": condition,
        }],
    })
    .to_string();
    let stored = emulator
        .s3(
            ACCOUNT_KEY,
            "PUT",
            &format!("/{BUCKET}?policy"),
            document.as_bytes(),
        )
        .await;
    assert_eq!(
        stored.status, 204,
        "the document {document} must be stored, got {} with {}",
        stored.status, stored.body
    );
    document
}

/// Replace the inline policy of `user` with one statement GRANTING the object read under
/// `condition`, and answer the document stored.
async fn granting(emulator: &Emulator, user: &str, condition: Value) -> String {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ConditionedGrant",
            "Effect": "Allow",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            "Condition": condition,
        }],
    })
    .to_string();
    let (status, body) = emulator
        .query(
            ACCOUNT_KEY,
            "iam",
            "2010-05-08",
            "PutUserPolicy",
            &[
                ("UserName", user.to_string()),
                ("PolicyName", "scoped".to_string()),
                ("PolicyDocument", document.clone()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "the document {document} must be stored, got {status} with {body}"
    );
    document
}

/// An IAM user carrying no document yet, and the access key id its requests present: the
/// principal whose own policy every grant row is written on.
async fn reader(emulator: &Emulator) -> (String, String) {
    let user = "organization-perimeter-reader";
    let (status, body) = emulator
        .query(
            ACCOUNT_KEY,
            "iam",
            "2010-05-08",
            "CreateUser",
            &[("UserName", user.to_string())],
        )
        .await;
    assert_eq!(
        status, 200,
        "the user every grant row is written on must be created, got {status} with {body}"
    );
    let (status, body) = emulator
        .query(
            ACCOUNT_KEY,
            "iam",
            "2010-05-08",
            "CreateAccessKey",
            &[("UserName", user.to_string())],
        )
        .await;
    assert_eq!(
        status, 200,
        "an access key for that user must be vended, got {status} with {body}"
    );
    let access_key_id = super::credential_scoped_authorization::element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("CreateAccessKey must answer an AccessKeyId, got {body}"));
    (user.to_string(), access_key_id)
}
