// SPDX-License-Identifier: CC0-1.0

//! What a session credential this emulator minted ANSWERS once the role behind it is gone, on
//! an emulator that VERIFIES request signatures.
//!
//! The rule under test: **a temporary credential speaks for the IAM principal it was minted
//! for, so once the account stops holding that principal the access key id resolves to nobody
//! and EVERY call signed with it is refused at credential resolution — with the service's
//! unknown-credential class at HTTP 403 and never as a signature failure.** The principal is
//! what a credential is: the role an `AssumeRole` session was assumed from is both the identity
//! the session reports and the identity whose policies judge it, so deleting that role takes
//! both away at once, and no operation is exempt — `sts:GetCallerIdentity`, for which "no
//! permissions are required to perform this operation" (this service's model), fails before any
//! document would be read, because what fails is resolving the credential rather than
//! authorizing it. A role created again under the same name does not bring the session back:
//! "the stable and unique string identifying the role" (`Role$RoleId`) is what identifies a
//! principal, so a recreated role is another principal behind the same ARN. A signature failure
//! is reserved for a request whose computed signature genuinely differs from the one presented,
//! which is why it must never be the answer to a request signed correctly with a credential the
//! emulator itself vended: that code tells an operator their signer, secret or clock is wrong,
//! and no client retries or re-signs around it.
//!
//! The two sides of the boundary, for the same credential:
//!
//! * while the account holds the role, `sts:GetCallerIdentity` reports the identity the session
//!   carries — the assumed-role ARN `arn:aws:sts::<account>:assumed-role/<role name>/<session
//!   name>`, with the role named WITHOUT the path it is held under ("the ARN of the temporary
//!   security credentials that are returned from the AssumeRole action",
//!   `AssumedRoleUser$Arn`), and the `UserId` `<RoleId>:<session name>` built from the id IAM
//!   issued for the role — and the IAM call that role's policies allow is served; and
//! * once the account does not, BOTH are refused with the unknown-credential code
//!   (`InvalidClientTokenId`, HTTP 403) — the class a client's credential-refresh path keys on
//!   — each in the sentence of the stage that service's refusal came from: the
//!   credential-resolution sentence from the service rendering the refusal off its own
//!   registry, and the token sentence from the one whose front door resolved the token the
//!   request presented.
//!
//! WHEN the second side begins is the other half of the rule: **the account stops holding the
//! role at the instant of the delete — it reads back as gone and no new session of it is vended
//! — while the credentials ALREADY ISSUED for it keep resolving until that going reaches the
//! services that resolve one, one propagation span later.** The recorded behaviour of the
//! deletion boundary (the behavioral corpus `simparity-behavioral-aws-v1`, the role-lifecycle
//! fixtures) is exactly that: with the delete fully observable on the control plane — `GetRole`
//! answering that the role cannot be found and `AssumeRole` on it refused — the session minted
//! BEFORE the delete still answers `GetCallerIdentity` with the identity it carries, and the
//! refusal is what a caller that waits for it observes. So every row below reads the identity
//! report on the call that immediately follows the delete, and then crosses that span on the
//! emulator's own clock before reading it again. A role the account holds under ANOTHER id is a
//! principal it does not hold at all, so a session of the role that went is refused from the
//! instant the new one is created, with no span to cross.
//!
//! The rows differ along what the rule generalises over: the SHAPE of the session (a role at
//! the default path, a role under a nested path assumed for a raised `MaxSessionDuration`, and
//! a CHAINED session — the session of a role assumed from another session) and what became of
//! the role after the mint (nothing, deleted, deleted and created again under the same name).
//! Every row reads the identity and the authorized call back BEFORE the aftermath as well, so
//! what is refused after it is a credential that had already resolved.
//!
//! Both services on one shared engine, and every call SIGNED through the shared in-process
//! signer: IAM holds the roles and their documents, STS mints each session, and the emulator's
//! credential store is what the signature is verified against — so the refusal below is the
//! account's answer about the PRINCIPAL and not about the key pair, which the rows pin by
//! forbidding the signature class outright.

