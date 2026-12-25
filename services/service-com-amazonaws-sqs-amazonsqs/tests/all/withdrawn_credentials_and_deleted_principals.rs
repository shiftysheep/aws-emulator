// SPDX-License-Identifier: CC0-1.0

//! What Amazon SQS answers a credential that resolves to NO principal of this account, and
//! what a stored queue `Policy` naming an identity the account no longer holds READS BACK AS.
//!
//! Two rules, both about an identity that has GONE rather than about any one operation:
//!
//! 1. **A request presenting a credential the account will not accept is refused ahead of
//!    every operation, as an unresolved credential.** Such a credential authenticates
//!    nothing: no principal is resolved from it, so no document is collected for it and no
//!    action is authorized — which is why the answer is the class and the sentence AWS's front
//!    door gives a credential that resolves to nothing ("The security token included in the
//!    request is invalid.", HTTP 403) and never an authorization denial, the answer a KNOWN
//!    principal gets for an action its policies do not permit. Three credentials are in that
//!    position: an access key the account holds whose `Status` it has moved off `Active`
//!    ("Inactive means that the key cannot be used", `UpdateAccessKey$Status`), a session
//!    standing on an IAM user the account has deleted, and a session of a role it has
//!    deleted.
//! 2. **A stored `Principal` naming an IAM entity of this account reads back as that entity's
//!    unique id once the account no longer holds it.** "When you save a policy that contains a
//!    principal, AWS transforms the principal's ARN into the principal's underlying unique ID",
//!    and "if you delete the principal entity, the principal ID in the policy is no longer
//!    valid" (IAM User Guide, *Principals*), so a saved statement names the ENTITY that stood
//!    at the ARN rather than the ARN's text: the ARN while that entity is held, and the
//!    entity's own `UserId`/`RoleId` once it is gone — including when an entity has been
//!    created at the same ARN again, which is a different principal carrying a new unique id.
//!
//! The rows span what the rules generalise over: the KIND of credential presented (a
//! long-term key, a `GetSessionToken` session, an `AssumeRole` session, the account's own
//! published credential), what became of the identity behind it (nothing, deactivated,
//! deleted), the operation the request names (an attribute read and a data-plane send, so
//! neither rule is one operation's), and — for the second rule — the kind of entity the
//! statement names (a user, a role), where the value stands (alone, in a list, under
//! `NotPrincipal`), the values the rule does not touch (a live ARN, the account's root, the
//! wildcard) and whether an entity has been created at that ARN again.
//!
//! Nothing is seeded into another service's store by hand: the users, roles, keys and
//! sessions are made and removed through IAM's and STS's own operations, mounted beside this
//! service on one engine, and the Amazon SQS calls carry the credential's access key id the
//! way a client does. The harness is [`super::queue_policy_authorization`]'s, shared rather
//! than re-derived.

use serde_json::{json, Value};

use super::queue_policy_authorization::{Emulator, OWNER_KEY};
use super::support::{
    account, error_code, expected_arn, message_of, xml_element, QUERY_API_VERSION,
};

/// The class this endpoint names a credential that resolves to no principal by on its JSON
/// request form: the class an `awsJson` front door gives a credential that is not valid where
/// it was presented. Spelled out here rather than imported, because the NAME is the
/// requirement.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries, as AWS words it: fixed text naming nothing of the
/// request, so a caller presenting a credential this account will not accept learns nothing
/// about the account from it.
const INVALID_TOKEN_SENTENCE: &str = "The security token included in the request is invalid.";

/// The status it carries.
const FORBIDDEN: u16 = 403;

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// A document allowing every Amazon SQS and AWS STS action, so nothing a row observes is
/// decided by a missing grant.
fn allow_everything() -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{"Effect": "Allow", "Action": ["sqs:*", "sts:*"], "Resource": "*"}],
    })
}

