// SPDX-License-Identifier: CC0-1.0

//! Where the `AccessDenied` message of an `AssumeRole` refused for want of a MULTI-FACTOR
//! challenge ENDS: at the pointer to the authorization detail of the decision that refused it,
//! for the callers the account holds a device for, and at the sentence itself for the rest.
//!
//! RULE: an assume refused because the trust policy's grant of the action to the calling
//! principal is narrowed by a `Condition` over one of the credential's multi-factor claims —
//! whether a challenge validated it, how long ago it did — while the request answers NO value for
//! those claims closes its sentence with AWS's pointer at that decision's authorization detail
//! `. Go to <the console address of the authorization details> for complete details, or call the
//! GetRequestAuthorizationDetails API with the following authorization id: <authorization id>`
//! ONLY where the account holds a multi-factor device enrolled for that principal; a principal
//! the account holds no device for is left the one sentence naming the principal, the action and
//! the role.
//!
//! Both halves follow the same fact about the claim: it "is present in the request context only
//! when the principal uses temporary credentials" (AWS General Reference, *Global condition
//! context keys*), so a long-term access key answers nothing for it. Where the account holds that
//! principal a device, the trust document and the enrolment are both already in place and the
//! SAME credential, presenting that device's one-time pass code, is admitted — the control at the
//! end of this suite proves it — so what refused this request is a decision about this request,
//! and the clause hands over the id to read it by, named twice, once in the console address and
//! once as the id the API takes. Where the account holds the principal no device, no request that
//! credential could make answers the claim: the refusal names an enrolment the account has yet to
//! perform rather than a decision to read, and stops at its sentence.
//!
//! The pointer, where it is handed out, is BACKED: the id resolves, through the very API the
//! sentence names, to the record of this decision.
//!
//! A credential that ANSWERS the claim is the other side of the line too: another request of that
//! credential satisfies the clause, so its refusal states the sentence alone, exactly as every
//! other refusal of an assume does (`tests/all/assume_role_denial_authorization_details.rs` is the
//! table for those).
//!
//! No trait of the model governs the text of an `AccessDenied` — `AssumeRole` models only
//! `ExpiredTokenException`, `InvalidContextAssertionException`, `MalformedPolicyDocumentException`,
//! `PackedPolicyTooLargeException` and `RegionDisabledException`
//! (`smithy_query(query="operation",operation="AssumeRole")`) — so this is recorded behaviour,
//! decided per refusal class.
//!
//! The rows differ along what the rule generalises over: WHICH multi-factor claim the clause
//! compares and under WHICH operator (a boolean either way, a presence test, a numeric comparison
//! of the age), WHICH action of the mint the narrowed grant is about (the assume itself, the
//! separate grant of carrying session tags, the separate grant of setting the session's source
//! identity), WHOM the trust document names as the principal it grants to (the account's root,
//! or the signing principal itself), and WHICH credential signs the refused request (the
//! long-term key of a user the account holds a device for, the long-term key of a user it holds
//! none for, the account's own published credential, which it holds no user record of at all, and
//! a role session, which answers the claim).
//!
//! Three crates have to agree for any of it to hold — this service decides the assume, the
//! identity service holds the role, its trust policy and the enrolled devices, and the
//! authorization-details service serves the record — so they are mounted on one shared engine, as
//! the router mounts them.

use std::time::SystemTime;

use super::assume_role_denial_detail_resolves::{
    authorization_details, emulator_with_authorization_details,
};
use super::mfa_challenged_mints::{current_step, given_enabled_device, pass_code};
use super::sts_sessions::{
    authorization_id, call, element, emulator_account, iam_fixture, member,
    AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE,
};

/// The access key id the fixtures are signed with, and the one the account-credential rows
/// present: the account's own published credential, which the identity service holds no user
/// record of — so no device is, or can be, enrolled for it.
const ACCOUNT_KEY: &str = "AKIDEMULATORMFAPOINT1";

/// The session name every assume of this suite carries.
const SESSION_NAME: &str = "mfa-pointer-probe";

/// The role a session-signed row assumes FROM: one this account's own principals may assume
/// with no clause at all, so the credential that row signs with is a session of it.
const CALLER_ROLE: &str = "MfaPointerCaller";

/// The IAM user the account holds a multi-factor device for, and the one it holds none for: the
/// two sides of the line this suite draws.
const ENROLLED_USER: &str = "MfaPointerEnrolled";
const UNENROLLED_USER: &str = "MfaPointerUnenrolled";

/// The virtual MFA device enrolled for [`ENROLLED_USER`].
const ENROLLED_DEVICE: &str = "mfa-pointer-device";