use std::sync::Arc;

use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use service_common::authentication_refusal::{
    INVALID_SECURITY_TOKEN_MESSAGE, UNRESOLVED_CREDENTIAL_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::role_deletion_withdraws_its_credentials::{
    iam_call, past_the_withdrawal_propagation, sts_call, Signer,
};
use super::sts_sessions::{element, emulator_account, member};

/// What each service answers a request whose credential resolves to no principal this account
/// holds, and the one code that must never be the answer to a correctly signed request.
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// The IAM operation each row's session calls: the one that forces IAM to resolve the
/// principal whose policies judge the call.
const LIST_USERS: &str = "ListUsers";

/// The inline policy name every role below carries.
const POLICY_NAME: &str = "granted";

/// A document allowing every IAM and STS action, so nothing a row observes is decided by a
/// missing grant.
const ALLOW_EVERYTHING: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["iam:*","sts:*"],"Resource":"*"}]}"#;

/// What the account does to the role after its session was minted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aftermath {
    /// Nothing: the control that says a refusal below is the delete's doing and not the
    /// fixture's.
    Kept,
    /// `iam:DeleteRole`.
    Deleted,
    /// `iam:DeleteRole`, then a role of the same name created again — another principal behind
    /// the same ARN, under a `RoleId` of its own.
    DeletedAndCreatedAgain,
}

/// One role of this account, trusted by `principal` and allowed every call, created through
/// IAM's own operations: its ARN and the `RoleId` IAM issued for it.
async fn given_role(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    role: (&str, &str, Option<i32>),
    principal: &str,
) -> (String, String) {
    let (role_name, path, max_session_duration) = role;
    let trust = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{principal}"}},"Action":"sts:AssumeRole"}}]}}"#
    );
    let mut params = vec![
        ("RoleName", role_name.to_string()),
        ("Path", path.to_string()),
        ("AssumeRolePolicyDocument", trust),
    ];
    if let Some(seconds) = max_session_duration {
        params.push(("MaxSessionDuration", seconds.to_string()));
    }
    let (status, body) = iam_call(router, signer, "CreateRole", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role_name:?}) must succeed, got {status}: {body}"
    );
    let (arn, role_id) = (member(case, &body, "Arn"), member(case, &body, "RoleId"));
    let (status, body) = iam_call(
        router,
        signer,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", ALLOW_EVERYTHING.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
    );
    (arn, role_id)
}

/// Assume `role_arn` as `signer` under `session_name`, and answer a signer holding the
/// session's own credentials.
async fn assumed(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    role_arn: &str,
    session_name: &str,
    duration_seconds: Option<i32>,
) -> Signer {
    let mut params = vec![
        ("RoleArn", role_arn.to_string()),
        ("RoleSessionName", session_name.to_string()),
    ];
    if let Some(seconds) = duration_seconds {
        params.push(("DurationSeconds", seconds.to_string()));
    }
    let (status, body) = sts_call(router, signer, "AssumeRole", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn:?}) must succeed, got {status}: {body}"
    );
    Signer {
        access_key_id: member(case, &body, "AccessKeyId"),
        secret_access_key: member(case, &body, "SecretAccessKey"),
        session_token: Some(member(case, &body, "SessionToken")),
    }
}

/// `GetCallerIdentity` signed with `signer`, asserted SERVED, and the identity it reports.
async fn served_identity(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    stage: &str,
) -> (String, String, String) {
    let (status, body) = sts_call(router, signer, "GetCallerIdentity", &[]).await;
    let code = element(&body, "Code").unwrap_or_default();
    assert_ne!(
        code, SIGNATURE_MISMATCH_CODE,
        "case {case:?} ({stage}): a credential this emulator minted must never be answered \
         as a signature failure, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?} ({stage}): GetCallerIdentity must be served, got {status}: {body}"
    );
    (
        member(case, &body, "Arn"),
        member(case, &body, "UserId"),
        member(case, &body, "Account"),
    )
}

