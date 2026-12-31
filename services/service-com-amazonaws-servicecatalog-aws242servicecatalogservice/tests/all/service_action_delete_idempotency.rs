// SPDX-License-Identifier: CC0-1.0

//! What a REPEATED `DeleteServiceAction` answers, and how a delete of an action nothing
//! holds is worded.
//!
//! RULE: a delete that carries an idempotency token is replay-safe — "if multiple requests
//! from the same Amazon Web Services account use the same idempotency token, the same
//! response is returned for each repeated request" — so re-sending the delete of an action
//! under the token the delete was performed with answers that delete's own response, the
//! empty success, rather than reporting the action it removed as missing. A delete that
//! addresses an action no delete of it was performed under that token for is refused with
//! the modelled not-found, whose sentence is `"Action <Id> not found."`.
//!
//! Rows vary what the rules generalise over: the shape of the token (the modelled
//! `IdempotencyToken` pattern `^[a-zA-Z0-9][a-zA-Z0-9_-]*$` and its 1..128 length), how
//! many times the delete is re-sent, and — for the refusal — whether the id was never
//! minted at all, was minted and deleted under another token, or is addressed under a
//! token that deleted a DIFFERENT action.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, error_code, message};

/// Create one self-service action and answer the id the service minted.
async fn seed_action(router: &MultiServiceRouter, name: &str, token: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": "AWS-RestartEC2Instance", "Version": "1"},
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed CreateServiceAction({name:?}): expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateServiceAction({name:?}): no Id in {created}"))
        .to_string()
}

/// Send one `DeleteServiceAction`, naming `token` when the row carries one.
async fn delete_action(
    router: &MultiServiceRouter,
    id: &str,
    token: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({"Id": id});
    if let Some(token) = token {
        request["IdempotencyToken"] = Value::String(token.to_string());
    }
    call(router, "DeleteServiceAction", &request).await
}

/// Whether the action `id` is still stored, as the read of one reports it.
async fn action_is_stored(router: &MultiServiceRouter, id: &str) -> bool {
    let (status, _) = call(router, "DescribeServiceAction", &json!({"Id": id})).await;
    status == 200
}

/// One row of the replay table: the token the delete is performed with and how many times
/// the delete is re-sent under it.
struct ReplayCase {
    case: &'static str,
    /// The `IdempotencyToken` the delete carries, within the modelled 1..128 length and
    /// the `^[a-zA-Z0-9][a-zA-Z0-9_-]*$` pattern.
    token: &'static str,
    /// How many times the SAME delete is re-sent after the first one.
    repeats: usize,
}

/// A delete performed under an idempotency token answers the same empty success every
/// time it is re-sent under that token, and leaves the action deleted.
#[tokio::test]
async fn a_repeated_delete_under_one_token_replays_the_delete_it_performed() {
    let cases = [
        ReplayCase {
            case: "a one-character token, re-sent once",
            token: "t",
            repeats: 1,
        },
        ReplayCase {
            case: "a token carrying the punctuation the pattern admits, re-sent twice",
            token: "delete_service-action_0",
            repeats: 2,
        },
        ReplayCase {
            case: "a token at the modelled maximum length, re-sent three times",
            // 128 characters: the upper bound of `IdempotencyToken`'s @length.
            token: "d0123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456",
            repeats: 3,
        },
    ];

    for case in cases {
        let router = emulator();
        let action_id = seed_action(&router, "replayed-delete", "create-replayed-delete").await;

        let (status, deleted) = delete_action(&router, &action_id, Some(case.token)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the delete to be served, got {status} with {deleted}",
            case.case
        );
        assert_eq!(
            deleted,
            json!({}),
            "case {:?}: expected the modelled empty output, got {deleted}",
            case.case
        );
        assert!(
            !action_is_stored(&router, &action_id).await,
            "case {:?}: expected the delete to have removed {action_id}",
            case.case
        );

        for repeat in 1..=case.repeats {
            let (status, replayed) = delete_action(&router, &action_id, Some(case.token)).await;
            assert_eq!(
                (status, &replayed),
                (200, &json!({})),
                "case {:?}: expected re-send {repeat} to replay the delete's empty success, got \
                 {status} with {replayed}",
                case.case
            );
        }
        // The replay reports the delete that happened; it does not bring the action back.
        assert!(
            !action_is_stored(&router, &action_id).await,
            "case {:?}: expected {action_id} to stay deleted across the re-sends",
            case.case
        );
    }
}

/// WHICH action a token replays the delete of, and how a delete it replays nothing for is
/// refused.
///
/// The token replays the delete of the action that delete removed and of no other, and
/// every other delete of an id nothing holds — including one carrying no token at all — is
/// refused with the modelled not-found naming that id.
#[tokio::test]
async fn a_delete_nothing_was_performed_for_is_refused_about_the_id_it_names() {
    let router = emulator();
    let first = seed_action(&router, "deleted-under-its-token", "create-first").await;
    let second = seed_action(&router, "deleted-under-another-token", "create-second").await;

    let (status, body) = delete_action(&router, &first, Some("token-for-first")).await;
    assert_eq!(
        (status, &body),
        (200, &json!({})),
        "case \"the first delete\": expected the delete to be served, got {status} with {body}"
    );
    let (status, body) = delete_action(&router, &second, Some("token-for-second")).await;
    assert_eq!(
        (status, &body),
        (200, &json!({})),
        "case \"the second delete\": expected the delete to be served, got {status} with {body}"
    );

    // Rows differ along WHY the delete replays nothing: the id was never minted, the id
    // was deleted but this token performed no delete of it, the token performed the delete
    // of ANOTHER action, and the request carries no token at all.
    let cases: [(&str, &str, Option<&str>); 5] = [
        (
            "an id nothing ever minted, under a fresh token",
            "act-000000000000",
            Some("token-for-nothing"),
        ),
        (
            "an id nothing ever minted, under the token of a delete that happened",
            "act-000000000001",
            Some("token-for-first"),
        ),
        (
            "a deleted action under a token no delete of it carried",
            first.as_str(),
            Some("token-never-spent"),
        ),
        (
            "a deleted action under the token that deleted another action",
            first.as_str(),
            Some("token-for-second"),
        ),
        ("a deleted action under no token at all", second.as_str(), None),
    ];

    for (case, id, token) in cases {
        let (status, refused) = delete_action(&router, id, token).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the delete to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Action {id} not found."),
            "case {case:?}: expected the refusal to name the id it addressed, got {refused}"
        );
    }
}
