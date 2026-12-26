// SPDX-License-Identifier: CC0-1.0

//! What the MULTI-FACTOR facts of a credential decide about a call the identity service judges,
//! on an emulator that VERIFIES request signatures.
//!
//! The rule under test: **the global condition keys that describe a multi-factor validation are
//! answered from the CREDENTIAL that signed the request, by every gate that evaluates a policy
//! for it — `aws:MultiFactorAuthPresent` is `true` for a temporary credential whose mint
//! validated a challenge and `false` for every other temporary credential, and
//! `aws:MultiFactorAuthAge` carries the seconds since that validation for the first and no value
//! at all for the second — so a statement conditioned on either DECIDES the call instead of
//! leaving it undecided, which withholds the grant and keeps a refusal.** "Whether multi-factor
//! authentication (MFA) was used to validate the temporary security credentials that made the
//! request" and "the number of seconds since the MFA-validated credentials were issued" (AWS
//! General Reference, *Global condition context keys*) are facts the MINT settled, and
//! "MFA-enabled IAM users must call `GetSessionToken` and submit an MFA code that is associated
//! with their MFA device" (`GetSessionToken`, the token service's model) is how such a credential
//! is minted. A long-term access key carries no value for either — "this key is present in the
//! request context only when the principal uses temporary credentials" — so a clause written
//! without the `…IfExists` suffix does not hold for one.
//!
//! The rows differ along what the rule generalises over: the CLASS of credential presented (the
//! user's own long-term access key, a session minted with no challenge at all, a session minted
//! against a code the user's device emits, and a role session assumed with that same challenge),
//! and the CLAUSE the grant is narrowed by (the boolean presence key, and the age key under a
//! numeric comparison). Beside the table, the boundary the recorded sequence pins: the access key
//! `iam:CreateAccessKey` mints resolves on its FIRST signed call, so the mint it then makes needs
//! no retry.
//!
//! Both services on one shared engine with request authentication ON: IAM holds the user, its
//! document and the virtual MFA device, the token service mints each session, and the emulator's
//! own verifier is what each signature is checked against — so every credential a row presents is
//! one this emulator really vended. The pass code is computed here, from RFC 6238's definition,
//! which is the arithmetic the holder of the device does.

use std::sync::Arc;
use std::time::SystemTime;

use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use smithy_server_runtime::MultiServiceRouter;

use super::mfa_challenged_mints::{current_step, pass_code};
use super::role_deletion_withdraws_its_credentials::{iam_call, sts_call, Signer};
use super::sts_sessions::{element, emulator_account, member};

/// The IAM user every row's credential speaks for, and the device enrolled for it.
pub(crate) const USER: &str = "mfa-context-operator";
const DEVICE: &str = "mfa-context-device";

/// The inline document the user carries, and the role each row may assume.
pub(crate) const POLICY_NAME: &str = "only-with-mfa";
const ROLE_NAME: &str = "MfaContextRole";

/// The IAM read every row makes, and the action a document names it by.
pub(crate) const GET_USER: &str = "GetUser";
const GET_USER_ACTION: &str = "iam:GetUser";

/// What IAM answers a resolved principal whose documents do not permit the call, and what it
/// answers a credential of a class it does not accept at all — the second being the answer a
/// `GetSessionToken` session minted with NO challenge earns, because "you cannot call any IAM API
/// operations unless MFA authentication information is included in the request"
/// (`GetSessionToken`, the token service's model).
pub(crate) const AUTHORIZATION_DENIAL: &str = "AccessDenied";
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidClientTokenId";

/// Which credential a row signs its read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Presented {
    /// The user's own long-term access key, which belongs to no session and carries no value
    /// for either key.
    LongTermKey,
    /// A `GetSessionToken` session minted with no challenge at all.
    PlainSession,
    /// A `GetSessionToken` session minted against a code the user's own device emits.
    MfaSession,
    /// A role session assumed with that same challenge presented to the assume.
    MfaRoleSession,
}

/// Which clause the row's grant is narrowed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Clause {
    /// `Bool` over the presence key: the spelling a "require MFA" grant is written in.
    MfaPresent,
    /// `NumericLessThan` over the age key, at a ceiling far above the age of a session minted
    /// in this test.
    MfaAgeUnderAnHour,
}

impl Clause {
    /// The `Condition` element a document carries for it, as a policy spells the key (AWS
    /// General Reference, *Global condition context keys*).
    fn condition(self) -> &'static str {
        match self {
            Self::MfaPresent => r#"{"Bool":{"aws:MultiFactorAuthPresent":"true"}}"#,
            Self::MfaAgeUnderAnHour => r#"{"NumericLessThan":{"aws:MultiFactorAuthAge":"3600"}}"#,
        }
    }
}