/// Assert `answered` is the unknown-credential refusal, carrying `sentence` — the one the stage
/// that answered produces — and neither a signature failure nor an echo of `withheld`.
fn refused_as_an_unknown_credential(
    case: &str,
    stage: &str,
    answered: (u16, String),
    sentence: &str,
    withheld: &str,
) {
    let (status, body) = answered;
    assert_eq!(
        status, 403,
        "case {case:?} ({stage}): a credential that resolves to nobody is refused HTTP 403, got \
         {status}: {body}"
    );
    let code = element(&body, "Code").unwrap_or_default();
    let message = element(&body, "Message").unwrap_or_default();
    assert_eq!(
        (code.as_str(), message.as_str()),
        (UNKNOWN_CREDENTIAL_CODE, sentence),
        "case {case:?} ({stage}): expected the unknown-credential refusal, got {code:?}: \
         {message:?}"
    );
    assert_ne!(
        code, SIGNATURE_MISMATCH_CODE,
        "case {case:?} ({stage}): a credential this emulator minted must never be answered as a \
         signature failure, got {body}"
    );
    assert!(
        !body.contains(withheld),
        "case {case:?} ({stage}): the refusal must not report the withdrawn principal, got {body}"
    );
}

/// Delete `role_name` with the document it holds, and confirm the account holds no role under
/// that name any more.
async fn delete_role(router: &MultiServiceRouter, account: &Signer, case: &str, role_name: &str) {
    for (action, params) in [
        (
            "DeleteRolePolicy",
            vec![
                ("RoleName", role_name.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
            ],
        ),
        ("DeleteRole", vec![("RoleName", role_name.to_string())]),
    ] {
        let (status, body) = iam_call(router, account, action, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action}({role_name:?}) must succeed, got {status}: {body}"
        );
    }
    let (status, body) = iam_call(
        router,
        account,
        "GetRole",
        &[("RoleName", role_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: the deleted role must not be held any more, got {status}: {body}"
    );
}

/// One row: how the session is minted, and what the account then does to its role.
struct Row {
    case: &'static str,
    /// The role the session is OF, and the path IAM holds it under.
    role_name: &'static str,
    path: &'static str,
    /// `MaxSessionDuration` the role is created with, and the `DurationSeconds` the mint asks
    /// for, or `None` for the service's own defaults.
    max_session_duration: Option<i32>,
    /// Set for a CHAINED session: the session is minted from a session of this other role,
    /// which is itself assumed by the account.
    chained_from: Option<(&'static str, &'static str)>,
    session_name: &'static str,
    aftermath: Aftermath,
}

/// RULE: a temporary credential speaks for the principal it was minted for, so once the account
/// stops holding the role a session was assumed from, every call signed with it — the one that
/// reports the caller's identity and needs no permission as much as the IAM call that needs the
/// role's policies — is refused at credential resolution, and never as a signature mismatch.
#[tokio::test]
async fn a_session_whose_role_is_gone_resolves_to_nobody() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(iam::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    let account = Signer::published();
    let account_id = emulator_account();
    let root = format!("arn:aws:iam::{account_id}:root");

    let rows = vec![
        Row {
            case: "a session of a role at the default path, kept",
            role_name: "PlainKept",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "kept",
            aftermath: Aftermath::Kept,
        },
        Row {
            case: "a session of a role at the default path, deleted",
            role_name: "PlainWithdrawn",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "plain",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a session of a role under a nested path, assumed for a raised maximum",
            role_name: "PathedWithdrawn",
            path: "/teams/platform/",
            // `MaxSessionDuration` runs to 12 hours and `AssumeRole` may be asked for the
            // whole of it (`Role$MaxSessionDuration`, `AssumeRoleRequest$DurationSeconds`).
            max_session_duration: Some(7200),
            chained_from: None,
            session_name: "pathed",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a chained session: the session of a role assumed from another session",
            role_name: "ChainedWithdrawn",
            path: "/",
            max_session_duration: None,
            chained_from: Some(("ChainingWithdrawn", "chaining")),
            session_name: "chained",
            aftermath: Aftermath::Deleted,
        },
        Row {
            case: "a session of a role deleted and created again under the same name",
            role_name: "RecreatedWithdrawn",
            path: "/",
            max_session_duration: None,
            chained_from: None,
            session_name: "recreated",
            aftermath: Aftermath::DeletedAndCreatedAgain,
        },
    ];

    for Row {
        case,
        role_name,
        path,
        max_session_duration,
        chained_from,
        session_name,
        aftermath,
    } in rows
    {
        // The session is minted by whoever is allowed to assume the role: the account for a
        // plain session, and a session of the FIRST role for a chained one — whose role
        // therefore trusts that first role's sessions.
        let (caller, trusted_principal) = match chained_from {
            None => (account.clone(), root.clone()),
            Some((first_role, first_session)) => {
                let (first_arn, _) =
                    given_role(&router, &account, case, (first_role, "/", None), &root).await;
                let first =
                    assumed(&router, &account, case, &first_arn, first_session, None).await;
                (
                    first,
                    format!("arn:aws:iam::{account_id}:role/{first_role}"),
                )
            }
        };
        let (role_arn, role_id) = given_role(
            &router,
            &account,
            case,
            (role_name, path, max_session_duration),
            &trusted_principal,
        )
        .await;
        let session = assumed(
            &router,
            &caller,
            case,
            &role_arn,
            session_name,
            max_session_duration,
        )
        .await;

        // What the credential carries while its principal stands: the session's ARN names the
        // role WITHOUT the path it is held under, and its user id is built from the id IAM
        // issued for the role the mint read.
        let expected_user_id = format!("{role_id}:{session_name}");
        let expected_identity = (
            format!("arn:aws:sts::{account_id}:assumed-role/{role_name}/{session_name}"),
            expected_user_id.clone(),
            account_id.clone(),
        );

        // The positive control: while the role is there, the session reports its identity
        // and IAM serves the call its policies allow.
        let identity = served_identity(&router, &session, case, "the role still exists").await;
        assert_eq!(
            identity, expected_identity,
            "case {case:?}: the session must report the identity it was minted for"
        );
        let (status, body) = iam_call(&router, &session, LIST_USERS, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session must be served while the role exists, got {status}: \
             {body}"
        );

        if aftermath == Aftermath::Kept {
            continue;
        }
        delete_role(&router, &account, case, role_name).await;
        if aftermath == Aftermath::DeletedAndCreatedAgain {
            let (_, second_id) = given_role(
                &router,
                &account,
                case,
                (role_name, path, max_session_duration),
                &trusted_principal,
            )
            .await;
            assert_ne!(
                second_id, role_id,
                "case {case:?}: a role created again must carry a RoleId of its own, got \
                 {second_id:?}"
            );
        } else {
            // The call that IMMEDIATELY follows the delete: the account holds no role at that
            // ARN any more, and this credential was issued before it went, so it still reports
            // the identity it was minted for.
            let reported =
                served_identity(&router, &session, case, "the call right after the delete").await;
            assert_eq!(
                reported, expected_identity,
                "case {case:?}: the session issued before the delete must still report the \
                 identity it was minted for"
            );
        }

        // ...and once that going has reached the services that resolve a credential — a span
        // this suite crosses on the emulator's own clock rather than by waiting — the
        // principal the credential spoke for is gone, so the operation that REPORTS an
        // identity, which requires no permission, has none to report: this service renders the
        // refusal off its own registry, in the sentence its credential-resolution stage
        // carries.
        past_the_withdrawal_propagation(&engine);
        refused_as_an_unknown_credential(
            case,
            "the identity report",
            sts_call(&router, &session, "GetCallerIdentity", &[]).await,
            UNRESOLVED_CREDENTIAL_MESSAGE,
            &expected_user_id,
        );

        // And the call that has to be judged on that principal's documents, refused at the
        // front door that resolved the security token the request presented.
        refused_as_an_unknown_credential(
            case,
            "the authorized call",
            iam_call(&router, &session, LIST_USERS, &[]).await,
            INVALID_SECURITY_TOKEN_MESSAGE,
            &expected_user_id,
        );
    }
}
