// SPDX-License-Identifier: CC0-1.0

//! What a session credential standing on an IAM USER still answers once that user is gone, on
//! an emulator that VERIFIES request signatures.
//!
//! RULE: a temporary credential this service mints for an IAM user's own long-term
//! credentials reports THAT USER as its identity — a `GetSessionToken` session is "a set of
//! temporary credentials for an Amazon Web Services account or IAM user" and a
//! `GetFederationToken` session is minted by an IAM user's long-term credentials — so its
//! `Arn` and its `UserId` are that user's own records. Once the account TAKES THAT USER AWAY,
//! the access key id such a credential presents resolves to NO identity of the account at
//! all, and every request signed with it is refused as an unresolved credential: the class
//! this front door names one by (`InvalidClientTokenId`, HTTP 403) carrying the sentence AWS's
//! CREDENTIAL-RESOLUTION stage produces ("The security token included in the request is
//! invalid."), because what failed is resolving the key id and not the token presented with
//! it — the token IS the one this service issued for that credential. A user DELETED and
//! created again under the same name is another principal behind the same ARN, so the session
//! minted for the first one stays refused.
//!
//! `GetCallerIdentity` is the operation that settles it: it "returns details about the IAM
//! user or role whose credentials are used to call the operation" and "no permissions are
//! required to perform this operation", so a credential that resolves to an identity is
//! answered from the credential alone — which is exactly why one that resolves to NO identity
//! has nothing to be answered with. An `AssumeRole` session is the other side of the same
//! rule: its identity is the SESSION's own — the assumed-role ARN it was minted under and
//! `<RoleId>:<session name>`, both recorded on the session — so it still resolves after the
//! role record is gone, and that half is pinned by `withdrawn_session_credentials`.
//!
//! WHEN that refusal begins is the clock's: the account stops holding the user at the instant of
//! the delete, while a credential ALREADY ISSUED for it keeps resolving until that going reaches
//! the services that resolve one, one propagation span later — so each row reads the identity on
//! the call that immediately follows the delete and then crosses that span on the emulator's own
//! clock. A user created again at the same ARN is another principal there, which withdraws the
//! first one's sessions with no span to cross.
//!
//! The rows differ along what the rule generalises over: WHICH kind of user-backed session was
//! minted (`GetSessionToken`, `GetFederationToken`), what became of the user behind it
//! (nothing, deleted, deleted and created again under the same name) and — as the control the
//! rule is a contrast to — a session of a role, before and after that role is deleted. A
//! signature failure must never be the answer to any of them: that code tells an operator
//! their signer, secret or clock is wrong, and no client re-signs around it.
//!
//! Both services on one shared engine and every call SIGNED through the shared in-process
//! signer, so a credential whose material had been given up would show here as that signature
//! failure rather than as the refusal the rule states.

use std::sync::Arc;

use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use service_common::authentication_refusal::{
    SIGNATURE_MISMATCH_MESSAGE, UNRESOLVED_CREDENTIAL_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::role_deletion_withdraws_its_credentials::{
    iam_call, past_the_withdrawal_propagation, sts_call, Signer,
};
use super::sts_sessions::{element, emulator_account, member};

/// What this front door answers a credential that resolves to no identity of this account,
/// and the one code that must never be the answer to a correctly signed request.
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// The name of the federated principal a `GetFederationToken` mint carries, which is what the
/// session's own ARN is written with.
const FEDERATED_NAME: &str = "probe-federate";

/// A document allowing every STS and IAM action, so nothing a row observes is decided by a
/// missing grant — a `GetFederationToken` mint needs one to intersect with.
const ALLOW_EVERYTHING: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Action":["sts:*","iam:*"],"Resource":"*"}]}"#
);

/// Which kind of user-backed session a row mints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Minted {
    /// The user's own session: `GetSessionToken`.
    SessionToken,
    /// A federated session minted by that user's long-term credentials.
    FederationToken,
}

impl Minted {
    /// The action that mints it, and the parameters that mint takes.
    fn call(self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            Self::SessionToken => ("GetSessionToken", Vec::new()),
            Self::FederationToken => (
                "GetFederationToken",
                vec![("Name", FEDERATED_NAME.to_string())],
            ),
        }
    }
}