/// One row: the credential presented, the clause the grant carries, and whether the read is
/// served.
struct Row {
    case: &'static str,
    presented: Presented,
    clause: Clause,
    served: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the user's own long-term key against a grant requiring MFA",
        presented: Presented::LongTermKey,
        clause: Clause::MfaPresent,
        served: false,
    },
    Row {
        case: "a session minted with no challenge against a grant requiring MFA",
        presented: Presented::PlainSession,
        clause: Clause::MfaPresent,
        served: false,
    },
    Row {
        case: "a session minted against a live code, against a grant requiring MFA",
        presented: Presented::MfaSession,
        clause: Clause::MfaPresent,
        served: true,
    },
    Row {
        case: "a role session assumed with a live code, against a grant requiring MFA",
        presented: Presented::MfaRoleSession,
        clause: Clause::MfaPresent,
        served: true,
    },
    Row {
        case: "the user's own long-term key against a grant bounded by the validation's age",
        presented: Presented::LongTermKey,
        clause: Clause::MfaAgeUnderAnHour,
        served: false,
    },
    Row {
        case: "a session minted with no challenge against a grant bounded by that age",
        presented: Presented::PlainSession,
        clause: Clause::MfaAgeUnderAnHour,
        served: false,
    },
    Row {
        case: "a session minted against a live code, against a grant bounded by that age",
        presented: Presented::MfaSession,
        clause: Clause::MfaAgeUnderAnHour,
        served: true,
    },
    Row {
        case: "a role session assumed with a live code, against a grant bounded by that age",
        presented: Presented::MfaRoleSession,
        clause: Clause::MfaAgeUnderAnHour,
        served: true,
    },
];

