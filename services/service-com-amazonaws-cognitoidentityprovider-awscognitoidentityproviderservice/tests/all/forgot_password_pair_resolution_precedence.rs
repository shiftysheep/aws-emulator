// SPDX-License-Identifier: CC0-1.0

//! WHEN the self-service password reset resolves the pair it acts on, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.ForgotPassword`).
//!
//! The rule under test: `ForgotPassword` models a required `Username` beside a required
//! `ClientId` and NO `UserPoolId`
//! (`smithy_query(query="operation",operation="ForgotPassword")`), so the app client is what
//! names the pool the user is looked up in — and for a client id the member's own shape admits,
//! that LOOKUP is what decides the request, ahead of every requirement that needs the resolved
//! app client (the client secret the request's `SecretHash` is verified against). A pair that
//! resolves to nothing is therefore answered by the resolution's own
//! `ResourceNotFoundException` — this endpoint's HTTP 400 with that class in the body's
//! `__type` and in `x-amzn-errortype` — carrying the one fixed sentence that quotes neither
//! half of the pair, never a report of the member's form that would both misclassify the
//! failure and echo a `@sensitive` member's value back
//! (`smithy_query(query="shape",shape="ClientIdType")`). A client id OUTSIDE that shape's
//! `^[\w+]+$` names no app client the lookup could be asked about and is refused for its form
//! first (`forgot_password_client_id_class.rs` holds that rule).
//!
//! The rows differ along what the rule generalises over:
//!
//! * the FORM of the client id that resolves to nothing — plain ids the modelled `^[\w+]+$`
//!   admits, one of digits and underscores alone, one carrying the `+` that class admits, one
//!   at the declared length maximum of 128, and a live app client's id with one more admitted
//!   character;
//! * WHAT ELSE the request carries, which is the half of the rule about precedence: nothing
//!   besides the pair, a `SecretHash` of the form `SecretHashType` declares, and
//!   `ClientMetadata` for the pool's triggers. None of them can be judged before the client
//!   is resolved, so none of them changes the answer.
//!
//! The contrast — the same `SecretHash` cases against a client that DOES resolve — is what
//! makes the rows above an ORDER rather than one blanket refusal: once the pair resolves, the
//! client's secret decides the request, and a request carrying the hash that secret produces
//! for a user holding a verified email is served the delivery it made.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The one sentence this operation words a pair it could not resolve with: it quotes neither
/// the username nor the client id, and says which half failed no more than the other.
const PAIR_NOT_FOUND: &str = "Username/client id combination not found.";

/// The class a lookup that resolved nothing is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The class a request this endpoint reads as malformed is refused with — the one these rows
/// must NOT be answered with, because a client id no app client matches is a lookup that
/// resolves nothing rather than a malformed request.
const MALFORMED: &str = "InvalidParameterException";

/// The class a request that resolved its app client and failed that client's own secret
/// requirement is refused with: "If your app client has a client secret and you don't provide
/// a SECRET_HASH parameter, this API returns NotAuthorizedException"
/// (`smithy_query(query="operation",operation="ForgotPassword")`).
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// The username every row asks a reset for, and the one user these pools hold.
const USERNAME: &str = "jane.doe";

/// That user's email address, which a served reset addresses its message to.
const EMAIL: &str = "jane@example.test";

/// A permanent password for that user, so it holds a password of its own and a self-service
/// reset has something to replace.
const PASSWORD: &str = "Passw0rd!2024";

/// A value of the form `SecretHashType` declares (`^[\w+=/]+$`) that no client secret of this
/// emulator produces, so a request carrying it presents a hash that verifies against nothing.
const UNVERIFIABLE_HASH: &str = "c2VjcmV0SGFzaA==";

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The `SecretHash` a request for `username` to the app client `client_id` carries when that
/// client's secret is `client_secret`: base64 of HMAC-SHA256, keyed with the secret, over the
/// username followed by the client id
/// (`smithy_query(query="doc",shape="ForgotPasswordRequest",member="SecretHash")`).
fn secret_hash(client_secret: &str, username: &str, client_id: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, client_secret.as_bytes());
    let tag = ring::hmac::sign(&key, format!("{username}{client_id}").as_bytes());
    aws_smithy_types::base64::encode(tag.as_ref())
}