/// A trust policy letting the account assume the role.
fn trust_policy() -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// What became of the identity behind the credential a row presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The identity is still held, so the credential resolves.
    Held,
    /// The account moved the access key's `Status` off `Active`.
    Deactivated,
    /// The account deleted the identity the credential speaks for.
    Deleted,
}

/// One row of the credential table: the kind of credential, what became of the identity
/// behind it, and whether the call it signs is served.
struct CredentialRow {
    case: &'static str,
    name: &'static str,
    /// How the credential is minted, and what withdrawing it does.
    kind: Kind,
    standing: Standing,
    served: bool,
}

/// The kinds of credential a request to this endpoint can present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The account's own published credential, which no call of a caller's can withdraw.
    AccountOwn,
    /// An IAM user's long-term access key.
    LongTerm,
    /// A `GetSessionToken` session, which stands on the IAM user that minted it.
    SessionToken,
    /// An `AssumeRole` session, which stands on the role it was assumed from.
    AssumedRole,
}

/// Mint the credential a row presents and bring the identity behind it to the row's standing,
/// answering the access key id to sign with.
async fn credential(emulator: &Emulator, row: &CredentialRow) -> String {
    match row.kind {
        Kind::AccountOwn => OWNER_KEY.to_string(),
        Kind::LongTerm => {
            let (_, key) = emulator
                .user(row.case, row.name, Some(&allow_everything()), &[])
                .await;
            withdraw_user(emulator, row, &key).await;
            key
        }
        Kind::SessionToken => {
            let (_, key) = emulator
                .user(row.case, row.name, Some(&allow_everything()), &[])
                .await;
            let session = session_token(emulator, row.case, &key).await;
            withdraw_user(emulator, row, &key).await;
            session
        }
        Kind::AssumedRole => {
            let session = assumed_role_session(emulator, row.case, row.name).await;
            if row.standing == Standing::Deleted {
                withdraw_role(emulator, row.case, row.name, true).await;
            }
            session
        }
    }
}

/// Delete the role `role_name`, with the inline policy it carries when `inline` says it has
/// one: the two calls a client has to make, in the order `DeleteRole` requires ("you must
/// delete the items attached to the role manually, or the deletion fails") — and then the
/// propagation of that going to the services that resolve a credential, which the account owes
/// a span for and this suite crosses on the emulator's own clock
/// (`Emulator::past_the_withdrawal_propagation`): the credentials the role had issued keep
/// resolving until it is up, and what every case here reads is the far side of it.
async fn withdraw_role(emulator: &Emulator, case: &str, role_name: &str, inline: bool) {
    if inline {
        emulator
            .iam(
                case,
                "DeleteRolePolicy",
                &[
                    ("RoleName", role_name.to_string()),
                    ("PolicyName", "granted".to_string()),
                ],
            )
            .await;
    }
    emulator
        .iam(case, "DeleteRole", &[("RoleName", role_name.to_string())])
        .await;
    emulator.past_the_withdrawal_propagation();
}

/// Bring the IAM user `row.name` to the row's standing: its key deactivated, or the user (and
/// the key it holds) deleted.
async fn withdraw_user(emulator: &Emulator, row: &CredentialRow, access_key_id: &str) {
    match row.standing {
        Standing::Held => {}
        Standing::Deactivated => {
            emulator
                .iam(
                    row.case,
                    "UpdateAccessKey",
                    &[
                        ("UserName", row.name.to_string()),
                        ("AccessKeyId", access_key_id.to_string()),
                        ("Status", "Inactive".to_string()),
                    ],
                )
                .await;
        }
        Standing::Deleted => {
            emulator
                .iam(
                    row.case,
                    "DeleteUserPolicy",
                    &[
                        ("UserName", row.name.to_string()),
                        ("PolicyName", "inline".to_string()),
                    ],
                )
                .await;
            emulator
                .iam(
                    row.case,
                    "DeleteAccessKey",
                    &[
                        ("UserName", row.name.to_string()),
                        ("AccessKeyId", access_key_id.to_string()),
                    ],
                )
                .await;
            emulator
                .iam(
                    row.case,
                    "DeleteUser",
                    &[("UserName", row.name.to_string())],
                )
                .await;
            // The going of the user reaches a credential it had issued one propagation span
            // later, crossed here on the emulator's own clock (see [`withdraw_role`]).
            emulator.past_the_withdrawal_propagation();
        }
    }
}

