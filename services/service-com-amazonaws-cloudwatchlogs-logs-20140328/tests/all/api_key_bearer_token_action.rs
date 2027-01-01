// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the action that governs CALLING with a CloudWatch Logs API key:
//! `logs:CallWithBearerToken`.
//!
//! The rule under test: an ingestion presenting an API key is decided by two things — the
//! ingestion itself (`logs:PutLogEvents` on the log stream the request addressed) and WHETHER
//! THE KEY MAY BE USED, which `logs:CallWithBearerToken` governs ("Actions defined by Amazon
//! CloudWatch Logs", IAM Service Authorization Reference). A principal whose policies DENY that
//! action may not ingest with its key whatever they say about the ingestion, and is answered
//! what that decision said; a principal nothing STATES it about is admitted by the ingestion's
//! own grant, because the deny is what takes the call away rather than a grant being what
//! admits it.
//!
//! The rows span what the rule generalises over: how the deny is written (the action named
//! exactly, named by a prefix wildcard, every action of this service), against a key whose user
//! only holds the ingestion grant and a key whose user denies the ingestion too — and both
//! endpoints of this service that take an API key, since the rule is the credential's rather
//! than one endpoint's.
//!
//! Each case drives the endpoints the way a client does — an unsigned `POST` with an
//! `Authorization: Bearer` header — and reads what was ingested back through `GetLogEvents`, so
//! a record that was not stored cannot pass. The users, their policies and their API keys are
//! made with IAM's OWN operations over the same engine.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::{statement, Emulator};
use crate::http_ingestion_endpoints::{
    api_key, ingestible_group, stored, COLLECTOR_PATH, LOGS_API_KEY_SERVICE, STRUCTURED_JSON_PATH,
};

/// IAM's awsQuery API version.
const IAM_VERSION: &str = "2010-05-08";

/// The action that governs calling with the key. Stated here independently of the crate under
/// test.
const BEARER_TOKEN_ACTION: &str = "logs:CallWithBearerToken";

/// The log stream every case ingests into.
const STREAM: &str = "stream";

/// The body a fully accepted batch is answered with.
const ACCEPTED: &str = "{}";

/// POST one record to `path`, addressed to `group`/`stream` in the query string the
/// record-shaped forms take their destination from, presenting `secret` as a bearer credential.
async fn post(
    aws: &Emulator,
    path: &str,
    group: &str,
    secret: &str,
    event: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{path}?logGroup={group}&logStream={STREAM}"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {secret}"))
        .body(bytes::Bytes::from(
            json!({"event": event, "message": event}).to_string(),
        ))
        .expect("a well-formed ingestion request");
    let (status, answered) = aws.answered(request).await;
    (status, String::from_utf8_lossy(&answered).to_string())
}

/// Attach the policy `document` to `user` under `name`, through IAM's own operation.
async fn attach(aws: &Emulator, user: &str, name: &str, document: String) {
    aws.query(
        "iam",
        IAM_VERSION,
        "PutUserPolicy",
        &[
            ("UserName", user.to_string()),
            ("PolicyName", name.to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
}

/// RULE: a DENY on the bearer-token action refuses the ingestion the key carries, and the
/// refusal carries what that decision said in the member the credential layer answers in.
#[tokio::test]
async fn a_deny_on_the_bearer_token_action_refuses_the_key() {
    let aws = Emulator::new();

    // (case, how the deny names the action)
    let denials: Vec<(&str, &str)> = vec![
        ("the action named exactly", BEARER_TOKEN_ACTION),
        ("the action named by a prefix wildcard", "logs:CallWith*"),
        ("every action of this service", "logs:*"),
    ];

    for (index, (case, action)) in denials.iter().enumerate() {
        let group = format!("bearer-deny-{index}");
        let user = format!("bearer-deny-user-{index}");
        ingestible_group(&aws, &group, STREAM, None).await;
        let key = api_key(&aws, &user, LOGS_API_KEY_SERVICE).await;

        // Before the deny the key ingests: the user holds the ingestion grant and nothing
        // states the bearer-token action at all.
        let (status, answered) = post(&aws, COLLECTOR_PATH, &group, &key.secret, "admitted").await;
        assert_eq!(
            (status, answered.as_str()),
            (200, ACCEPTED),
            "case {case:?} before the deny: expected the batch to be accepted, got {status} with \
             {answered:?}"
        );

        attach(
            &aws,
            &user,
            "deny-bearer",
            statement("Deny", action, "*"),
        )
        .await;

        // After it, neither endpoint takes a record from that key, and the answer states the
        // decision rather than the authentication sentence.
        for path in [COLLECTOR_PATH, STRUCTURED_JSON_PATH] {
            let (status, answered) = post(&aws, path, &group, &key.secret, "refused").await;
            assert_eq!(
                status, 403,
                "case {case:?} at {path}: a denied key may not ingest, got {status} with \
                 {answered:?}"
            );
            let body: Value = serde_json::from_str(&answered).unwrap_or(Value::Null);
            let message = body
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                message.contains(BEARER_TOKEN_ACTION) && message.contains(&user),
                "case {case:?} at {path}: the refusal states the decision about {BEARER_TOKEN_ACTION} \
                 for {user}, got {answered:?}"
            );
            assert_eq!(
                body.get("Context"),
                Some(&Value::Null),
                "case {case:?} at {path}: the refusal carries the context member, got {answered:?}"
            );
        }

        // Exactly the one record admitted before the deny is in the stream.
        let read_back = stored(&aws, &group, STREAM).await;
        assert_eq!(
            read_back.len(),
            1,
            "case {case:?}: a refused request stores nothing, got {read_back:?}"
        );
    }
}

/// RULE: the deny is what takes the call away — a key whose user states NOTHING about the
/// bearer-token action ingests on its ingestion grant alone, and a sibling key of another user
/// is unaffected by the first user's deny.
#[tokio::test]
async fn a_key_nothing_denies_ingests_and_a_sibling_key_is_unaffected() {
    let aws = Emulator::new();
    let group = "bearer-siblings";
    ingestible_group(&aws, group, STREAM, None).await;

    let denied = api_key(&aws, "bearer-denied-user", LOGS_API_KEY_SERVICE).await;
    let allowed = api_key(&aws, "bearer-allowed-user", LOGS_API_KEY_SERVICE).await;
    attach(
        &aws,
        &denied.user,
        "deny-bearer",
        statement("Deny", BEARER_TOKEN_ACTION, "*"),
    )
    .await;
    // One user that ALLOWS the action explicitly beside the ingestion, to show a grant changes
    // nothing a principal nothing denies did not already have.
    let granting = api_key(&aws, "bearer-granting-user", LOGS_API_KEY_SERVICE).await;
    attach(
        &aws,
        &granting.user,
        "allow-bearer",
        statement("Allow", BEARER_TOKEN_ACTION, "*"),
    )
    .await;

    // (case, the key, the status its ingestion is answered with)
    let rows: Vec<(&str, &str, u16)> = vec![
        ("the user denying the action", denied.secret.as_str(), 403),
        ("the user stating nothing about it", allowed.secret.as_str(), 200),
        ("the user allowing it", granting.secret.as_str(), 200),
    ];
    for (case, secret, expected) in &rows {
        let (status, answered) = post(&aws, COLLECTOR_PATH, group, secret, case).await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected}, got {status} with {answered:?}"
        );
    }

    let read_back = stored(&aws, group, STREAM).await;
    assert_eq!(
        read_back.len(),
        2,
        "case the whole table: only the two admitted records are stored, got {read_back:?}"
    );
}