/// What one row carries BESIDE the pair — the members whose judgement needs the app client
/// the request names, or needs nothing at all.
#[derive(Clone, Copy, Debug)]
enum Beside {
    /// Nothing: the pair is the whole request.
    Nothing,
    /// The `SecretHash` the addressed client's secret produces for this username and that
    /// client id — the proof a client holding a secret requires.
    OwnSecretHash,
    /// A `SecretHash` of the declared form that no secret produces.
    UnverifiableSecretHash,
    /// `ClientMetadata`, which is "input for any custom workflows that this action triggers"
    /// (`ForgotPasswordRequest.ClientMetadata`) and names no resource of its own.
    ClientMetadata,
}

impl Beside {
    /// How a case names this half of its request.
    fn case(self) -> &'static str {
        match self {
            Self::Nothing => "nothing besides the pair",
            Self::OwnSecretHash => "the SecretHash the addressed client's secret produces",
            Self::UnverifiableSecretHash => "a SecretHash no client secret produces",
            Self::ClientMetadata => "ClientMetadata for the pool's triggers",
        }
    }
}

/// A `ForgotPassword` body for `client_id`, carrying what `beside` names. `secret` is the
/// secret the hash of a [`Beside::OwnSecretHash`] row is keyed with.
fn request(client_id: &str, beside: Beside, secret: &str) -> Value {
    let mut body = Map::new();
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("Username".to_string(), json!(USERNAME));
    match beside {
        Beside::Nothing => {}
        Beside::OwnSecretHash => {
            body.insert(
                "SecretHash".to_string(),
                json!(secret_hash(secret, USERNAME, client_id)),
            );
        }
        Beside::UnverifiableSecretHash => {
            body.insert("SecretHash".to_string(), json!(UNVERIFIABLE_HASH));
        }
        Beside::ClientMetadata => {
            body.insert(
                "ClientMetadata".to_string(),
                json!({ "source": "pair-resolution-precedence" }),
            );
        }
    }
    Value::Object(body)
}

/// Every way this table has a client id resolve to nothing, each with how a case names it.
///
/// The forms span `ClientIdType`'s declared `^[\w+]+$` and its `@length` 1..128
/// (`smithy_query(query="shape",shape="ClientIdType")`), plus a near miss: the live client's
/// id with one more admitted character. A value OUTSIDE the declared expression is refused for
/// its form before any lookup, so none is here.
fn client_ids_that_resolve_to_nothing(live: &str) -> Vec<(String, String)> {
    vec![
        (
            "a plain id no create minted".to_string(),
            "1h57kf5cpq17m0eml12eukdi1o".to_string(),
        ),
        (
            "an id of digits and underscores alone".to_string(),
            "0_1_2_3".to_string(),
        ),
        (
            "an id at the declared maximum of 128".to_string(),
            format!("{}{}", "c".repeat(121), "1234567"),
        ),
        (
            "an id carrying the + the modelled class admits".to_string(),
            "neverminted+1234".to_string(),
        ),
        (
            "the live app client's id with one more admitted character".to_string(),
            format!("{live}1"),
        ),
    ]
}

/// Create a pool and return its minted `UserPoolId`.
async fn create_pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    ok(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id for {pool_name}"))
        .to_string()
}

/// Create an app client of `user_pool_id` that HOLDS a generated secret, and return its id
/// and that secret.
async fn create_client_with_secret(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_name: &str,
) -> (String, String) {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": client_name,
            "GenerateSecret": true,
        }),
    )
    .await;
    let client = &created["UserPoolClient"];
    (
        client["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
            .to_string(),
        client["ClientSecret"]
            .as_str()
            .unwrap_or_else(|| panic!("GenerateSecret must mint a secret, got {client}"))
            .to_string(),
    )
}

/// Store [`USERNAME`] in `user_pool_id` as a user that holds its own password and a VERIFIED
/// email, which is the state a self-service reset has a destination for.
async fn create_confirmed_user(router: &MultiServiceRouter, user_pool_id: &str) {
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [{ "Name": "email", "Value": EMAIL }],
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    ok(
        router,
        "AdminUpdateUserAttributes",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [{ "Name": "email_verified", "Value": "true" }],
        }),
    )
    .await;
}

