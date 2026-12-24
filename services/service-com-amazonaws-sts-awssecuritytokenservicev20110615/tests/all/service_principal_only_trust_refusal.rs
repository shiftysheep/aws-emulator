// SPDX-License-Identifier: CC0-1.0

//! What an `AssumeRole` against a role whose trust policy admits ONLY SERVICE PRINCIPALS says.
//!
//! RULE: a role whose trust policy grants the assume to service principals alone names no
//! identity of the account, so an `AssumeRole` signed by one of the account's own identities is
//! refused with HTTP 403 `AccessDenied` whose message is the ONE sentence naming the principal
//! that signed — the ARN `GetCallerIdentity` reports for the signing credential — the action it
//! asked to perform and the role ARN the request addressed, and NOTHING after that sentence: no
//! deny reason, no authorization id, no console address of the decision and no other pointer at
//! it. This service states WHAT it refused and never WHY, so the refusal of this class carries
//! the sentence alone whichever service the document names, however the `Service` element is
//! spelled and whichever class of the account's credentials signed.
//!
//! The rows differ along what the rule generalises over: WHICH service the trust policy names,
//! WHICH form the `Service` element takes (a bare string, a one-element array, an array of
//! several), HOW MANY statements name a service, WHICH actions those statements grant beside the
//! assume, how the DNS-style name is CASED, WHETHER the role carries identity-based permissions
//! of its own, and WHICH credential class signs the refused request (an IAM user's own long-term
//! key, a session of a role). Each row is paired with the POSITIVE CONTROL of the SAME document
//! once the caller's own principal is written into it, which is served — so each refusal is about
//! the document admitting no identity and about nothing else the rows differ in.
//!
//! What a role is PERMITTED to do is a separate question from who may assume it: a role carrying
//! an inline policy of its own is assumed by exactly the principals its trust policy admits, and
//! the permissions that policy grants are named nowhere in the refusal either.
//!
//! The second suite below states the same rule as the INVARIANT it is over repeated asking: a
//! refusal of this class is a decision about the documents in force, so asking again — under
//! another session name, any number of times — is refused with the byte-identical sentence, with
//! nothing accumulated after it and nothing minted by any of the attempts.
//!
//! IAM is mounted beside this service on the one shared engine, as the router mounts them: every
//! role and every trust policy is written through IAM's own operations, so each decision reads
//! what those calls stored.

use super::sts_sessions::{
    call, denial_sentence_alone, element, emulator_account, emulator_with_iam, iam_fixture, member,
    LONG_TERM_KEY,
};

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORSERVICE1";

/// The action every row asks to perform, the grant one row writes beside it, and the session
/// name the refused requests ask for.
const ASSUME: &str = "sts:AssumeRole";
const TAG_SESSION: &str = "sts:TagSession";
const SESSION_NAME: &str = "service-trust-probe";

/// The name the row whose role holds identity-based permissions of its own files them under, and
/// the document it files: a grant of an action on another service's resources, which says what the
/// ROLE may do and nothing about who may assume it.
const INLINE_POLICY_NAME: &str = "ServiceTrustInline";
const INLINE_POLICY_DOCUMENT: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\
                                      \"Allow\",\"Action\":\"sqs:SendMessage\",\
                                      \"Resource\":\"*\"}]}";

/// The session name the caller role is itself assumed under.
const CALLER_SESSION: &str = "service-trust-caller";

/// The role a row signed by a session assumes FROM.
const CALLER_ROLE: &str = "ServiceTrustCaller";

/// The service principals the rows name.
///
/// SOURCE: `iam::state::trust_policy_principals::REGIONLESS_SERVICE_PRINCIPALS`, the principals
/// AWS publishes without a Region — so each of these is a `Service` value IAM's own writes
/// accept, rather than one its trust-policy reading refuses. WHICH of them a document names is
/// exactly what the rule generalises over: none of them is an identity of the account.
const EC2: &str = "ec2.amazonaws.com";
const S3: &str = "s3.amazonaws.com";
const ECS_TASKS: &str = "ecs-tasks.amazonaws.com";
const EVENTS: &str = "events.amazonaws.com";
const API_GATEWAY: &str = "apigateway.amazonaws.com";
const GLUE: &str = "glue.amazonaws.com";
const KMS: &str = "kms.amazonaws.com";
const LAMBDA: &str = "lambda.amazonaws.com";
const SNS: &str = "sns.amazonaws.com";
const SQS: &str = "sqs.amazonaws.com";

