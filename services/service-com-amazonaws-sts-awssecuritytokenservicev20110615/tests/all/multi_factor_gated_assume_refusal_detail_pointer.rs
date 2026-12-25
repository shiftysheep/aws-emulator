// SPDX-License-Identifier: CC0-1.0

//! Where the `AccessDenied` message of an `AssumeRole` refused for want of a MULTI-FACTOR
//! challenge ENDS: at the pointer to the authorization detail of the decision that refused it.
//!
//! RULE: an assume refused because the trust policy's grant of the action to the calling
//! principal is narrowed by a `Condition` over one of the credential's multi-factor claims —
//! whether a challenge validated it, how long ago it did — while the request answers NO value
//! for those claims closes its sentence with AWS's pointer at that decision's authorization
//! detail: `. Go to <the console address of the authorization details> for complete details, or
//! call the GetRequestAuthorizationDetails API with the following authorization id:
//! <authorization id>`. The claim "is present in the request context only when the principal
//! uses temporary credentials" (AWS General Reference, *Global condition context keys*), so for
//! a long-term access key presenting no challenge such a clause can never hold and no grant
//! about the action is in force for that credential at all. The clause is fixed text apart from
//! the id, which is minted per refused request and named twice, once in the console address and
//! once as the id to read the detail back with — and the pointer is BACKED: the id resolves,
//! through the very API the sentence names, to the record of this decision.
//!
//! A credential that ANSWERS the claim is the other side of the line: another request of that
//! credential satisfies the clause, so its refusal states the sentence alone, exactly as every
//! other refusal of an assume does (`tests/all/assume_role_denial_authorization_details.rs` is
//! the table for those).
//!
//! No trait of the model governs the text of an `AccessDenied` — `AssumeRole` models only
//! `ExpiredTokenException`, `InvalidContextAssertionException`, `MalformedPolicyDocumentException`,
//! `PackedPolicyTooLargeException` and `RegionDisabledException`
//! (`smithy_query(query="operation",operation="AssumeRole")`) — so this is recorded behaviour,
//! decided per refusal class.
//!
//! The rows differ along what the rule generalises over: WHICH multi-factor claim the clause
//! compares and under WHICH operator (a boolean either way, a presence test, a numeric
//! comparison of the age), WHICH action of the mint the narrowed grant is about (the assume
//! itself, the separate grant of carrying session tags), and WHICH credential signs the refused
//! request (a long-term access key, which answers no value for the claim, and a role session,
//! which answers it).
//!
//! Three crates have to agree for any of it to hold — this service decides the assume, the
//! identity service holds the role and its trust policy, and the authorization-details service
//! serves the record — so they are mounted on one shared engine, as the router mounts them.

use super::assume_role_denial_detail_resolves::{
    authorization_details, emulator_with_authorization_details,
};
use super::sts_sessions::{
    authorization_id, call, element, emulator_account, iam_fixture, member,
    AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE,
};

/// The access key id the fixtures and the long-term-key rows are signed with: the account's own
/// published credential, which names no session here and so carries no value for a multi-factor
/// claim at all.
const ACCOUNT_KEY: &str = "AKIDEMULATORMFAPOINT1";

/// The session name every assume of this suite carries.
const SESSION_NAME: &str = "mfa-pointer-probe";

/// The role a session-signed row assumes FROM: one this account's own principals may assume
/// with no clause at all, so the credential that row signs with is a session of it.
const CALLER_ROLE: &str = "MfaPointerCaller";

