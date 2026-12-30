// SPDX-License-Identifier: CC0-1.0

//! Which `ClientId` the self-service password reset reads as a request it cannot serve at
//! all, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.ForgotPassword`).
//!
//! RULE under test: `ForgotPassword` holds its `ClientId` to the class its own validation
//! layer advertises — the word characters and the plus sign `ClientIdType` declares
//! (`^[\w+]+$`, `smithy_query(query="operation",operation="ForgotPassword")`) with the HYPHEN
//! beside them — and applies it BEFORE any
//! client lookup: a value outside the class this operation's validation layer ADVERTISES (the
//! modelled characters with the HYPHEN beside them) is refused as an invalid parameter (HTTP
//! 400, `__type` `InvalidParameterException`, and the constraint report this endpoint words a
//! refused member with, quoting the submitted value and that advertised expression). A value
//! the advertised class admits — the hyphen included — is carried through to the lookup; this
//! operation models no `UserPoolId`, so the lookup resolves the `Username` and the `ClientId`
//! TOGETHER and answers a pair that resolves to nothing with one fixed sentence, whichever
//! half of the pair failed.
//!
//! The rows span what the rule generalises over — WHICH character takes a value outside the
//! advertised class (a full stop, a space, an equals sign, a slash and a percent sign), WHERE
//! and how often the hyphen that class alone admits sits in a value (one hyphen, several, and
//! the hyphen-and-underscore form a user pool id is issued in, which a caller sends when it
//! mistakes a pool for an app client), and the ways a value the class admits can resolve to
//! nothing: an app client nothing minted, a single word character, the plus sign the class
//! names, and a username the client's own pool holds no user for.
//!
//! The lookup's refusal is also held to disclosing NEITHER `@sensitive` half of the pair
//! (`smithy_query(query="shape",shape="ClientIdType,UsernameType")`), which is what separates
//! it from the constraint report a malformed request earns.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The class a request this endpoint reads as malformed is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The class a lookup of the username and the client id together that resolved nothing is
/// refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The class a username the resolved app client's pool holds no user for is refused with.
const USER_NOT_FOUND: &str = "UserNotFoundException";

/// The expression this operation's own validation layer ADVERTISES for the member: the class
/// `ClientIdType` declares (`[\w+]+`, written without the whole-value anchors the model writes
/// it with) with the hyphen beside it. A value outside this one is refused quoting it.
const ADVERTISED_PATTERN: &str = r"[\w+-]+";


/// The one sentence this operation words for a `Username`/`ClientId` pair that resolves to
/// nothing, written out here rather than read off the service so the WORDING is what the
/// rows are held to.
const PAIR_NOT_FOUND: &str = "Username/client id combination not found.";

/// The username every row asks the reset for.
const USERNAME: &str = "alice";

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The constraint report a refused `clientId` earns, as this endpoint words one, quoting
/// `expression`.
fn pattern_report(submitted: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at 'clientId' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {expression}"
    )
}

/// Call `ForgotPassword` with `client_id` for [`USERNAME`] and assert the refusal: the
/// `class`, its `x-amzn-errortype` header and `expected` as the message.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    body: &Value,
    class: &str,
    expected: &str,
) {
    let answered = call(router, "ForgotPassword", body).await;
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

/// RULE: a `ClientId` the advertised class admits is DECIDED by the app-client lookup, so the
/// refusal is the pair lookup's own — HTTP 400, `ResourceNotFoundException` in the body's
/// `__type` and in the `x-amzn-errortype` header, and the one fixed sentence — and it discloses
/// neither `@sensitive` half of the pair: the whole answer quotes no submitted client id and no
/// submitted username, which a constraint report of a malformed request would.
///
/// Rows differ along what the rule generalises over: the COUNT and POSITION of the hyphen that
/// takes a value outside the modelled class, the FORM of the value (an issued-looking client id,
/// a pool id a caller mistook for one, a word with a trailing hyphen) and the form of the
/// username asked about (a plain name, an email alias, a non-ASCII name).
#[tokio::test]
async fn a_hyphenated_client_id_is_answered_by_the_lookup_and_quotes_neither_half() {
    let router = router();

    // (case, the `ClientId` submitted, the `Username` asked about). Every value here is long
    // enough that finding it in an answer means it was echoed rather than spelled by prose.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "an issued-looking client id with one hyphen, for a plain username",
            "1h57kf5cpq17m0-EXAMPLE".to_string(),
            "alice",
        ),
        (
            "a client id of several hyphens, for an email alias",
            "not-a-client-id".to_string(),
            "alice@example.test",
        ),
        (
            "a pool id a caller mistook for an app client, for a non-ASCII username",
            "us-west-2_a1b2c3d4e".to_string(),
            "ユーザー-不在",
        ),
        (
            "a client id ending in a hyphen",
            "trailinghyphen-".to_string(),
            "alice",
        ),
        (
            "a hyphen at the member's declared maximum width",
            format!("-{}", "c".repeat(127)),
            "alice",
        ),
    ];

    for (case, client_id, username) in &rows {
        let body = json!({ "ClientId": client_id, "Username": username });
        assert_refused(&router, case, &body, NOT_FOUND, PAIR_NOT_FOUND).await;

        // Nothing of the pair reaches the caller: not through the body, and not through the
        // header an SDK resolves the exception type from.
        let answered = call(&router, "ForgotPassword", &body).await;
        let payload = answered.payload;
        let errortype = answered.errortype.unwrap_or_default();
        let disclosed = format!("{payload} {errortype}");
        for submitted in [client_id.as_str(), username] {
            assert!(
                !disclosed.contains(submitted),
                "case {case:?}: the answer must quote no {submitted:?}, got {disclosed:?}"
            );
        }
    }
}