/// The three actions a mint has to be allowed to perform here: the assume itself, the separate
/// grant of carrying session tags ("an administrator must grant you the permissions necessary to
/// pass session tags", `AssumeRole`), and the separate grant of setting the session's source
/// identity ("you can use the `sts:SourceIdentity` condition key in a role trust policy",
/// `AssumeRoleRequest$SourceIdentity`).
const ASSUME: &str = "sts:AssumeRole";
const TAG_SESSION: &str = "sts:TagSession";
const SET_SOURCE_IDENTITY: &str = "sts:SetSourceIdentity";

/// Every action of the mint, so the grant a row does NOT narrow is granted outright whichever
/// one it narrows.
const MINT_ACTIONS: &[&str] = &[ASSUME, TAG_SESSION, SET_SOURCE_IDENTITY];

/// The source identity the rows about the source-identity grant set
/// (`AssumeRoleRequest$SourceIdentity`, length 2-256, pattern `^[\w+=,.@-]*$`).
const ORIGIN_IDENTITY: &str = "mfa-pointer-origin";

/// The session tag the row about the tagging grant sets.
const TAG_KEY: &str = "team";
const TAG_VALUE: &str = "research";

/// The external id the control row's clause demands, and the one its request carries instead.
const DEMANDED_EXTERNAL_ID: &str = "shared-secret-1";
const PRESENTED_EXTERNAL_ID: &str = "shared-secret-2";

/// The alphabet the modelled `authorizationId` admits
/// (`GetRequestAuthorizationDetailsInput$authorizationId`, pattern
/// `^[0123456789abcdefghijklmnopqrstuvwxyz]+$`), which the id the pointer hands out has to be
/// spelled in for the read the pointer names to accept it.
const AUTHORIZATION_ID_ALPHABET: &str = "0123456789abcdefghijklmnopqrstuvwxyz";

/// Which credential signs a row's refused assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signer {
    /// The long-term access key of an IAM user the account holds an enrolled device for: it
    /// answers no value for a multi-factor claim, and a request of it that presents the device's
    /// pass code is admitted.
    EnrolledUserKey,
    /// The long-term access key of an IAM user the account holds NO device for: no request it
    /// could make answers the claim.
    UnenrolledUserKey,
    /// The account's own published credential, which the account holds no user record of and so
    /// holds no device for either.
    AccountCredential,
    /// A session of a role minted with no challenge, which answers the claim with `false`.
    RoleSession,
}

