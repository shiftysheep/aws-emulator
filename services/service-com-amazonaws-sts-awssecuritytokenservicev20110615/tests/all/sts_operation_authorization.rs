// SPDX-License-Identifier: CC0-1.0

//! Which calls of this service the documents in force on the CALLER decide, and how a refusal
//! of one is worded.
//!
//! RULE: every operation of this service except `GetCallerIdentity` is an action an
//! identity-based policy decides for the credential that signed — a statement that explicitly
//! DENIES it refuses the call, and an operation whose own documentation requires permissions
//! (`GetFederationToken`, which acts on the federated user it names) is refused unless those
//! documents ALLOW it on that resource. An explicit deny "overrides any allow" (AWS, *Policy
//! evaluation logic*); "no permissions are required to perform this operation"
//! (`GetCallerIdentity`, this service's model) is why that one is answered through any document
//! whatever it says; and `GetSessionToken`, whose documentation states no permission either, is
//! served to an identity nothing grants anything to.
//!
//! The refusal is `AccessDenied` / HTTP 403 stating the principal that signed, the action it
//! asked for, the resource where the call addresses one, the clause naming an explicit deny
//! where a statement reached one, and the pointer at the authorization detail of the decision —
//! an id the caller can read the decision back with.
//!
//! The rows differ along what the rule generalises over: which operation is called, what the
//! caller's documents say about it (nothing at all, an `Allow` on the resource it addresses, an
//! `Allow` on another resource of the same kind, an explicit `Deny`), and which credential
//! signs (an IAM user's own long-term key and a session of a role, whose documents are the
//! role's).
//!
//! IAM is mounted beside this service on one shared engine, so every document a decision reads
//! is the one `iam:PutUserPolicy` / `iam:PutRolePolicy` stored.

use super::sts_sessions::{
    authorization_id, call, element, emulator_account, emulator_with_iam, iam_fixture, member,
    trust_policy_for, AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE, LONG_TERM_KEY,
};

/// The IAM user whose own key the mints below are made with, and the federated user it asks
/// for.
const USER: &str = "federation-operator";
const FEDERATED_NAME: &str = "no-grant";

/// The inline document each row writes onto the caller, replacing whatever it carried.
const POLICY_NAME: &str = "operator-policy";

/// A document stating `effect` on `action` over `resource`.
fn document(effect: &str, action: &str, resource: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}]}}"#
    )
}

/// What the caller's documents say about the call a row makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The identity carries no document at all.
    NoDocument,
    /// An `Allow` of the action on the resource the call addresses.
    AllowsIt,
    /// An `Allow` of the action on ANOTHER resource of the same kind.
    AllowsAnother,
    /// An explicit `Deny` of the action.
    DeniesIt,
}

/// What a row expects of the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    Served,
    /// Refused, and whether the sentence carries the explicit-deny clause.
    Refused { explicit_deny: bool },
}