/// RULE: a `ClientId` outside the ADVERTISED class is refused as an invalid parameter before
/// any lookup, with the constraint report quoting the value and the expression that refused
/// it — the wider class this operation advertises for a value outside even that.
#[tokio::test]
async fn a_client_id_outside_the_published_class_is_refused_for_its_form() {
    let router = router();

    // (case, the `ClientId` submitted, the expression the clause quotes) — every row carries a
    // character no class of this member admits.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a value carrying a full stop",
            "4fj2n8.p0xw6t3c".to_string(),
            ADVERTISED_PATTERN,
        ),
        (
            "a value carrying a space",
            "client id".to_string(),
            ADVERTISED_PATTERN,
        ),
        (
            "a value carrying an equals sign",
            "client=id".to_string(),
            ADVERTISED_PATTERN,
        ),
        (
            "a value carrying a slash",
            "client/id".to_string(),
            ADVERTISED_PATTERN,
        ),
        (
            "a value carrying a percent sign at the member's declared maximum width",
            format!("%{}", "c".repeat(127)),
            ADVERTISED_PATTERN,
        ),
    ];

    for (case, client_id, expression) in &rows {
        assert_refused(
            &router,
            case,
            &json!({ "ClientId": client_id, "Username": USERNAME }),
            INVALID_PARAMETER,
            &pattern_report(client_id, expression),
        )
        .await;
    }
}

/// RULE: a `ClientId` the ADVERTISED class admits — one carrying the hyphen only that class
/// names — is carried through to the lookup, which answers the pair it could not resolve with
/// one fixed sentence, exactly as it answers a value the modelled class admits too.
#[tokio::test]
async fn a_client_id_the_advertised_class_admits_reaches_the_lookup() {
    let router = router();

    // (case, the `ClientId` submitted) — the hyphen the advertised class alone admits, at
    // several counts and positions.
    let rows: Vec<(&str, String)> = vec![
        (
            "a well-formed client id with one hyphen in it",
            "1h57kf5cpq17m0-EXAMPLE".to_string(),
        ),
        ("a hyphenated name", "not-a-client-id".to_string()),
        (
            "a user pool id, as a caller that mistook a pool for an app client sends",
            "us-west-2_a1b2c3d4e".to_string(),
        ),
        ("a value that is one hyphen", "-".to_string()),
        (
            "a leading hyphen at the member's declared maximum width",
            format!("-{}", "c".repeat(127)),
        ),
    ];

    for (case, client_id) in &rows {
        assert_refused(
            &router,
            case,
            &json!({ "ClientId": client_id, "Username": USERNAME }),
            NOT_FOUND,
            PAIR_NOT_FOUND,
        )
        .await;
    }
}

/// The rule's other side: a `ClientId` BOTH classes admit is carried through to the lookup,
/// which answers the pair it could not resolve with one fixed sentence — so the form refusals
/// above are decisions about the VALUE's characters and not a blanket refusal of the route.
#[tokio::test]
async fn a_client_id_the_published_class_admits_reaches_the_lookup() {
    let router = router();

    // Admitted by the modelled `[\w+]+`: word characters and the plus sign. None names an app
    // client, so each fails the pair lookup.
    for (case, client_id) in [
        ("an app client nothing minted", "1h57kf5cpq17m0eml12EXAMPLE"),
        (
            "the same value carrying the plus sign the class admits",
            "1h57kf5cpq17m0+EXAMPLE",
        ),
        ("a single word character", "c"),
        ("a value of underscores and digits", "pool_1849d1553"),
    ] {
        assert_refused(
            &router,
            case,
            &json!({ "ClientId": client_id, "Username": USERNAME }),
            NOT_FOUND,
            PAIR_NOT_FOUND,
        )
        .await;
    }

    // And with an app client this account really holds, the pair fails on its other half:
    // the pool that client belongs to holds no user under the username asked for, which is
    // the same fixed sentence under the user's own class — so nothing about the client id's
    // form is what decided either answer.
    let created = ok(&router, "CreateUserPool", &json!({ "PoolName": "reset-pool" })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientName": "reset-client" }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string();
    assert_refused(
        &router,
        "a live app client whose pool holds no such user",
        &json!({ "ClientId": &client_id, "Username": USERNAME }),
        USER_NOT_FOUND,
        PAIR_NOT_FOUND,
    )
    .await;
}