/// The emulator these rows drive: IAM beside the token service on ONE engine, with request
/// authentication on — the only configuration in which a credential is resolved at all.
pub(crate) fn authenticating_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(iam::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// The IAM user, its access key and the virtual MFA device enrolled for it, all through IAM's
/// own operations: the long-term signer and the device's base32 seed.
pub(crate) async fn given_the_user(
    router: &MultiServiceRouter,
    account: &Signer,
) -> (Signer, String, String) {
    let (status, body) = iam_call(router, account, "CreateUser", &[("UserName", USER.to_string())])
        .await;
    assert_eq!(status, 200, "CreateUser must succeed, got {status}: {body}");

    let (serial_number, seed) = given_a_device(router, account, DEVICE).await;

    let (status, body) = iam_call(
        router,
        account,
        "CreateAccessKey",
        &[("UserName", USER.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateAccessKey must succeed, got {status}: {body}"
    );
    let long_term = Signer {
        access_key_id: member("the user's key", &body, "AccessKeyId"),
        secret_access_key: member("the user's key", &body, "SecretAccessKey"),
        session_token: None,
    };
    (long_term, serial_number, seed)
}

/// One virtual MFA device, provisioned through IAM's own `CreateVirtualMFADevice` and enabled
/// for the user with the two codes it emits: the device's serial number and its base32 seed.
///
/// A device of its OWN is what a row presenting a challenge needs: a one-time pass code
/// authenticates once, so two rows presenting one code would be the replay the token service
/// refuses rather than the credential the row is about.
pub(crate) async fn given_a_device(
    router: &MultiServiceRouter,
    account: &Signer,
    device_name: &str,
) -> (String, String) {
    let (status, body) = iam_call(
        router,
        account,
        "CreateVirtualMFADevice",
        &[("VirtualMFADeviceName", device_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateVirtualMFADevice must succeed, got {status}: {body}"
    );
    let serial_number = element(&body, "SerialNumber")
        .unwrap_or_else(|| panic!("the create must answer a SerialNumber, got {body}"));
    // `Base32StringSeed` is a blob, so the wire carries it base64-encoded.
    let encoded = element(&body, "Base32StringSeed")
        .unwrap_or_else(|| panic!("the create must answer the seed, got {body}"));
    let seed = String::from_utf8(
        data_encoding::BASE64
            .decode(encoded.as_bytes())
            .unwrap_or_else(|error| panic!("the seed must be base64, got {encoded:?}: {error}")),
    )
    .expect("the seed is base32 text");

    let step = current_step(SystemTime::now());
    let (status, body) = iam_call(
        router,
        account,
        "EnableMFADevice",
        &[
            ("UserName", USER.to_string()),
            ("SerialNumber", serial_number.clone()),
            ("AuthenticationCode1", pass_code(&seed, step)),
            ("AuthenticationCode2", pass_code(&seed, step + 1)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "EnableMFADevice must succeed, got {status}: {body}"
    );
    (serial_number, seed)
}

/// Write the user's inline document: `iam:GetUser` on that user alone, allowed only `when` the
/// row's clause holds. Replaces whatever document the user carried, so each row is judged on
/// its own clause.
pub(crate) async fn given_the_grant(
    router: &MultiServiceRouter,
    account: &Signer,
    case: &str,
    user_arn: &str,
    clause: Clause,
) {
    let document = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{GET_USER_ACTION}","Resource":"{user_arn}","Condition":{}}}]}}"#,
        clause.condition()
    );
    let (status, body) = iam_call(
        router,
        account,
        "PutUserPolicy",
        &[
            ("UserName", USER.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutUserPolicy must succeed, got {status}: {body}"
    );
}

/// The credential a row presents, minted through the operation its class names.
pub(crate) async fn presented_credential(
    router: &MultiServiceRouter,
    long_term: &Signer,
    case: &str,
    presented: Presented,
    serial_number: &str,
    seed: &str,
) -> Signer {
    let challenge = || {
        vec![
            ("SerialNumber", serial_number.to_string()),
            ("TokenCode", pass_code(seed, current_step(SystemTime::now()))),
        ]
    };
    let (action, params) = match presented {
        Presented::LongTermKey => return long_term.clone(),
        Presented::PlainSession => ("GetSessionToken", vec![("DurationSeconds", "900".to_string())]),
        Presented::MfaSession => {
            let mut params = vec![("DurationSeconds", "900".to_string())];
            params.extend(challenge());
            ("GetSessionToken", params)
        }
        Presented::MfaRoleSession => {
            let mut params = vec![
                (
                    "RoleArn",
                    format!("arn:aws:iam::{}:role/{ROLE_NAME}", emulator_account()),
                ),
                ("RoleSessionName", "mfa-context".to_string()),
            ];
            params.extend(challenge());
            ("AssumeRole", params)
        }
    };
    let (status, body) = sts_call(router, long_term, action, &params).await;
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

/// RULE: a grant conditioned on the multi-factor facts of the signing credential is decided from
/// that credential's own mint — served for a credential a challenge validated, refused for every
/// other one — so an MFA-gated read is reachable with an MFA session and with nothing else.
#[tokio::test]
async fn the_multi_factor_facts_of_the_credential_decide_an_mfa_gated_read() {
    let (router, _engine) = authenticating_emulator();
    let account = Signer::published();
    let account_id = emulator_account();
    let user_arn = format!("arn:aws:iam::{account_id}:user/{USER}");
    let (long_term, serial_number, seed) = given_the_user(&router, &account).await;

    // The role a row's session is assumed from: trusted by the user, and allowed the same read
    // under the same clause — so what decides such a row is the credential and not the document.
    let trust = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"{user_arn}"}},"Action":"sts:AssumeRole"}}]}}"#
    );
    let (status, body) = iam_call(
        &router,
        &account,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreateRole must succeed, got {status}: {body}");

    // The boundary the recorded sequence pins: the key IAM just minted resolves on its FIRST
    // signed call, with no retry and no window in which it is refused.
    let (status, body) = sts_call(&router, &long_term, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "a key IAM just minted must resolve on its first signed call, got {status}: {body}"
    );
    let reported = member("the fresh key", &body, "Arn");
    assert_eq!(
        reported, user_arn,
        "the fresh key must resolve to the user it was minted for, got {reported:?}"
    );

    for (index, Row {
        case,
        presented,
        clause,
        served,
    }) in ROWS.iter().enumerate()
    {
        given_the_grant(&router, &account, case, &user_arn, *clause).await;
        if *presented == Presented::MfaRoleSession {
            let (status, body) = iam_call(
                &router,
                &account,
                "PutRolePolicy",
                &[
                    ("RoleName", ROLE_NAME.to_string()),
                    ("PolicyName", POLICY_NAME.to_string()),
                    (
                        "PolicyDocument",
                        format!(
                            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{GET_USER_ACTION}","Resource":"{user_arn}","Condition":{}}}]}}"#,
                            clause.condition()
                        ),
                    ),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
            );
        }
        // A one-time pass code authenticates ONCE, so a row that presents a challenge presents
        // a code of a device enrolled for that row alone: a second row replaying one code
        // would be the replay the token service refuses rather than the credential class the
        // row is about.
        let (serial_number, seed) = if matches!(
            presented,
            Presented::MfaSession | Presented::MfaRoleSession
        ) {
            given_a_device(&router, &account, &format!("{DEVICE}-{index}")).await
        } else {
            (serial_number.clone(), seed.clone())
        };
        let signer = presented_credential(
            &router,
            &long_term,
            case,
            *presented,
            &serial_number,
            &seed,
        )
        .await;

        let (status, body) =
            iam_call(&router, &signer, GET_USER, &[("UserName", USER.to_string())]).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: a credential the clause admits must be served, got {status}: \
                 {body}"
            );
            let read = member(case, &body, "Arn");
            assert_eq!(
                read, user_arn,
                "case {case:?}: the read must answer the user it addressed, got {read:?}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a credential the clause does not admit must be refused, got \
                 {status}: {body}"
            );
            let code = element(&body, "Code").unwrap_or_default();
            // A session `GetSessionToken` minted with no challenge may not call IAM at all, so
            // its refusal is the unknown-credential class rather than an authorization denial;
            // every other refused row is a resolved principal the clause withheld the grant
            // from.
            let expected = if *presented == Presented::PlainSession {
                UNKNOWN_CREDENTIAL_CODE
            } else {
                AUTHORIZATION_DENIAL
            };
            assert_eq!(
                code, expected,
                "case {case:?}: expected the refusal {expected:?}, got {code:?}: {body}"
            );
        }
    }
}