/// The two actions a mint has to be allowed to perform here: the assume itself, and the separate
/// grant of carrying session tags ("an administrator must grant you the permissions necessary to
/// pass session tags", `AssumeRole`).
const ASSUME: &str = "sts:AssumeRole";
const TAG_SESSION: &str = "sts:TagSession";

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
    /// The account's own long-term access key, which answers no value for a multi-factor claim.
    LongTermKey,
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
    /// Which action of the mint that narrowed grant is about; the other one is granted outright.
    narrowed: &'static str,
    extra: Vec<(&'static str, String)>,
    signer: Signer,
    expect: Expect,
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
/// the other action of the mint granted outright, both to the account's root — which every
/// principal of this account is covered by.
fn trust(root: &str, narrowed: &str, condition: &str) -> String {
    let other = if narrowed == ASSUME {
        TAG_SESSION
    } else {
        ASSUME
    };
    document(&[
        statement(root, &[narrowed], Some(condition)),
        statement(root, &[other], None),
    ])
}

/// The rows the rule runs over.
fn rows() -> Vec<Row> {
    vec![
        // The recorded class: the grant of the assume admits this caller only `when` a
        // multi-factor challenge backs the request, and a long-term access key presenting none
        // answers nothing for that claim.
        Row {
            case: "the assume demanded of a challenge the long-term key does not present",
            condition: r#"{"Bool":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The same boolean demanding the claim answer `false`: a credential carrying no value
        // for it does not satisfy a `Bool` comparison either way, so no such grant reaches it.
        Row {
            case: "a grant reaching only the requests the claim answers false",
            condition: r#"{"Bool":{"aws:MultiFactorAuthPresent":"false"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The PRESENCE test, which demands the claim be in the request context at all.
        Row {
            case: "a grant reaching only the requests the claim is answered for",
            condition: r#"{"Null":{"aws:MultiFactorAuthPresent":"false"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::LongTermKey,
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
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(ASSUME),
        },
        // The separate grant of CARRYING SESSION TAGS under the same demand: the assume itself
        // is admitted and the refusal is the tagging grant's, so the pointer closes a refusal
        // naming whichever action of the mint the clause put out of reach.
        Row {
            case: "the tagging grant demanded of a challenge the long-term key does not present",
            condition: r#"{"Bool":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string(),
            narrowed: TAG_SESSION,
            extra: vec![
                ("Tags.member.1.Key", TAG_KEY.to_string()),
                ("Tags.member.1.Value", TAG_VALUE.to_string()),
            ],
            signer: Signer::LongTermKey,
            expect: Expect::PointsAtItsDetail(TAG_SESSION),
        },
        // THE OTHER SIDE OF THE LINE: the identical clause refused to a credential that ANSWERS
        // the claim — a role session minted with no challenge, which answers it `false`. Another
        // request of that credential, made from a session a challenge validated, satisfies the
        // clause, so this refusal states the sentence alone.
        Row {
            case: "the same demand of a session that answers the claim",
            condition: r#"{"Bool":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::RoleSession,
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
            signer: Signer::LongTermKey,
            expect: Expect::SentenceAlone(ASSUME),
        },
        // The control: the same claim demanded ABSENT, which the long-term key satisfies by
        // carrying no value for it — so the rows above are refused by the clause and not by the
        // fixture.
        Row {
            case: "a grant reaching only the requests the claim is not answered for",
            condition: r#"{"Null":{"aws:MultiFactorAuthPresent":"true"}}"#.to_string(),
            narrowed: ASSUME,
            extra: Vec::new(),
            signer: Signer::LongTermKey,
            expect: Expect::Minted,
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_refused_for_want_of_a_multi_factor_challenge_points_at_its_detail() {
    let router = emulator_with_authorization_details();
    let setup = "the roles these assumes are decided on";
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");

    // The caller the long-term-key rows are refused as, read back from this emulator rather than
    // written down here.
    let (status, identity) = call(&router, ACCOUNT_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let key_arn = member(setup, &identity, "Arn");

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
    for (index, row) in rows().into_iter().enumerate() {
        let role_name = format!("MfaPointer{index}");
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            row.case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(&root, row.narrowed, &row.condition),
                ),
            ],
        )
        .await;
        let role_arn = member(row.case, &created, "Arn");
        let (signing_key, principal) = match row.signer {
            Signer::LongTermKey => (ACCOUNT_KEY, key_arn.as_str()),
            Signer::RoleSession => (session_key.as_str(), session_arn.as_str()),
        };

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
}