/// Create one IAM user allowed everything, mint it an access key, and answer a signer holding
/// that key pair.
async fn given_user(
    router: &MultiServiceRouter,
    account: &Signer,
    case: &str,
    user_name: &str,
) -> Signer {
    let (status, body) = iam_call(
        router,
        account,
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateUser({user_name:?}) must succeed, got {status}: {body}"
    );
    let (status, body) = iam_call(
        router,
        account,
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", "granted".to_string()),
            ("PolicyDocument", ALLOW_EVERYTHING.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutUserPolicy must succeed, got {status}: {body}"
    );
    let (status, body) = iam_call(
        router,
        account,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAccessKey must succeed, got {status}: {body}"
    );
    Signer {
        access_key_id: member(case, &body, "AccessKeyId"),
        secret_access_key: member(case, &body, "SecretAccessKey"),
        session_token: None,
    }
}

/// Mint `kind` with the user's own long-term credential, and answer a signer holding the
/// session it vended.
async fn minted_session(
    router: &MultiServiceRouter,
    user: &Signer,
    case: &str,
    kind: Minted,
) -> Signer {
    let (action, params) = kind.call();
    let (status, body) = sts_call(router, user, action, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    Signer {
        access_key_id: member(case, &body, "AccessKeyId"),
        secret_access_key: member(case, &body, "SecretAccessKey"),
        session_token: Some(member(case, &body, "SessionToken")),
    }
}

/// Delete the user `user_name`, with the key and the policy it holds, so the account holds no
/// identity at its ARN any more.
async fn delete_user(
    router: &MultiServiceRouter,
    account: &Signer,
    case: &str,
    user_name: &str,
    access_key_id: &str,
) {
    for (action, params) in [
        (
            "DeleteUserPolicy",
            vec![
                ("UserName", user_name.to_string()),
                ("PolicyName", "granted".to_string()),
            ],
        ),
        (
            "DeleteAccessKey",
            vec![
                ("UserName", user_name.to_string()),
                ("AccessKeyId", access_key_id.to_string()),
            ],
        ),
        ("DeleteUser", vec![("UserName", user_name.to_string())]),
    ] {
        let (status, body) = iam_call(router, account, action, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} must succeed, got {status}: {body}"
        );
    }
}

/// One row: which kind of session is minted, the user it stands on, and whether a user is
/// created again under that same name after the delete.
struct Row {
    case: &'static str,
    user_name: &'static str,
    kind: Minted,
    /// Set for the row that creates a user at the SAME ARN again: the credential stays
    /// refused, because the account then holds ANOTHER principal behind that ARN.
    created_again: bool,
}

/// RULE: a session standing on an IAM user reports that user while the account holds it, and
/// once the user is gone every call signed with it — `GetCallerIdentity` included — is refused
/// as an unresolved credential rather than served or answered as a signature failure.
#[tokio::test]
async fn a_session_of_a_deleted_user_resolves_to_no_identity_at_all() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(iam::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    let account = Signer::published();
    let account_id = emulator_account();

    let rows = [
        Row {
            case: "the user's own session",
            user_name: "SessionTokenUser",
            kind: Minted::SessionToken,
            created_again: false,
        },
        Row {
            case: "a federated session minted by that user's credentials",
            user_name: "FederationTokenUser",
            kind: Minted::FederationToken,
            created_again: false,
        },
        Row {
            case: "a user deleted and created again under the same name",
            user_name: "RecreatedUser",
            kind: Minted::SessionToken,
            created_again: true,
        },
    ];

    for Row {
        case,
        user_name,
        kind,
        created_again,
    } in rows
    {
        let user = given_user(&router, &account, case, user_name).await;
        let session = minted_session(&router, &user, case, kind).await;

        // The positive control: while the user is held, the session reports an identity of
        // this account.
        let (status, body) = sts_call(&router, &session, "GetCallerIdentity", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session must report its identity while the user is held, got \
             {status}: {body}"
        );
        let reported = member(case, &body, "Account");
        assert_eq!(
            reported, account_id,
            "case {case:?}: the identity must be of this account, got {reported:?}"
        );
        let arn = member(case, &body, "Arn");
        assert!(
            arn.contains(user_name) || arn.contains(FEDERATED_NAME),
            "case {case:?}: the identity must name the user the session stands on, got {arn:?}"
        );

        delete_user(&router, &account, case, user_name, &user.access_key_id).await;
        if created_again {
            // Another principal behind the same ARN: the account holds a user there again,
            // under an id of its own, and the session was minted for the one that is gone.
            let (status, body) = iam_call(
                &router,
                &account,
                "CreateUser",
                &[("UserName", user_name.to_string())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateUser({user_name:?}) must succeed again, got {status}: \
                 {body}"
            );
        } else {
            // The call that IMMEDIATELY follows the delete: the account stops holding the user
            // at once, and that going reaches a credential already issued for it one
            // propagation span later, so the identity is still reported here.
            let (status, body) = sts_call(&router, &session, "GetCallerIdentity", &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the session issued before the delete must still report its \
                 identity on the call right after it, got {status}: {body}"
            );
        }
        // Cross that span on the emulator's own clock, so both sides of it are observable
        // without any call waiting for real time to pass.
        past_the_withdrawal_propagation(&engine);

        // And once it is gone the credential resolves to nothing: the refusal is the
        // unresolved-credential class and the credential-resolution sentence, and never a
        // signature failure.
        let (status, body) = sts_call(&router, &session, "GetCallerIdentity", &[]).await;
        let code = element(&body, "Code").unwrap_or_default();
        let message = element(&body, "Message").unwrap_or_default();
        assert_ne!(
            code, SIGNATURE_MISMATCH_CODE,
            "case {case:?}: a credential this emulator minted must never be answered as a \
             signature failure, got {body}"
        );
        assert_ne!(
            message, SIGNATURE_MISMATCH_MESSAGE,
            "case {case:?}: a withdrawn credential is not a signature failure, got {body}"
        );
        let observed = (status, code.as_str(), message.as_str());
        let expected = (
            403,
            UNKNOWN_CREDENTIAL_CODE,
            UNRESOLVED_CREDENTIAL_MESSAGE,
        );
        assert_eq!(
            observed, expected,
            "case {case:?}: expected the unresolved-credential refusal, got {observed:?} for \
             {body}"
        );

        // The same for a call that needs a principal's policies resolved, so the refusal is
        // the credential's and not one operation's.
        let (status, body) = iam_call(&router, &session, "ListUsers", &[]).await;
        let code = element(&body, "Code").unwrap_or_default();
        assert_eq!(
            (status, code.as_str()),
            (403, UNKNOWN_CREDENTIAL_CODE),
            "case {case:?}: expected IAM to refuse the withdrawn credential too, got {body}"
        );
    }
}