/// RULE: a `Username`/`ClientId` pair this API cannot resolve is answered by the RESOLUTION —
/// `ResourceNotFoundException` and the one fixed sentence — whatever else the request carries
/// and whichever admitted form the client id takes, because nothing that depends on the app
/// client can be judged before the app client is found.
#[tokio::test]
async fn an_unresolvable_pair_is_answered_by_the_lookup_whatever_else_the_request_carries() {
    let router = router();
    let user_pool_id = create_pool(&router, "pair-resolution-precedence").await;
    let (live, secret) = create_client_with_secret(&router, &user_pool_id, "live-with-secret").await;
    create_confirmed_user(&router, &user_pool_id).await;

    for (form, client_id) in client_ids_that_resolve_to_nothing(&live) {
        for beside in [
            Beside::Nothing,
            Beside::OwnSecretHash,
            Beside::UnverifiableSecretHash,
            Beside::ClientMetadata,
        ] {
            let case = format!("{form}, carrying {}", beside.case());
            let answered = call(
                &router,
                "ForgotPassword",
                &request(&client_id, beside, &secret),
            )
            .await;
            assert_eq!(
                answered.status, REFUSED,
                "case {case:?}: expected HTTP {REFUSED}, got {} with {}",
                answered.status, answered.payload
            );
            let code = error_code(&answered.payload);
            assert_eq!(
                code, NOT_FOUND,
                "case {case:?}: expected the body to name {NOT_FOUND}, got {code} in {}",
                answered.payload
            );
            assert_ne!(
                code, MALFORMED,
                "case {case:?}: a client id no app client matches is a lookup that resolved \
                 nothing, not a malformed request, got {}",
                answered.payload
            );
            let expected_header = format!("{NOT_FOUND}:");
            assert_eq!(
                answered.errortype.as_deref(),
                Some(expected_header.as_str()),
                "case {case:?}: expected {ERRORTYPE} {expected_header:?}, got {:?}",
                answered.errortype
            );
            let reported = message(&answered.payload);
            assert_eq!(
                reported, PAIR_NOT_FOUND,
                "case {case:?}: expected {PAIR_NOT_FOUND:?}, got {reported:?}"
            );
            // The sentence discloses neither half of the pair — both members are
            // `@sensitive` — and reports no member position or expression, which is what a
            // refusal of the value's FORM would have said.
            assert!(
                !reported.contains(client_id.as_str()) && !reported.contains(USERNAME),
                "case {case:?}: the refusal must quote neither half of the pair, got \
                 {reported:?}"
            );
            assert!(
                !reported.contains("pattern")
                    && !reported.contains("constraint")
                    && !reported.contains("clientId"),
                "case {case:?}: the refusal must report no member form, got {reported:?}"
            );
        }
    }

    // The refusals changed nothing: the app client they named no stored client of is still
    // the one its create minted, read back through an implemented reader.
    let read_back = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &live }),
    )
    .await;
    assert_eq!(
        read_back["UserPoolClient"]["ClientName"],
        json!("live-with-secret"),
        "a refused reset must leave the stored app client as it was, got {read_back}"
    );
}