/// A `GetSessionToken` session of the IAM user holding `access_key_id`, minted with that
/// user's own long-term credential as AWS requires, and answered as its access key id.
async fn session_token(emulator: &Emulator, case: &str, access_key_id: &str) -> String {
    let (status, body) = emulator
        .query_as(access_key_id, "sts", "2011-06-15", "GetSessionToken", &[])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetSessionToken to succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: GetSessionToken answered {body}"))
}

/// A role allowed every Amazon SQS action, assumed by the account, answered as the session's
/// access key id.
async fn assumed_role_session(emulator: &Emulator, case: &str, role_name: &str) -> String {
    emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust_policy().to_string()),
            ],
        )
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", "granted".to_string()),
                ("PolicyDocument", allow_everything().to_string()),
            ],
        )
        .await;
    let (status, body) = emulator
        .query_as(
            OWNER_KEY,
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{}:role/{role_name}", account()),
                ),
                ("RoleSessionName", "probe".to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AssumeRole to succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered {body}"))
}

/// RULE 1: a credential that resolves to no principal of this account is refused ahead of
/// every operation, as an unresolved credential rather than as an authorization denial.
#[tokio::test]
async fn a_credential_that_resolves_to_nobody_is_refused_before_any_operation() {
    let rows = [
        CredentialRow {
            case: "the account's own published credential",
            name: "unused",
            kind: Kind::AccountOwn,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a long-term key of a user the account still holds",
            name: "withdrawn-live-user",
            kind: Kind::LongTerm,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a long-term key the account has deactivated",
            name: "withdrawn-inactive-user",
            kind: Kind::LongTerm,
            standing: Standing::Deactivated,
            served: false,
        },
        CredentialRow {
            case: "a session token of a user the account still holds",
            name: "withdrawn-live-session",
            kind: Kind::SessionToken,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a session token of a user the account has deleted",
            name: "withdrawn-deleted-user",
            kind: Kind::SessionToken,
            standing: Standing::Deleted,
            served: false,
        },
        CredentialRow {
            case: "a session of a role the account still holds",
            name: "withdrawn-live-role",
            kind: Kind::AssumedRole,
            standing: Standing::Held,
            served: true,
        },
        CredentialRow {
            case: "a session of a role the account has deleted",
            name: "withdrawn-deleted-role",
            kind: Kind::AssumedRole,
            standing: Standing::Deleted,
            served: false,
        },
    ];

    for row in &rows {
        let emulator = Emulator::new();
        let url = emulator.queue(row.case, "withdrawn-credentials").await;
        let key = credential(&emulator, row).await;
        // Both halves of this endpoint's surface: a report of the queue and a data-plane
        // send, because the rule is about the credential and not about the operation.
        let calls: [(&str, Value); 2] = [
            (
                "GetQueueAttributes",
                json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
            ),
            (
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": "probe"}),
            ),
        ];
        for (operation, body) in calls {
            let (status, answered) = emulator.sqs(&key, operation, &body).await;
            if row.served {
                assert_eq!(
                    status, 200,
                    "case {:?} ({operation}): expected the call to be served, got {status} with \
                     {answered}",
                    row.case
                );
                continue;
            }
            let observed = (status, error_code(&answered), message_of(&answered));
            let expected = (
                FORBIDDEN,
                UNRECOGNIZED_CLIENT.to_string(),
                INVALID_TOKEN_SENTENCE.to_string(),
            );
            assert_eq!(
                observed, expected,
                "case {:?} ({operation}): expected the unresolved-credential refusal, got \
                 {observed:?} with {answered}",
                row.case
            );
        }
    }
}