/// What a row expects of its assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The documents in force admit it, so a session is minted.
    Minted,
    /// Refused, naming `action`, with the message closing at the pointer to the decision's
    /// authorization detail.
    PointsAtItsDetail(&'static str),
    /// Refused, naming `action`, with the message stopping at the sentence.
    SentenceAlone(&'static str),
}

/// One row: the `Condition` narrowing the trust policy's grants, what the assume carries beside
/// the role and the session name, who signs it and what it answers.
struct Row {
    case: &'static str,
    /// The clause the grant of [`Row::narrowed`] is narrowed by.
    condition: String,
    /// Which action of the mint that narrowed grant is about; the others are granted outright.
    narrowed: &'static str,
    extra: Vec<(&'static str, String)>,
    signer: Signer,
    /// Whom the trust document names as the principal it grants to.
    grantee: Grantee,
    expect: Expect,
}

/// Whom a row's trust document names as the principal of its statements: the one dimension of
/// HOW the withheld grant reaches the calling credential at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grantee {
    /// The account's root, which every principal of this account is covered by.
    AccountRoot,
    /// The signing principal's own ARN, which is how a trust document reaches one caller alone.
    TheSignerItself,
}

/// One trust-policy statement: `actions` granted to `principal`, under `condition` where one is
/// written.
fn statement(principal: &str, actions: &[&str], condition: Option<&str>) -> String {
    let actions = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    let condition = condition
        .map(|clause| format!(",\"Condition\":{clause}"))
        .unwrap_or_default();
    format!(
        "{{\"Effect\":\"Allow\",\"Principal\":{{\"AWS\":\"{principal}\"}},\
         \"Action\":[{actions}]{condition}}}"
    )
}

/// A trust policy holding `statements`.
fn document(statements: &[String]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// The trust policy a row's role carries: the grant of `narrowed` under the row's clause, and
/// every OTHER action of the mint granted outright, all to `grantee` — so what the row is
/// refused by is its clause and never a grant the document never made.
fn trust(grantee: &str, narrowed: &str, condition: &str) -> String {
    let others: Vec<&str> = MINT_ACTIONS
        .iter()
        .copied()
        .filter(|action| *action != narrowed)
        .collect();
    document(&[
        statement(grantee, &[narrowed], Some(condition)),
        statement(grantee, &others, None),
    ])
}

/// The clause demanding a multi-factor challenge, which the rows on both sides of the line are
/// refused by.
fn challenge_demanded() -> String {
    r#"{"Bool":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string()
}

/// The rows the rule runs over.
fn rows() -> Vec<Row> {
    vec![
        // The recorded class that DOES point at its detail: the grant admits this caller only
        // `when` a multi-factor challenge backs the request, the long-term key presents none —
        // and the account holds that user a device, so the same key presenting its pass code
        // would have been admitted.
        Row {
            case: "the assume demanded of a challenge the enrolled user's key does not present",
            condition: challenge_demanded(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The same boolean demanding the claim answer `false`: a credential carrying no value
        // for it does not satisfy a `Bool` comparison either way, so no such grant reaches it.
        Row {
            case: "a grant reaching only the requests the claim answers false",
            condition: r#"{"Bool":{"aws:MultiFactorAuthPresent":"false"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The PRESENCE test, which demands the claim be in the request context at all.
        Row {
            case: "a grant reaching only the requests the claim is answered for",
            condition: r#"{"Null":{"aws:MultiFactorAuthPresent":"false"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The OTHER multi-factor claim, compared numerically: how long ago the challenge
        // validated the credential, which a credential no challenge validated answers nothing
        // for.
        Row {
            case: "a grant reaching only the credentials validated within a window",
            condition: r#"{"NumericLessThan":{"aws:MultiFactorAuthAge":"3600"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The separate grant of CARRYING SESSION TAGS under the same demand: the assume itself
        // is admitted and the refusal is the tagging grant's, so the pointer closes a refusal
        // naming whichever action of the mint the clause put out of reach.
        Row {
            case: "the tagging grant demanded of a challenge the enrolled user's key does not \
                   present",
            condition: challenge_demanded(),
            narrowed: TAG_SESSION,
            extra: vec![
                ("Tags.member.1.Key", TAG_KEY.to_string()),
                ("Tags.member.1.Value", TAG_VALUE.to_string()),
            ],
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(TAG_SESSION),
        },
        // THE LINE ITSELF: the identical clause, the identical class of credential, refused to a
        // user the account holds NO device for. No request that key could make answers the
        // claim, so the refusal names an enrolment to perform rather than a decision to read.
        Row {
            case: "the same demand of a user the account holds no device for",
            condition: challenge_demanded(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::UnenrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // ... the same, over the other multi-factor claim, so the line is drawn by the enrolment
        // and not by which claim the clause compares.
        Row {
            case: "the age window against a user the account holds no device for",
            condition: r#"{"NumericLessThan":{"aws:MultiFactorAuthAge":"3600"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::UnenrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // ... and the same for the credential the account PUBLISHES, which it holds no user
        // record of at all, so there is no enrolment of its own to read.
        Row {
            case: "the same demand of the account's own published credential",
            condition: challenge_demanded(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::AccountCredential,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // ... and the tagging grant on that same side of the line, so the action a refusal names
        // does not move it either.
        Row {
            case: "the tagging grant demanded of a user the account holds no device for",
            condition: challenge_demanded(),
            narrowed: TAG_SESSION,
            extra: vec![
                ("Tags.member.1.Key", TAG_KEY.to_string()),
                ("Tags.member.1.Value", TAG_VALUE.to_string()),
            ],
            signer: Signer::UnenrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(TAG_SESSION),
        },
        // THE OTHER SIDE OF THE LINE: the identical clause refused to a credential that ANSWERS
        // the claim — a role session minted with no challenge, which answers it `false`. Another
        // request of that credential, made from a session a challenge validated, satisfies the
        // clause, so this refusal states the sentence alone.
        Row {
            case: "the same demand of a session that answers the claim",
            condition: challenge_demanded(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::RoleSession,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // ... and a grant narrowed by a clause over something the REQUEST carries rather than
        // over the credential's authentication: the same long-term key naming the external id
        // the clause demands is admitted, so that refusal is the sentence alone.
        Row {
            case: "a grant narrowed by an external id the request contradicts",
            condition: format!(
                "{{\"StringEquals\":{{\"sts:ExternalId\":\"{DEMANDED_EXTERNAL_ID}\"}}}}"
            ),
            narrowed: ASSUME,
            extra: vec![("ExternalId", PRESENTED_EXTERNAL_ID.to_string())],
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // The same demand written against the signing user's OWN ARN rather than against the
        // account's root: how the document reaches this caller is not what the line is drawn by,
        // so a grant narrowed to one named principal is refused alike and points at its detail.
        Row {
            case: "the assume demanded of a challenge by a document naming the enrolled user \
                   itself",
            condition: challenge_demanded(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::TheSignerItself,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The THIRD grant of the mint under the same demand: setting the session's source
        // identity. The assume itself is admitted and the refusal is that grant's, so the
        // refusal the pointer closes names whichever action of the mint the clause put out of
        // reach.
        Row {
            case: "the source-identity grant demanded of a challenge the enrolled user's key \
                   does not present",
            condition: challenge_demanded(),
            narrowed: SET_SOURCE_IDENTITY,
            extra: vec![("SourceIdentity", ORIGIN_IDENTITY.to_string())],
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::PointsAtItsDetail(SET_SOURCE_IDENTITY),
        },
        // ... and that same grant on the other side of the line, so the action a refusal names
        // does not move it there either.
        Row {
            case: "the source-identity grant demanded of a user the account holds no device for",
            condition: challenge_demanded(),
            narrowed: SET_SOURCE_IDENTITY,
            extra: vec![("SourceIdentity", ORIGIN_IDENTITY.to_string())],
            signer: Signer::UnenrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::SentenceAlone(SET_SOURCE_IDENTITY),
        },
        // The control: the same claim demanded ABSENT, which the long-term key satisfies by
        // carrying no value for it — so the rows above are refused by the clause and not by the
        // fixture.
        Row {
            case: "a grant reaching only the requests the claim is not answered for",
            condition: r#"{"Null":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::EnrolledUserKey,
            grantee: Grantee::AccountRoot,
            expect: Expect::Minted,
        },
    ]
}

/// The IAM user `user_name` and its own long-term access key, both through the identity
/// service's own operations: the key id a row signs with, and the ARN its refusals name.
async fn given_user_with_a_key(
    router: &::smithy_server_runtime::MultiServiceRouter,
    user_name: &str,
) -> (String, String) {
    let case = "the users these assumes are signed as";
    let created = iam_fixture(
        router,
        ACCOUNT_KEY,
        case,
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let user_arn = member(case, &created, "Arn");
    let key = iam_fixture(
        router,
        ACCOUNT_KEY,
        case,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    (member(case, &key, "AccessKeyId"), user_arn)
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_refused_for_want_of_a_multi_factor_challenge_points_at_its_detail() {
    let router = emulator_with_authorization_details();
    let setup = "the roles these assumes are decided on";
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");

    // The caller the account-credential rows are refused as, read back from this emulator rather
    // than written down here.
    let (status, identity) = call(&router, ACCOUNT_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let account_arn = member(setup, &identity, "Arn");

    // The two IAM users, and the device the account holds for ONE of them — enrolled through the
    // identity service's own operations, so the enrolment the decision reads is the one that
    // account really holds.
    let (enrolled_key, enrolled_arn) = given_user_with_a_key(&router, ENROLLED_USER).await;
    let (unenrolled_key, unenrolled_arn) = given_user_with_a_key(&router, UNENROLLED_USER).await;
    let (serial_number, seed) = given_enabled_device(&router, ENROLLED_USER, ENROLLED_DEVICE).await;

    // The session a row signs with: a session of a role this account may assume outright, minted
    // with no challenge, so it answers the multi-factor claim with `false`.
    let created = iam_fixture(
        &router,
        ACCOUNT_KEY,
        setup,
        "CreateRole",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                document(&[statement(&root, &[ASSUME], None)]),
            ),
        ],
    )
    .await;
    let caller_role_arn = member(setup, &created, "Arn");
    let (status, body) = call(
        &router,
        ACCOUNT_KEY,
        "AssumeRole",
        &[
            ("RoleArn", caller_role_arn),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: the session a row signs with must be minted, got {status}: {body}"
    );
    let session_key = member(setup, &body, "AccessKeyId");
    let session_arn = member(setup, &body, "Arn");

    let mut handed_out: Vec<String> = Vec::new();
    let mut demanded_role: Option<String> = None;
    for (index, row) in rows().into_iter().enumerate() {
        let role_name = format!("MfaPointer{index}");
        let (signing_key, principal) = match row.signer {
            Signer::EnrolledUserKey => (enrolled_key.as_str(), enrolled_arn.as_str()),
            Signer::UnenrolledUserKey => (unenrolled_key.as_str(), unenrolled_arn.as_str()),
            Signer::AccountCredential => (ACCOUNT_KEY, account_arn.as_str()),
            Signer::RoleSession => (session_key.as_str(), session_arn.as_str()),
        };
        // Whom the document grants to, which decides how the withheld grant reaches this caller:
        // the account's root, or the signing principal itself.
        let grantee = match row.grantee {
            Grantee::AccountRoot => root.as_str(),
            Grantee::TheSignerItself => principal,
        };
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            row.case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(grantee, row.narrowed, &row.condition),
                ),
            ],
        )
        .await;
        let role_arn = member(row.case, &created, "Arn");
        if row.signer == Signer::EnrolledUserKey
            && row.narrowed == ASSUME
            && row.grantee == Grantee::AccountRoot
            && row.condition == challenge_demanded()
        {
            // The role the closing control assumes with a live pass code: the very document the
            // first row was refused on.
            demanded_role = Some(role_arn.clone());
        }

        let mut params = vec![
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ];
        params.extend(row.extra.iter().cloned());
        let (status, body) = call(&router, signing_key, "AssumeRole", &params).await;

        let action = match row.expect {
            Expect::Minted => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the satisfied gate must admit the assume, got {status}: {body}",
                    row.case
                );
                assert!(
                    element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
                    "case {:?}: an admitted assume must mint a credential, got {body}",
                    row.case
                );
                continue;
            }
            Expect::PointsAtItsDetail(action) | Expect::SentenceAlone(action) => action,
        };
        assert_eq!(
            status, 403,
            "case {:?}: the assume must be refused, got {status}: {body}",
            row.case
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {:?}: expected the AccessDenied code, got {body}",
            row.case
        );
        let message = member(row.case, &body, "Message");
        let sentence = format!(
            "User: {principal} is not authorized to perform: {action} on resource: {role_arn}"
        );

        if row.expect == Expect::SentenceAlone(action) {
            assert_eq!(
                message, sentence,
                "case {:?}: expected the refusal to state its sentence alone, got {message:?}",
                row.case
            );
            continue;
        }

        // The id the pointer hands out, read back out of the message the way a client reads it.
        let id = authorization_id(&message).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the refusal to close with the pointer at its authorization \
                 detail, got {message:?}",
                row.case
            )
        });
        assert!(
            !id.is_empty() && id.chars().all(|spelled| AUTHORIZATION_ID_ALPHABET.contains(spelled)),
            "case {:?}: expected an authorization id in the alphabet the read admits, got {id:?}",
            row.case
        );
        assert_eq!(
            message,
            format!("{sentence}{AUTHORIZATION_DETAILS_CONSOLE}{id}{AUTHORIZATION_DETAILS_API}{id}"),
            "case {:?}: expected the sentence closed by the pointer at its detail, got {message:?}",
            row.case
        );

        // ... and it RESOLVES, through the API the sentence names, to the record of this very
        // decision.
        let (status, detail) = authorization_details(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {:?}: the authorization id {id:?} the refusal handed out must resolve, got \
             {status}: {detail:?}",
            row.case
        );
        let evaluation = &detail["evaluations"][0];
        assert_eq!(
            (
                evaluation["action"].as_str(),
                evaluation["resource"].as_str(),
            ),
            (Some(action), Some(role_arn.as_str())),
            "case {:?}: expected the record of this decision, got {detail:?}",
            row.case
        );
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {:?}: a refused assume must mint nothing, got {body}",
            row.case
        );
        handed_out.push(id);
    }

    let distinct: ::std::collections::BTreeSet<&String> = handed_out.iter().collect();
    assert_eq!(
        distinct.len(),
        handed_out.len(),
        "expected each refusal to name its own authorization id, got {handed_out:?}"
    );

    // The control the first row's reading rests on: the SAME key, against the SAME document,
    // presenting the pass code of the device the account holds for that user, is admitted — so
    // the grant that refusal could not find was within that credential's reach, which is what
    // separates it from the user holding no device at all.
    let case = "the enrolled user's key presenting its device's pass code";
    let role_arn = demanded_role.expect("a row demanded a challenge of the enrolled user's key");
    let (status, body) = call(
        &router,
        &enrolled_key,
        "AssumeRole",
        &[
            ("RoleArn", role_arn),
            ("RoleSessionName", SESSION_NAME.to_string()),
            ("SerialNumber", serial_number),
            (
                "TokenCode",
                pass_code(&seed, current_step(SystemTime::now())),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the satisfied challenge must admit the assume, got {status}: {body}"
    );
    assert!(
        element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
        "case {case:?}: an admitted assume must mint a credential, got {body}"
    );
}