/// RULE: `GetFederationToken` is refused unless the documents in force on the calling IAM user
/// allow `sts:GetFederationToken` on the federated user the request names, and the refusal
/// names that principal, that action and that resource — while `GetSessionToken`, which needs
/// no permission, is served to the very same user with no document at all.
#[tokio::test]
async fn get_federation_token_needs_a_grant_on_the_federated_user_it_names() {
    let (router, _engine) = emulator_with_iam();
    let account = emulator_account();
    let user_arn = format!("arn:aws:iam::{account}:user/{USER}");
    let federated_arn = format!("arn:aws:sts::{account}:federated-user/{FEDERATED_NAME}");
    let another_arn = format!("arn:aws:sts::{account}:federated-user/elsewhere");
    let action = "sts:GetFederationToken";

    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the user",
        "CreateUser",
        &[("UserName", USER.to_string())],
    )
    .await;
    let body = iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the user's key",
        "CreateAccessKey",
        &[("UserName", USER.to_string())],
    )
    .await;
    let user_key = member("the user's key", &body, "AccessKeyId");

    // The control the recorded sequence pins: the same policy-less user that cannot mint a
    // federated credential DOES get one from `GetSessionToken`, whose documentation requires no
    // permission at all.
    let (status, body) = call(&router, &user_key, "GetSessionToken", &[]).await;
    assert_eq!(
        status, 200,
        "a user with no policies must still get a session token, got {status}: {body}"
    );

    let rows = [
        (
            "a user carrying no document at all",
            Standing::NoDocument,
            Expect::Refused {
                explicit_deny: false,
            },
        ),
        (
            "a user allowed the mint on the federated user it names",
            Standing::AllowsIt,
            Expect::Served,
        ),
        (
            "a user allowed the mint on another federated user",
            Standing::AllowsAnother,
            Expect::Refused {
                explicit_deny: false,
            },
        ),
        (
            "a user denied the mint outright",
            Standing::DeniesIt,
            Expect::Refused {
                explicit_deny: true,
            },
        ),
    ];

    for (case, standing, expect) in rows {
        match standing {
            Standing::NoDocument => {
                // Clearing the document is the state the row is about; a user that never
                // carried one answers the delete with its own not-found, which is as good.
                let _ = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
                delete_user_policy(&router).await;
            }
            Standing::AllowsIt => {
                put_user_policy(&router, case, &document("Allow", action, &federated_arn)).await;
            }
            Standing::AllowsAnother => {
                put_user_policy(&router, case, &document("Allow", action, &another_arn)).await;
            }
            Standing::DeniesIt => {
                put_user_policy(&router, case, &document("Deny", action, &federated_arn)).await;
            }
        }

        let (status, body) = call(
            &router,
            &user_key,
            "GetFederationToken",
            &[("Name", FEDERATED_NAME.to_string())],
        )
        .await;
        match expect {
            Expect::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the mint must be served, got {status}: {body}"
                );
                let arn = member(case, &body, "Arn");
                assert_eq!(
                    arn, federated_arn,
                    "case {case:?}: the mint must answer the federated user it named, got \
                     {arn:?}"
                );
            }
            Expect::Refused { explicit_deny } => {
                assert_refused(
                    case,
                    status,
                    &body,
                    &expected_sentence(&user_arn, action, Some(&federated_arn), explicit_deny),
                );
                assert!(
                    element(&body, "Credentials").is_none(),
                    "case {case:?}: a refused mint must vend no credential, got {body}"
                );
            }
        }
    }
}

/// RULE: a report of this service is answered unless a statement DENIES it — an explicit `Deny`
/// of `sts:GetAccessKeyInfo` refuses that call, naming the action with no resource after it,
/// while `GetCallerIdentity` under the very same credential and the very same document is
/// answered, because it requires no permissions at all.
#[tokio::test]
async fn an_explicit_deny_refuses_a_report_but_never_get_caller_identity() {
    let (router, engine) = emulator_with_iam();
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");
    let role_name = "report-reader";
    let session_name = "reader-session";

    iam_fixture(
        &router,
        LONG_TERM_KEY,
        "the role",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust_policy_for(&root, &["sts:AssumeRole"]),
            ),
        ],
    )
    .await;
    let session_arn = format!("arn:aws:sts::{account}:assumed-role/{role_name}/{session_name}");
    let _ = engine;

    // Each row: the case, what the role's only document says, which operation the credential
    // calls, and whether it is answered.
    struct Row {
        case: &'static str,
        policy: Option<(&'static str, &'static str)>,
        operation: &'static str,
        answered: bool,
    }

    let rows: &[Row] = &[
        Row {
            case: "a session of a role carrying no document",
            policy: None,
            operation: "GetAccessKeyInfo",
            answered: true,
        },
        Row {
            case: "a session whose role denies the report",
            policy: Some(("Deny", "sts:GetAccessKeyInfo")),
            operation: "GetAccessKeyInfo",
            answered: false,
        },
        Row {
            case: "the same denied session asking who it is",
            policy: Some(("Deny", "sts:GetAccessKeyInfo")),
            operation: "GetCallerIdentity",
            answered: true,
        },
        Row {
            case: "a session whose role denies the identity report instead",
            policy: Some(("Deny", "sts:GetCallerIdentity")),
            operation: "GetCallerIdentity",
            answered: true,
        },
        Row {
            case: "a session whose role denies the decode",
            policy: Some(("Deny", "sts:DecodeAuthorizationMessage")),
            operation: "GetAccessKeyInfo",
            answered: true,
        },
        Row {
            case: "a session whose role allows the report",
            policy: Some(("Allow", "sts:GetAccessKeyInfo")),
            operation: "GetAccessKeyInfo",
            answered: true,
        },
    ];

    for Row {
        case,
        policy,
        operation,
        answered,
    } in rows
    {
        match policy {
            Some((effect, action)) => {
                put_role_policy(&router, case, role_name, &document(effect, action, "*")).await;
            }
            None => delete_role_policy(&router, role_name).await,
        }
        // A FRESH session for every row: the documents in force are read at the instant of the
        // call, so each row is decided on the document it just wrote.
        let (status, body) = call(
            &router,
            LONG_TERM_KEY,
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{account}:role/{role_name}"),
                ),
                ("RoleSessionName", session_name.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the assume must be served, got {status}: {body}"
        );
        let session_key = member(case, &body, "AccessKeyId");

        let params = if *operation == "GetAccessKeyInfo" {
            vec![("AccessKeyId", session_key.clone())]
        } else {
            Vec::new()
        };
        let (status, body) = call(&router, &session_key, operation, &params).await;
        if *answered {
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} must be answered, got {status}: {body}"
            );
        } else {
            assert_refused(
                case,
                status,
                &body,
                &expected_sentence(&session_arn, "sts:GetAccessKeyInfo", None, true),
            );
        }
    }
}