/// The REQUEST FORM a row presents the credential in. This endpoint serves one api on two of
/// them — the JSON wire a current SDK sends and the AWS Query form an older one still does —
/// and the refusal is a fact of the credential rather than of the form, so both must state it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestForm {
    /// `awsJson1_0`: the class in the body's `__type`, with the legacy query code reported
    /// beside it for a caller that asked for that report.
    Json,
    /// The AWS Query form: the same class stated as the legacy `<Code>` of its XML envelope,
    /// which is the only name a query-era client knows it by.
    Query,
}

/// One probe of the form table: the request form, and the operation it names.
struct FormRow {
    case: &'static str,
    form: RequestForm,
    operation: &'static str,
}

/// The legacy query code this endpoint names an unresolved credential by, which is the name
/// the AWS Query form's `<Code>` states and the JSON wire reports beside the class above.
/// Spelled out rather than imported, because the NAME is the requirement.
const INVALID_CLIENT_TOKEN_ID: &str = "InvalidClientTokenId";

/// Make the call `row` names with `access_key_id`, in the row's own request form, and answer
/// its status, the class it named and the sentence it carried.
async fn probed(
    emulator: &Emulator,
    row: &FormRow,
    access_key_id: &str,
    url: &str,
) -> (u16, String, String) {
    match row.form {
        RequestForm::Json => {
            let body = match row.operation {
                "SendMessage" => json!({"QueueUrl": url, "MessageBody": "probe"}),
                "GetQueueAttributes" => json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
                other => panic!("case {:?}: no request body is written for {other}", row.case),
            };
            let (status, answered) = emulator.sqs(access_key_id, row.operation, &body).await;
            (status, error_code(&answered), message_of(&answered))
        }
        RequestForm::Query => {
            let fields: Vec<(&str, String)> = match row.operation {
                "SendMessage" => vec![
                    ("QueueUrl", url.to_string()),
                    ("MessageBody", "probe".to_string()),
                ],
                "GetQueueAttributes" => vec![
                    ("QueueUrl", url.to_string()),
                    ("AttributeName.1", "QueueArn".to_string()),
                ],
                other => panic!("case {:?}: no form body is written for {other}", row.case),
            };
            let (status, body) = emulator
                .query_as(
                    access_key_id,
                    "sqs",
                    QUERY_API_VERSION,
                    row.operation,
                    &fields,
                )
                .await;
            (
                status,
                xml_element(&body, "Code").unwrap_or_default(),
                xml_element(&body, "Message").unwrap_or_default(),
            )
        }
    }
}

/// RULE: a credential that resolves to no principal of this account is refused for what the
/// CREDENTIAL is, so the refusal is stated in whichever request form presented it — the JSON
/// wire's class and the AWS Query form's legacy `<Code>` for the same class, both with the
/// sentence AWS's credential-resolution stage carries and the same status — while the very same
/// calls are served in both forms while the principal stands.
#[tokio::test]
async fn an_unresolved_credential_is_refused_in_either_request_form() {
    let rows = [
        FormRow {
            case: "a data-plane send on the JSON wire",
            form: RequestForm::Json,
            operation: "SendMessage",
        },
        FormRow {
            case: "an attribute read on the JSON wire",
            form: RequestForm::Json,
            operation: "GetQueueAttributes",
        },
        FormRow {
            case: "a data-plane send on the AWS Query form",
            form: RequestForm::Query,
            operation: "SendMessage",
        },
        FormRow {
            case: "an attribute read on the AWS Query form",
            form: RequestForm::Query,
            operation: "GetQueueAttributes",
        },
    ];

    let role_name = "withdrawn-either-form";
    for row in &rows {
        let emulator = Emulator::new();
        let url = emulator.queue(row.case, "withdrawn-either-form").await;
        let key = assumed_role_session(&emulator, row.case, role_name).await;

        // The positive control: the very same call, in the very same form, is served while the
        // account still holds the role the session was assumed from.
        let served = probed(&emulator, row, &key, &url).await;
        assert_eq!(
            served.0, 200,
            "case {:?}: the live session's call must be served, got {served:?}",
            row.case
        );

        // The role goes, so the session speaks for nobody.
        withdraw_role(&emulator, row.case, role_name, true).await;

        let refused = probed(&emulator, row, &key, &url).await;
        let expected = match row.form {
            RequestForm::Json => UNRECOGNIZED_CLIENT,
            RequestForm::Query => INVALID_CLIENT_TOKEN_ID,
        };
        assert_eq!(
            (refused.0, refused.1.as_str(), refused.2.as_str()),
            (FORBIDDEN, expected, INVALID_TOKEN_SENTENCE),
            "case {:?}: expected the unresolved-credential refusal, got {refused:?}",
            row.case
        );
    }
}

