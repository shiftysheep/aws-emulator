// SPDX-License-Identifier: CC0-1.0

//! The SESSION this service makes a request's downstream calls as, as a refusal of one names
//! it.
//!
//! The rule every case here holds the service to: **a resource operation named a `RoleArn` is
//! carried out under that role, and a role is never acted as directly — the service ASSUMES it
//! and makes the type's handler calls as a session of it, opened per REQUEST. So the identity
//! an authorization refusal of such a call is about is
//! `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>` where the session
//! name belongs to the request the call was made for: two requests naming the same role are
//! refused as two different sessions of it, and no session name is shared by every request of
//! every caller.**
//!
//! A caller that asserts on, logs or correlates the assumed-role identity in a denial has
//! nothing to correlate by when the session segment is a constant, and anything validating the
//! shape of a session name rejects a value outside what a session may be named.
//!
//! The rows differ along what the rule generalises over: which operation carried the call (a
//! listing, which relays the refusal inline, and a create, which reports it on the request's own
//! terminal event), how many requests were made under the one role, and whether two roles are
//! involved at all. The control is the REST of the sentence — the action, the resource and the
//! rule that withheld the grant — which is identical across those requests, so what varies is
//! the session and nothing else.

use serde_json::json;

use service_common::iam_role::assumed_role_session_arn;

use super::emulator::{message, text, Emulator, STATUS_FAILED};
use super::role_arn_permissions::{bare_role, create_request, terminal_event};

/// The type whose resources live in the CloudWatch Logs service's own store, whose list handler
/// relays that service's own refusal of a call the role may not make.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The type whose resources live in the Amazon SQS service's own store, whose CREATE handler
/// relays it — so the rule can be held over a request that WRITES as well as one that reads.
const QUEUE: &str = "AWS::SQS::Queue";

/// The operation a create request reports, as this service's own `Operation` enum names it.
const CREATE_OPERATION: &str = "CreateResource";

/// The fewest and the most characters a session may be named with, and the characters a name
/// may be built from: the domain AWS Security Token Service publishes for the name a role is
/// assumed under (`smithy_query(query="shape",shape="roleSessionNameType")` of the STS model —
/// `@length` 2..64, `@pattern ^[\w+=,.@-]*$`).
const SESSION_NAME_LENGTH: (usize, usize) = (2, 64);

/// Whether `character` is one the session-name domain admits.
fn is_session_name_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '+' | '=' | ',' | '.' | '@' | '-')
}

/// The session segment of the assumed-role identity `stated` is about, for a call made under
/// `role_arn` — held to the domain a session may be named in on the way out.
///
/// Published to this crate's other suites so no two of them spell the identity differently: a
/// suite comparing the whole relayed sentence builds it with the session the message it is
/// reading named ([`assumed_role_session_arn`]), because the name is the REQUEST's and no
/// expectation can know it in advance.
pub(crate) fn session_name_in(case: &str, stated: &str, role_arn: &str) -> String {
    let prefix = assumed_role_session_arn(role_arn, "");
    let at = stated.find(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected the assumed-role identity {prefix:?}, got {stated:?}")
    });
    let session: String = stated[at + prefix.len()..]
        .chars()
        .take_while(|character| is_session_name_char(*character))
        .collect();
    let characters = session.chars().count();
    assert!(
        characters >= SESSION_NAME_LENGTH.0 && characters <= SESSION_NAME_LENGTH.1,
        "case {case:?}: expected a session name of {}..{} characters, got {session:?} in \
         {stated:?}",
        SESSION_NAME_LENGTH.0,
        SESSION_NAME_LENGTH.1
    );
    session
}

/// The relayed sentence a listing made under `role_arn` is refused with, and the session it
/// names.
async fn refused_listing(emulator: &Emulator, case: &str, role_arn: &str) -> (String, String) {
    let (status, body) = emulator
        .cc(
            "ListResources",
            json!({ "TypeName": LOG_GROUP, "RoleArn": role_arn }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
    );
    let stated = message(&body);
    let session = session_name_in(case, &stated, role_arn);
    (stated, session)
}

/// The relayed sentence a CREATE made under `role_arn` fails with, and the session it names.
///
/// The type is the Amazon SQS queue, whose handler relays the owning service's own refusal of
/// the call on the create path — so the identity that refusal is about reaches the request's
/// terminal event (`withheld_call_classification` holds which path relays what).
async fn refused_create(
    emulator: &Emulator,
    case: &str,
    queue: &str,
    role_arn: &str,
) -> (String, String) {
    let event = terminal_event(
        emulator,
        case,
        CREATE_OPERATION,
        create_request(QUEUE, &json!({ "QueueName": queue }), Some(role_arn)),
    )
    .await;
    assert_eq!(
        text(&event, "OperationStatus"),
        STATUS_FAILED,
        "case {case:?}: a call the role may not make must fail the request, got {event:?}"
    );
    let stated = text(&event, "StatusMessage");
    let session = session_name_in(case, &stated, role_arn);
    (stated, session)
}

/// What the refusal says APART from the per-call values: the sentence up to the client's own
/// rendering of the relayed call — which carries that call's request id and the handler
/// invocation's token, both of them one call's — with the session segment masked, so two
/// refusals can be compared on everything the rule holds fixed.
fn without_the_session(stated: &str, session: &str) -> String {
    stated
        .split_once(" (Service: ")
        .map_or(stated, |(sentence, _rendering)| sentence)
        .replace(session, "<session>")
}

#[tokio::test]
async fn every_request_names_a_session_of_its_own() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    // One role, carrying no policy at all, so every call of every row below is withheld by
    // IAM's default deny and the sentences differ in nothing but the session.
    let role = bare_role(&emulator, "assumed-session-role").await;

    let mut seen: Vec<String> = Vec::new();
    let mut sentences: Vec<(String, String)> = Vec::new();
    // (case, the refusal and the session it named)
    let mut rows: Vec<(String, (String, String))> = Vec::new();
    for attempt in 0..3_u8 {
        let case = format!("listing {attempt} under the one role");
        let answered = refused_listing(&emulator, &case, &role).await;
        rows.push((case, answered));
    }

    for (case, (stated, session)) in rows {
        assert!(
            !seen.contains(&session),
            "case {case:?}: expected each request its own session, got {session:?} twice in \
             {stated:?}"
        );
        seen.push(session.clone());
        sentences.push((case, without_the_session(&stated, &session)));
    }

    // The control: with the session masked, every listing reads identically — so the session is
    // the only part of the identity that varies, and the action, the resource and the rule that
    // withheld the grant are as they were.
    let listings: Vec<&(String, String)> = sentences.iter().collect();
    for (case, masked) in &listings {
        assert_eq!(
            masked, &listings[0].1,
            "case {case:?}: expected the refusal to differ in the session alone, got {masked:?} \
             against {:?}",
            listings[0].1
        );
    }
}