/// One statement granting `actions` to the principal object `principal`.
fn statement(principal: &str, actions: &[&str]) -> String {
    let actions = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"Effect\":\"Allow\",\"Principal\":{principal},\"Action\":[{actions}]}}")
}

/// A trust policy holding `statements`.
fn document(statements: &[String]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// The `Principal` object naming `service` as a bare STRING, the form the model's own
/// `CreateRole` example writes.
fn service_string(service: &str) -> String {
    format!("{{\"Service\":\"{service}\"}}")
}

/// The `Principal` object naming `services` as an ARRAY, the other form the policy language
/// admits for a principal type's value.
fn service_array(services: &[&str]) -> String {
    let services = services
        .iter()
        .map(|service| format!("\"{service}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"Service\":[{services}]}}")
}

/// The `Principal` object naming an identity of the account by ARN: what the positive control
/// writes into the row's document beside the services it already names.
fn aws_principal(arn: &str) -> String {
    format!("{{\"AWS\":\"{arn}\"}}")
}

/// Which credential signs a row's refused assume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signer {
    /// An IAM user's own long-term access key, which no identity-based document bounds.
    LongTermKey,
    /// A session of a role of this account, so the class of the credential is the other one a
    /// caller of this service presents.
    RoleSession,
}

/// One row: the service-principal-only statements the role's trust policy carries, and who
/// signs the assume it refuses.
struct Row {
    case: &'static str,
    statements: Vec<String>,
    signer: Signer,
    /// The identity-based policy the role carries of its own, filed on it before the assume is
    /// asked for — `None` for a role holding none.
    inline_policy: Option<&'static str>,
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_of_a_service_principal_only_trust_states_its_sentence_alone() {
    let (router, _engine) = emulator_with_iam();
    let setup = "the caller a session-signed row assumes from";
    let account = emulator_account();

    // The CALLER of the session-signed rows: a role this account's own principals may assume.
    let created = iam_fixture(
        &router,
        ACCOUNT_KEY,
        setup,
        "CreateRole",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                document(&[statement(
                    &aws_principal(&format!("arn:aws:iam::{account}:root")),
                    &[ASSUME],
                )]),
            ),
        ],
    )
    .await;
    let caller_role_arn = member(setup, &created, "Arn");
    let (status, body) = call(
        &router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", caller_role_arn.clone()),
            ("RoleSessionName", CALLER_SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: assuming {CALLER_ROLE} must succeed, got {status}: {body}"
    );
    let session_key = member(setup, &body, "AccessKeyId");
    let session_arn = member(setup, &body, "Arn");

    // The identity the account's own long-term key speaks for, READ BACK from this emulator
    // rather than written down here: the refusal names the ARN `GetCallerIdentity` reports for
    // the signing credential, so that read is where the expected sentence gets it.
    let (status, identity) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let user_arn = member(setup, &identity, "Arn");

    let rows: Vec<Row> = vec![
        // The recorded case: one statement naming one service as a bare string.
        Row {
            case: "one service principal written as a bare string",
            statements: vec![statement(&service_string(EC2), &[ASSUME])],
            signer: Signer::LongTermKey,
            inline_policy: None,
        },
        // ... the same shape for ANOTHER service, signed by a session of a role: neither which
        // service is named nor which class of credential asked changes the wording.
        Row {
            case: "another service principal, assumed by a session of a role",
            statements: vec![statement(&service_string(S3), &[ASSUME])],
            signer: Signer::RoleSession,
            inline_policy: None,
        },
        // The other FORM the principal type's value takes: a one-element array.
        Row {
            case: "a service principal written as a one-element array",
            statements: vec![statement(&service_array(&[ECS_TASKS]), &[ASSUME])],
            signer: Signer::LongTermKey,
            inline_policy: None,
        },
        // ... and an array of SEVERAL services: more services admitted is no identity admitted.
        Row {
            case: "several service principals in one array",
            statements: vec![statement(&service_array(&[EVENTS, API_GATEWAY]), &[ASSUME])],
            signer: Signer::LongTermKey,
            inline_policy: None,
        },
        // TWO statements, each naming its own service: the count of statements does not change
        // what the document admits either.
        Row {
            case: "two statements, each naming its own service principal",
            statements: vec![
                statement(&service_string(GLUE), &[ASSUME]),
                statement(&service_string(API_GATEWAY), &[ASSUME]),
            ],
            signer: Signer::RoleSession,
            inline_policy: None,
        },
        // The DNS-style name spelled in another case, which addresses the same service.
        Row {
            case: "a service principal spelled in another case",
            statements: vec![statement(&service_string("EC2.AmazonAWS.com"), &[ASSUME])],
            signer: Signer::LongTermKey,
            inline_policy: None,
        },
        // The service granted the session-tag action BESIDE the assume: a second grant to the
        // same non-identity principal is still nothing this caller holds.
        Row {
            case: "a service principal granted the session-tag action beside the assume",
            statements: vec![statement(&service_string(KMS), &[ASSUME, TAG_SESSION])],
            signer: Signer::LongTermKey,
            inline_policy: None,
        },
        // The role holding identity-based PERMISSIONS of its own, beside a trust policy that
        // still admits only a service: what the role may do is no part of who may assume it, so
        // the refusal states the same sentence and names the grant nowhere in it.
        Row {
            case: "a service principal only, on a role carrying an inline policy of its own",
            statements: vec![statement(&service_string(EC2), &[ASSUME])],
            signer: Signer::LongTermKey,
            inline_policy: Some(INLINE_POLICY_DOCUMENT),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            statements,
            signer,
            inline_policy,
        } = row;
        let (signing_key, principal) = match signer {
            Signer::LongTermKey => (LONG_TERM_KEY, user_arn.as_str()),
            Signer::RoleSession => (session_key.as_str(), session_arn.as_str()),
        };
        // The principal the POSITIVE CONTROL writes into the row's own document: the identity
        // that signs it — a user by its own ARN, a session by the ARN of the role it is a
        // session of, which is how a trust policy names the identity behind a session.
        let admitted = match signer {
            Signer::LongTermKey => user_arn.clone(),
            Signer::RoleSession => caller_role_arn.clone(),
        };

        let role_name = format!("ServiceTrustTarget{index}");
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                ("AssumeRolePolicyDocument", document(&statements)),
            ],
        )
        .await;
        let role_arn = member(case, &created, "Arn");

        // The permissions the role itself holds, where the row gives it any: filed through IAM's
        // own write, so the decision below is made about a role the account really granted
        // something.
        if let Some(policy) = inline_policy {
            iam_fixture(
                &router,
                ACCOUNT_KEY,
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role_name.clone()),
                    ("PolicyName", INLINE_POLICY_NAME.to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
            // ... and READ BACK through IAM's own report that the role really carries it, so the
            // row stands on a role the account granted something rather than on a write that
            // merely answered.
            let listed = iam_fixture(
                &router,
                ACCOUNT_KEY,
                case,
                "ListRolePolicies",
                &[("RoleName", role_name.clone())],
            )
            .await;
            assert_eq!(
                element(&listed, "member").as_deref(),
                Some(INLINE_POLICY_NAME),
                "case {case:?}: expected IAM to report the policy filed on the role, got {listed}"
            );
        }

        let (status, body) = call(
            &router,
            signing_key,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 403,
            "case {case:?}: a trust policy admitting only a service must refuse this caller, got \
             {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused assume must mint nothing, got {body}"
        );
        let message = member(case, &body, "Message");
        let sentence = format!(
            "User: {principal} is not authorized to perform: {ASSUME} on resource: {role_arn}"
        );
        assert_eq!(
            message,
            denial_sentence_alone(&sentence, &message),
            "case {case:?}: expected the refusal to be the sentence {sentence:?} and nothing \
             after it, got {message:?}"
        );

        // The POSITIVE CONTROL: the row's own document with the caller's principal written in
        // beside the services it already names is served, so the refusal above is about the
        // document admitting no identity.
        let mut admitting = statements.clone();
        admitting.push(statement(&aws_principal(&admitted), &[ASSUME]));
        iam_fixture(
            &router,
            ACCOUNT_KEY,
            case,
            "UpdateAssumeRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyDocument", document(&admitting)),
            ],
        )
        .await;
        let (status, body) = call(
            &router,
            signing_key,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same document naming this caller must be served, got {status}: \
             {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
            "case {case:?}: the served assume must mint a credential, got {body}"
        );
    }
}