/// One row of the path table: the path the account holds the role under, and which spelling the
/// statement names it by.
struct PathRow {
    case: &'static str,
    role_name: &'static str,
    path: &'static str,
    /// Whether the statement names the ARN of a SESSION of the role rather than the role's own.
    names_the_session: bool,
}

/// The session name every row of that table assumes its role under.
const PATH_SESSION: &str = "pathed";

/// RULE: a saved statement binds to the ENTITY the account holds at the ARN it names, whatever
/// path that role is held under and whichever spelling names it — the role's own ARN carries the
/// path and the ARN of a session of it does not ("the ARN of the temporary security credentials
/// that are returned from the AssumeRole action", `AssumedRoleUser$Arn`) — so the statement admits
/// a session of that role while the account holds it, the credential is refused once the role is
/// gone, and the statement then reads back as that role's unique id, with the session's own name
/// after it where the statement named the session.
#[tokio::test]
async fn a_statement_naming_a_role_binds_it_whatever_path_holds_it() {
    let rows = [
        PathRow {
            case: "a role at the default path, named by its ARN",
            role_name: "withdrawn-path-default",
            path: "/",
            names_the_session: false,
        },
        PathRow {
            case: "a role at the default path, named by its session ARN",
            role_name: "withdrawn-path-default-session",
            path: "/",
            names_the_session: true,
        },
        PathRow {
            case: "a role under a nested path, named by its ARN",
            role_name: "withdrawn-path-nested",
            path: "/teams/platform/",
            names_the_session: false,
        },
        PathRow {
            case: "a role under a nested path, named by its session ARN",
            role_name: "withdrawn-path-nested-session",
            path: "/teams/platform/",
            names_the_session: true,
        },
    ];

    for row in &rows {
        let emulator = Emulator::new();
        let url = emulator.queue(row.case, "withdrawn-pathed-role").await;
        // The role carries NO identity grant at all, so the queue's own statement is the only
        // thing that can admit a session of it.
        let created = emulator
            .iam(
                row.case,
                "CreateRole",
                &[
                    ("RoleName", row.role_name.to_string()),
                    ("Path", row.path.to_string()),
                    ("AssumeRolePolicyDocument", trust_policy().to_string()),
                ],
            )
            .await;
        let role_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered {created}", row.case));
        let role_id = xml_element(&created, "RoleId")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered no RoleId", row.case));
        assert!(
            role_arn.ends_with(&format!(":role{}{}", row.path, row.role_name)),
            "case {:?}: the role must be held at the path it was created under, got {role_arn:?}",
            row.case
        );
        // Which spelling the statement names the principal by, and the value a read must report
        // once the role is gone: a session's ARN omits the role's path (`AssumedRoleUser$Arn`)
        // and binds to the role's id with the session's own name after it.
        let session_arn = format!(
            "arn:aws:sts::{}:assumed-role/{}/{PATH_SESSION}",
            account(),
            row.role_name
        );
        let (named, expected) = match row.names_the_session {
            true => (session_arn, format!("{role_id}:{PATH_SESSION}")),
            false => (role_arn.clone(), role_id.clone()),
        };
        emulator
            .set_policy(
                row.case,
                &url,
                &json!({
                    "Version": POLICY_VERSION,
                    "Statement": [statement("Principal", json!(named))],
                }),
            )
            .await;

        let (status, body) = emulator
            .query_as(
                OWNER_KEY,
                "sts",
                "2011-06-15",
                "AssumeRole",
                &[
                    ("RoleArn", role_arn.clone()),
                    ("RoleSessionName", PATH_SESSION.to_string()),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected AssumeRole to succeed, got {status} {body}",
            row.case
        );
        let key = xml_element(&body, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {:?}: AssumeRole answered no AccessKeyId", row.case));

        // The statement alone admits the session while the role stands.
        emulator
            .sqs_ok(
                row.case,
                &key,
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": "probe"}),
            )
            .await;

        withdraw_role(&emulator, row.case, row.role_name, false).await;

        let (status, answered) = emulator
            .sqs(
                &key,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": "probe"}),
            )
            .await;
        let refused = (status, error_code(&answered), message_of(&answered));
        assert_eq!(
            (refused.0, refused.1.as_str(), refused.2.as_str()),
            (FORBIDDEN, UNRECOGNIZED_CLIENT, INVALID_TOKEN_SENTENCE),
            "case {:?}: expected the unresolved-credential refusal, got {refused:?} with \
             {answered}",
            row.case
        );

        let reported = emulator.attributes(row.case, &url).await;
        let document = reported
            .get("Policy")
            .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case));
        let named = principal_values(document);
        assert_eq!(
            named,
            vec![expected.clone()],
            "case {:?}: expected the deleted role's unique id {expected:?}, got {named:?}",
            row.case
        );
    }
}