#[tokio::test]
async fn a_request_that_writes_names_a_session_of_its_own_too() {
    // The same rule on the path that PROVISIONS a resource, where the refusal is reported on the
    // request's own terminal event rather than inline: the session is the REQUEST's there as
    // well, so two creates under one role are two sessions of it.
    let emulator = Emulator::with_sqs_and_iam();
    let role = bare_role(&emulator, "assumed-session-write-role").await;

    let mut seen: Vec<String> = Vec::new();
    let mut masked: Vec<(String, String)> = Vec::new();
    for attempt in 0..2_u8 {
        let case = format!("create {attempt} under the one role");
        // The SAME queue name both times: the first create wrote nothing, so the second is the
        // same call on the same resource and the two refusals can differ in the session alone.
        let (stated, session) =
            refused_create(&emulator, &case, "assumed-session-queue", &role).await;
        assert!(
            !seen.contains(&session),
            "case {case:?}: expected each request its own session, got {session:?} twice in \
             {stated:?}"
        );
        seen.push(session.clone());
        masked.push((case, without_the_session(&stated, &session)));
    }

    // The control: apart from the session, the two refusals state the same denial of the same
    // call.
    for (case, sentence) in &masked {
        assert!(
            sentence.contains("<session>") && sentence.contains("is not authorized to perform"),
            "case {case:?}: expected the denial of the call under the request's own session, got \
             {sentence:?}"
        );
        assert_eq!(
            sentence, &masked[0].1,
            "case {case:?}: expected the refusal to differ in the session alone, got \
             {sentence:?} against {:?}",
            masked[0].1
        );
    }
}

#[tokio::test]
async fn the_session_is_a_session_of_the_role_the_request_named() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    // TWO roles: each refusal names a session of the role ITS request carried, so the identity
    // follows the request rather than the service.
    let first = bare_role(&emulator, "assumed-session-first").await;
    let second = bare_role(&emulator, "assumed-session-second").await;

    let (stated, session) = refused_listing(&emulator, "the first role", &first).await;
    let identity = assumed_role_session_arn(&first, &session);
    assert!(
        stated.contains(&identity),
        "case \"the first role\": expected the identity {identity:?}, got {stated:?}"
    );
    assert!(
        !stated.contains(&second),
        "case \"the first role\": expected no other role in the refusal, got {stated:?}"
    );

    let (other_stated, other_session) = refused_listing(&emulator, "the second role", &second).await;
    let other_identity = assumed_role_session_arn(&second, &other_session);
    assert!(
        other_stated.contains(&other_identity),
        "case \"the second role\": expected the identity {other_identity:?}, got {other_stated:?}"
    );
    assert_ne!(
        session, other_session,
        "case \"the second role\": expected a session of its own, got {other_session:?} twice"
    );

    // And nothing of the emulator's own credentials or of the policy evaluation travels out
    // beside it: what the refusal names is the session, the action and the resource.
    for (case, sentence) in [
        ("the first role", &stated),
        ("the second role", &other_stated),
    ] {
        assert!(
            !sentence.contains("AKID") && !sentence.contains("Deny"),
            "case {case:?}: expected nothing of the credentials or the evaluation, got \
             {sentence:?}"
        );
    }
}

/// The relayed sentence a listing is refused with still carries the session when the whole
/// expectation is built around it — the reading the suites that compare the WHOLE sentence use.
#[tokio::test]
async fn the_whole_sentence_is_the_owning_services_own_around_that_session() {
    let emulator = Emulator::with_cloudwatch_logs_and_iam();
    let role = bare_role(&emulator, "assumed-session-sentence-role").await;
    let case = "a role carrying no policy at all";
    let (stated, session) = refused_listing(&emulator, case, &role).await;
    let expected = ::service_common::iam_authorization::not_authorized_by_identity_policy(
        &assumed_role_session_arn(&role, &session),
        &::service_common::iam_authorization::reported_action("logs:DescribeLogGroups"),
        &format!(
            "arn:aws:logs:{}:{}:log-group::log-stream:",
            super::emulator::SIGNING_REGION,
            ::engine::emulator_account_id()
        ),
        &::service_common::iam_authorization::no_identity_policy_allows(
            &::service_common::iam_authorization::reported_action("logs:DescribeLogGroups"),
        ),
    );
    assert!(
        stated.contains(&expected),
        "case {case:?}: expected the owning service's own sentence {expected:?}, got {stated:?}"
    );
}