/// The whole message a refusal of this class states: the sentence naming the principal, the
/// action and — where the call addresses one — the resource, the clause naming an explicit deny
/// where a statement reached one, and the pointer at the decision's authorization detail, which
/// names the id it was filed under twice.
fn expected_sentence(
    principal: &str,
    action: &str,
    resource: Option<&str>,
    explicit_deny: bool,
) -> impl Fn(&str) -> String {
    let principal = principal.to_string();
    let action = action.to_string();
    let resource = resource.map(str::to_string);
    move |message: &str| {
        let head = match &resource {
            Some(resource) => format!(
                "User: {principal} is not authorized to perform: {action} on resource: {resource}"
            ),
            None => format!("User: {principal} is not authorized to perform: {action}"),
        };
        let head = if explicit_deny {
            format!("{head} with an explicit deny in an identity-based policy")
        } else {
            head
        };
        match authorization_id(message) {
            Some(id) => {
                format!("{head}{AUTHORIZATION_DETAILS_CONSOLE}{id}{AUTHORIZATION_DETAILS_API}{id}")
            }
            None => head,
        }
    }
}

/// Assert the refusal is `AccessDenied` / HTTP 403 carrying exactly the message `expected`
/// builds for it — the pointer's id read out of the message itself, because it is minted per
/// refused request.
fn assert_refused(
    case: &str,
    status: u16,
    body: &str,
    expected: &impl Fn(&str) -> String,
) {
    assert_eq!(
        status, 403,
        "case {case:?}: the call must be refused, got {status}: {body}"
    );
    assert_eq!(
        element(body, "Code").as_deref(),
        Some("AccessDenied"),
        "case {case:?}: expected an authorization denial, got {body}"
    );
    let message = element(body, "Message").unwrap_or_default();
    let expected = expected(&message);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    assert!(
        authorization_id(&message).is_some(),
        "case {case:?}: the refusal must hand out an authorization id, got {message:?}"
    );
}

/// Write the caller's inline document through IAM's own operation.
async fn put_user_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    policy: &str,
) {
    iam_fixture(
        router,
        LONG_TERM_KEY,
        case,
        "PutUserPolicy",
        &[
            ("UserName", USER.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
}

/// Drop it again, which a user that carries none answers with its own not-found.
async fn delete_user_policy(router: &smithy_server_runtime::MultiServiceRouter) {
    let _ = super::sts_sessions::query(
        router,
        LONG_TERM_KEY,
        "iam",
        "2010-05-08",
        "DeleteUserPolicy",
        &[
            ("UserName", USER.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
        ],
    )
    .await;
}

/// The same pair for the ROLE whose documents a session's calls are judged on.
async fn put_role_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_name: &str,
    policy: &str,
) {
    iam_fixture(
        router,
        LONG_TERM_KEY,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
}

async fn delete_role_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_name: &str,
) {
    let _ = super::sts_sessions::query(
        router,
        LONG_TERM_KEY,
        "iam",
        "2010-05-08",
        "DeleteRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
        ],
    )
    .await;
}