/// RULE (the boundary of the order above): a client id outside the class the MODEL declares for
/// the member names no app client this lookup could be asked about, so it is refused for its
/// FORM ahead of the lookup — whatever else the request carries — and the clause quotes the
/// class that refused it: the wider one this operation's validation layer advertises for a value
/// outside even that, and the modelled one for a value only the advertised class admits.
#[tokio::test]
async fn a_client_id_outside_the_declared_form_is_refused_ahead_of_the_lookup() {
    let router = router();
    let user_pool_id = create_pool(&router, "pair-resolution-form-first").await;
    let (live, secret) =
        create_client_with_secret(&router, &user_pool_id, "live-with-secret").await;
    create_confirmed_user(&router, &user_pool_id).await;

    // The full stop is a character no class of this member admits, at the positions and lengths
    // a caller sends one in; the live client's id with one appended is the near miss.
    for client_id in [
        "never.minted.client".to_string(),
        "0.1.2.3".to_string(),
        format!("{}.{}", "c".repeat(120), "1234567"),
        format!("{live}.1"),
    ] {
        for beside in [
            Beside::Nothing,
            Beside::UnverifiableSecretHash,
            Beside::ClientMetadata,
        ] {
            let case = format!("{client_id:?}, carrying {}", beside.case());
            let answered = call(
                &router,
                "ForgotPassword",
                &request(&client_id, beside, &secret),
            )
            .await;
            let expected = format!(
                "1 validation error detected: Value '{client_id}' at 'clientId' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: [\\w+-]+"
            );
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    message(&answered.payload)
                ),
                (REFUSED, MALFORMED, expected.as_str()),
                "case {case:?}: expected HTTP {REFUSED} {MALFORMED} {expected:?}, got {} with {}",
                answered.status,
                answered.payload
            );
        }
    }

    // And the hyphen, which the advertised class admits and the modelled class refuses, is
    // refused for its form too — with the clause quoting the modelled class, the one that
    // refused it (`forgot_password_client_id_class.rs` spans that half of the rule).
    let client_id = "never-minted-client";
    let answered = call(
        &router,
        "ForgotPassword",
        &request(client_id, Beside::Nothing, &secret),
    )
    .await;
    let expected = format!(
        "1 validation error detected: Value '{client_id}' at 'clientId' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: [\\w+]+"
    );
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            message(&answered.payload)
        ),
        (REFUSED, MALFORMED, expected.as_str()),
        "case \"a hyphen-bearing client id\": expected HTTP {REFUSED} {MALFORMED} {expected:?}, \
         got {} with {}",
        answered.status,
        answered.payload
    );
}

/// RULE (the other side of the same order): once the pair RESOLVES, the app client's own
/// secret requirement is what decides the request — so the `SecretHash` cases above are
/// answered on their merits here, and the one carrying the hash that client's secret produces
/// is served the delivery it made.
#[tokio::test]
async fn a_resolved_pair_is_then_decided_by_the_app_clients_own_secret() {
    let router = router();
    let user_pool_id = create_pool(&router, "pair-resolution-order").await;
    let (live, secret) = create_client_with_secret(&router, &user_pool_id, "live-with-secret").await;
    create_confirmed_user(&router, &user_pool_id).await;

    // Each row is one of the `Beside` cases above, asked of the client that DOES resolve:
    // the expected class and sentence, or `None` where the request is served.
    let rows: Vec<(Beside, Option<String>)> = vec![
        (
            Beside::Nothing,
            Some(format!(
                "Client {live} is configured with secret but SECRET_HASH was not received"
            )),
        ),
        (
            Beside::ClientMetadata,
            Some(format!(
                "Client {live} is configured with secret but SECRET_HASH was not received"
            )),
        ),
        (
            Beside::UnverifiableSecretHash,
            Some(format!("Unable to verify secret hash for client {live}")),
        ),
        (Beside::OwnSecretHash, None),
    ];

    for (beside, expected) in rows {
        let case = format!("the resolved client carrying {}", beside.case());
        let answered = call(&router, "ForgotPassword", &request(&live, beside, &secret)).await;
        match expected {
            Some(sentence) => {
                assert_eq!(
                    answered.status, REFUSED,
                    "case {case:?}: expected HTTP {REFUSED}, got {} with {}",
                    answered.status, answered.payload
                );
                let code = error_code(&answered.payload);
                assert_eq!(
                    code, NOT_AUTHORIZED,
                    "case {case:?}: expected the body to name {NOT_AUTHORIZED}, got {code} in {}",
                    answered.payload
                );
                let reported = message(&answered.payload);
                assert_eq!(
                    reported, sentence,
                    "case {case:?}: expected {sentence:?}, got {reported:?}"
                );
            }
            None => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: expected the reset to be served, got {} with {}",
                    answered.status, answered.payload
                );
                let delivery = &answered.payload["CodeDeliveryDetails"];
                assert_eq!(
                    delivery["AttributeName"],
                    json!("email"),
                    "case {case:?}: expected the delivery to report the attribute it \
                     addressed, got {delivery}"
                );
                assert_eq!(
                    delivery["DeliveryMedium"],
                    json!("EMAIL"),
                    "case {case:?}: expected the medium that attribute is reached over, got \
                     {delivery}"
                );
            }
        }
    }
}