/// The session names the repeated attempts of the suite below ask for: the sentence names the
/// principal, the action and the role and NOT the session, so the name a further attempt asks
/// under cannot change the refusal it is answered with.
const REPEATED_SESSION_NAMES: [&str; 4] = ["s1", "s2", "s3", "s4"];

/// RULE: a refusal of this class is a decision about the documents in force and nothing about the
/// asking, so every further `AssumeRole` against the same service-principal-only trust policy is
/// answered with the byte-identical HTTP 403 `AccessDenied` sentence — the principal that signed,
/// the action and the role ARN, and nothing after it — however many times it is asked and under
/// whichever session name, and no attempt mints anything or leaves a trace in the next one's
/// message.
///
/// The rows differ in WHICH services the document names and in HOW the `Service` element names
/// them (one as a bare string, several in an array, several statements each with its own), with
/// the services of the recorded class among them; the attempts within a row differ in the session
/// name asked for.
#[tokio::test]
async fn a_refused_assume_states_the_same_sentence_however_often_it_is_asked() {
    let (router, _engine) = emulator_with_iam();
    let setup = "the identity the refused attempts sign with";

    // The refusal names the ARN `GetCallerIdentity` reports for the signing credential, so the
    // expected sentence takes it from that read rather than writing it down here.
    let (status, identity) = call(&router, LONG_TERM_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "case {setup:?}: GetCallerIdentity must answer, got {status}: {identity}"
    );
    let user_arn = member(setup, &identity, "Arn");

    let rows = [
        (
            "one service principal written as a bare string",
            vec![statement(&service_string(LAMBDA), &[ASSUME])],
        ),
        (
            "several service principals in one array",
            vec![statement(&service_array(&[SNS, SQS]), &[ASSUME])],
        ),
        (
            "two statements, each naming its own service principal",
            vec![
                statement(&service_string(LAMBDA), &[ASSUME]),
                statement(&service_string(SQS), &[ASSUME, TAG_SESSION]),
            ],
        ),
    ];

    for (index, (case, statements)) in rows.into_iter().enumerate() {
        let role_name = format!("ServiceTrustSettled{index}");
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                ("AssumeRolePolicyDocument", document(&statements)),
            ],
        )
        .await;
        let role_arn = member(case, &created, "Arn");
        let sentence = format!(
            "User: {user_arn} is not authorized to perform: {ASSUME} on resource: {role_arn}"
        );

        let mut answered: Vec<String> = Vec::new();
        for session_name in REPEATED_SESSION_NAMES {
            let attempt = format!("{case} / attempt {session_name}");
            let (status, body) = call(
                &router,
                LONG_TERM_KEY,
                "AssumeRole",
                &[
                    ("RoleArn", role_arn.clone()),
                    ("RoleSessionName", session_name.to_string()),
                ],
            )
            .await;
            assert_eq!(
                status, 403,
                "case {attempt:?}: a trust policy admitting only a service must refuse this \
                 caller, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {attempt:?}: expected the AccessDenied code, got {body}"
            );
            assert!(
                element(&body, "AccessKeyId").is_none(),
                "case {attempt:?}: a refused assume must mint nothing, got {body}"
            );
            let message = member(&attempt, &body, "Message");
            assert_eq!(
                message,
                denial_sentence_alone(&sentence, &message),
                "case {attempt:?}: expected the refusal to be the sentence {sentence:?} and \
                 nothing after it, got {message:?}"
            );
            answered.push(message);
        }
        assert!(
            answered.windows(2).all(|pair| pair[0] == pair[1]),
            "case {case:?}: every attempt must be refused with the same message, got {answered:?}"
        );

        // The POSITIVE CONTROL: the same document with the caller's own principal written in
        // beside the services it already names is served, so the refusals above are about the
        // document admitting no identity and not about the role or the repetition.
        let mut admitting = statements.clone();
        admitting.push(statement(&aws_principal(&user_arn), &[ASSUME]));
        iam_fixture(
            &router,
            ACCOUNT_KEY,
            case,
            "UpdateAssumeRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyDocument", document(&admitting)),
            ],
        )
        .await;
        let (status, body) = call(
            &router,
            LONG_TERM_KEY,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same document naming this caller must be served, got {status}: \
             {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
            "case {case:?}: the served assume must mint a credential, got {body}"
        );
    }
}