/// One row of the stored-principal table: the statements the queue policy carries, and what
/// each principal value must read back as once the entities named below are deleted.
struct PrincipalRow {
    case: &'static str,
    /// The statements, built from the live ARNs of the user and the role this row makes.
    statements: fn(&str, &str) -> Value,
    /// The values the read must report, built from the user's and the role's unique ids and
    /// their ARNs.
    expected: fn(&Held) -> Vec<String>,
}

/// The unique ids the account holds the entities a row names under, which are what a stored
/// principal naming one of them reads back as while that entity is gone.
struct Held {
    user_id: String,
    role_id: String,
}

/// Every `AWS` principal value `document` names, in the order it names them.
fn principal_values(document: &str) -> Vec<String> {
    let parsed: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    let mut named = Vec::new();
    let statements = parsed
        .get("Statement")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for statement in statements {
        for element in ["Principal", "NotPrincipal"] {
            let Some(aws) = statement.get(element).and_then(|value| value.get("AWS")) else {
                continue;
            };
            match aws {
                Value::String(value) => named.push(value.clone()),
                Value::Array(values) => named.extend(
                    values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string),
                ),
                _ => {}
            }
        }
    }
    named
}

/// RULE 2: a stored `Principal` naming an IAM entity of this account reads back as that
/// entity's unique id while the account holds no entity at that ARN, and as the ARN again
/// once it holds one there.
#[tokio::test]
async fn a_stored_principal_reads_back_as_the_unique_id_of_the_entity_that_is_gone() {
    let rows = [
        PrincipalRow {
            case: "a user principal, alone",
            statements: |user, _role| json!([statement("Principal", json!(user))]),
            expected: |held| vec![held.user_id.clone()],
        },
        PrincipalRow {
            case: "a role principal, alone",
            statements: |_user, role| json!([statement("Principal", json!(role))]),
            expected: |held| vec![held.role_id.clone()],
        },
        PrincipalRow {
            case: "both, in one list",
            statements: |user, role| json!([statement("Principal", json!([user, role]))]),
            expected: |held| vec![held.user_id.clone(), held.role_id.clone()],
        },
        PrincipalRow {
            case: "a user principal under the complement element",
            statements: |user, _role| json!([statement("NotPrincipal", json!(user))]),
            expected: |held| vec![held.user_id.clone()],
        },
        PrincipalRow {
            case: "the values the rule does not touch: the account's root and the wildcard",
            statements: |_user, _role| {
                json!([statement(
                    "Principal",
                    json!([format!("arn:aws:iam::{}:root", account()), "*"])
                )])
            },
            expected: |_held| {
                vec![format!("arn:aws:iam::{}:root", account()), "*".to_string()]
            },
        },
        PrincipalRow {
            case: "one statement per entity, so the walk reaches both",
            statements: |user, role| {
                json!([
                    statement("Principal", json!(user)),
                    statement("Principal", json!(role)),
                ])
            },
            expected: |held| vec![held.user_id.clone(), held.role_id.clone()],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let queue = format!("stored-principals-{index}");
        let url = emulator.queue(row.case, &queue).await;
        let user_name = format!("stored-user-{index}");
        let role_name = format!("stored-role-{index}");
        let created = emulator
            .iam(
                row.case,
                "CreateUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        let user_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {:?}: CreateUser answered {created}", row.case));
        let user_id = xml_element(&created, "UserId")
            .unwrap_or_else(|| panic!("case {:?}: CreateUser answered {created}", row.case));
        let created = emulator
            .iam(
                row.case,
                "CreateRole",
                &[
                    ("RoleName", role_name.clone()),
                    ("AssumeRolePolicyDocument", trust_policy().to_string()),
                ],
            )
            .await;
        let role_arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered {created}", row.case));
        let role_id = xml_element(&created, "RoleId")
            .unwrap_or_else(|| panic!("case {:?}: CreateRole answered {created}", row.case));
        let held = Held { user_id, role_id };

        let document = json!({
            "Version": POLICY_VERSION,
            "Statement": (row.statements)(&user_arn, &role_arn),
        });
        emulator.set_policy(row.case, &url, &document).await;

        // While both entities are held, the read reports the ARNs the caller submitted.
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        let submitted = principal_values(&document.to_string());
        assert_eq!(
            reported, submitted,
            "case {:?}: while the entities are held the read must report the ARNs submitted, \
             got {reported:?}",
            row.case
        );

        // Both entities away, which is what makes the stored values read back as their ids.
        emulator
            .iam(
                row.case,
                "DeleteUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        emulator
            .iam(
                row.case,
                "DeleteRole",
                &[("RoleName", role_name.clone())],
            )
            .await;
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        let expected = (row.expected)(&held);
        assert_eq!(
            reported, expected,
            "case {:?}: expected the deleted entities' unique ids, got {reported:?}",
            row.case
        );

        // And an entity created at the same ARN again is a DIFFERENT principal, carrying a new
        // unique id, so the stored statement keeps naming the entity that is gone.
        emulator
            .iam(
                row.case,
                "CreateUser",
                &[("UserName", user_name.clone())],
            )
            .await;
        emulator
            .iam(
                row.case,
                "CreateRole",
                &[
                    ("RoleName", role_name.clone()),
                    ("AssumeRolePolicyDocument", trust_policy().to_string()),
                ],
            )
            .await;
        let stored = emulator.attributes(row.case, &url).await;
        let reported = principal_values(
            stored
                .get("Policy")
                .unwrap_or_else(|| panic!("case {:?}: the queue must report its Policy", row.case)),
        );
        assert_eq!(
            reported, expected,
            "case {:?}: an entity created again at the ARN is another principal, so the stored \
             statement must keep naming the deleted entity's unique id, got {reported:?}",
            row.case
        );
        // The queue the suite acted on is the one it made, which the ARN it reports states.
        let arn = stored.get("QueueArn").map(String::as_str);
        assert_eq!(
            arn,
            Some(expected_arn(&queue).as_str()),
            "case {:?}: expected the queue's own ARN, got {arn:?}",
            row.case
        );
    }
}

/// One statement naming `named` under `element`, granting a send on every resource — the
/// shape every row above varies the principal of.
fn statement(element: &str, named: Value) -> Value {
    json!({
        "Effect": "Allow",
        element: {"AWS": named},
        "Action": "sqs:SendMessage",
        "Resource": "*",
    })
}
