// SPDX-License-Identifier: CC0-1.0

//! The self-service password reset asked with an identifier this account really HOLDS, sent
//! where another one belongs, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.ForgotPassword`).
//!
//! RULE under test: the reset holds its `ClientId` to the class its validation layer publishes
//! — the word characters and plus sign `ClientIdType` declares (`^[\w+]+$`,
//! `smithy_query(query="shape",shape="ClientIdType")`) with the hyphen beside them — and WHICH
//! resource a value names decides nothing: the id of a user pool this account holds
//! (`UserPoolIdType` is `^[\w-]+_[0-9a-zA-Z]+$`, so every id Amazon Cognito issues carries a
//! hyphen) is admitted by that class and carried through to the lookup of the username and the
//! client id together, which resolves no app client under it and answers the one fixed sentence
//! — exactly as a hyphen-bearing value nothing minted is answered — while the id of an app
//! client this account holds reaches the same lookup and fails on its OTHER half, the user.
//! Either way the pool the caller named is left as its create made it.
//!
//! The values here are the ones the emulator's own creates MINTED rather than literals, which
//! is the half a table of written-out values cannot read: the pool a caller reaches for when it
//! has no app client to hand is the pool it just created, and the client id it should have sent
//! is the one that pool answers with. `forgot_password_client_id_class.rs` spans the class of
//! written-out values on both sides of the same rule.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The class a lookup of the username and the client id together that resolved NO APP CLIENT is
/// refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The class a username the resolved app client's pool holds no user for is refused with.
const USER_NOT_FOUND: &str = "UserNotFoundException";

/// The one sentence this operation words for a `Username`/`ClientId` pair that resolves to
/// nothing, written out here rather than read off the service so the WORDING is what the rows
/// are held to.
const PAIR_NOT_FOUND: &str = "Username/client id combination not found.";

/// The username every row asks the reset for, which no pool below holds.
const USERNAME: &str = "alice";

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Call `ForgotPassword` with `client_id` for [`USERNAME`] and assert the refusal: the `class`,
/// its `x-amzn-errortype` header and `expected` as the message.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    client_id: &str,
    class: &str,
    expected: &str,
) {
    let body = json!({ "ClientId": client_id, "Username": USERNAME });
    let answered = call(router, "ForgotPassword", &body).await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            message(&answered.payload)
        ),
        (REFUSED, class, expected),
        "case {case:?}: expected HTTP {REFUSED} {class} {expected:?}, got {} with {}",
        answered.status,
        answered.payload
    );
    let expected_header = format!("{class}:");
    assert_eq!(
        answered.errortype.as_deref(),
        Some(expected_header.as_str()),
        "case {case:?}: expected {ERRORTYPE} {expected_header:?}, got {:?}",
        answered.errortype
    );
}

/// RULE: a `ClientId` that is the id of a pool this account HOLDS is carried through to the pair
/// lookup — the published class admits the hyphen every issued pool id carries — which resolves
/// no app client under it and answers the one fixed sentence, naming neither half of the pair,
/// and the pool it named is left as its create made it. The app client of that same pool reaches
/// the same lookup and fails on its other half, the user.
#[tokio::test]
async fn the_pool_a_caller_holds_reaches_the_lookup_like_its_client_does() {
    let router = router();

    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "pool-id-as-client-id" }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();

    // The id this account's own create minted, sent where an app client id belongs: the pool id
    // carries the hyphen `UserPoolIdType` admits and `ClientIdType` does not, which the class
    // this operation publishes admits all the same — so the value reaches the lookup, where no
    // app client answers to it.
    assert_refused(
        &router,
        "the pool this account holds, sent as the app client",
        &user_pool_id,
        NOT_FOUND,
        PAIR_NOT_FOUND,
    )
    .await;

    // A second pool of the same account, to show the answer is about the FORM every issued pool
    // id carries rather than about the one value above.
    let another = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "another-pool-id-as-client-id" }),
    )
    .await;
    let another_pool_id = another["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {another}"))
        .to_string();
    assert_ne!(
        another_pool_id, user_pool_id,
        "each create mints its own pool id, got {another_pool_id:?} twice"
    );
    assert_refused(
        &router,
        "another pool of the same account",
        &another_pool_id,
        NOT_FOUND,
        PAIR_NOT_FOUND,
    )
    .await;

    // The value the caller should have sent: the app client that pool answers with, which the
    // same lookup resolves — so the pair fails on its other half instead, the user that pool
    // holds none of.
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientName": "reset-client" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {client}"))
        .to_string();
    assert_refused(
        &router,
        "the app client that pool holds",
        &client_id,
        USER_NOT_FOUND,
        PAIR_NOT_FOUND,
    )
    .await;

    // The refused calls started no recovery and wrote nothing: both pools stand as their creates
    // made them.
    for (case, pool_id, name) in [
        ("the pool the rows named", &user_pool_id, "pool-id-as-client-id"),
        (
            "the second pool",
            &another_pool_id,
            "another-pool-id-as-client-id",
        ),
    ] {
        let read = ok(
            &router,
            "DescribeUserPool",
            &json!({ "UserPoolId": pool_id }),
        )
        .await;
        assert_eq!(
            read["UserPool"]["Name"],
            json!(name),
            "case {case:?}: a refused reset must leave the stored pool as it was, got {read}"
        );
    }
}
