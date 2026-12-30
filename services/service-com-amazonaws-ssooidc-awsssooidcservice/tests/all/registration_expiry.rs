// SPDX-License-Identifier: CC0-1.0

//! What a registration past its advertised expiry resolves to, end to end over the wire.
//!
//! `clientSecretExpiresAt` states the instant "at which the clientId and clientSecret will
//! become invalid", so from that instant on NOTHING of the registration resolves: neither
//! the pair an operation authenticates (`CreateToken`, `StartDeviceAuthorization`) nor the
//! `clientId` the IAM-authenticated token endpoint resolves on its own
//! (`CreateTokenWithIAM`, whose request models no `clientSecret`). The table below varies
//! where that instant falls relative to the call and which operation resolves the
//! registration; the second case pins that the answer is the clock's and not some
//! unrelated caller's.

use serde_json::{json, Value};
use std::time::SystemTime;

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{
    epoch_seconds, CLIENT_SECRET_LIFETIME, DESCRIPTION_INVALID_CLIENT_SECRET,
    DESCRIPTION_INVALID_GRANT, DESCRIPTION_INVALID_REFRESH_TOKEN, GRANT_TYPE_REFRESH_TOKEN,
    GRANT_TYPE_TOKEN_EXCHANGE,
};

use crate::device_authorization_flow::{
    assert_failure, device_flow_token, start_url, text, Emulator, REGION,
};

/// The route `CreateTokenWithIAM` is bound to: the `/token` path with the `aws_iam=t`
/// query literal the model's `@http` URI carries.
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";

/// One row of the expiry table: the case, where the registration's advertised expiry falls
/// relative to the call (in seconds, negative for one already passed), and whether the
/// registration still resolves then.
struct Row {
    case: &'static str,
    expires_in: i64,
    resolves: bool,
}

/// What the rule generalises over: where `clientSecretExpiresAt` falls relative to the
/// call — comfortably ahead of it (including the full advertised registration lifetime),
/// exactly on it, and past it by a second as much as by a quarter of a year.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an expiry a whole registration lifetime ahead",
            expires_in: i64::try_from(CLIENT_SECRET_LIFETIME.as_secs())
                .expect("the advertised lifetime fits in an i64"),
            resolves: true,
        },
        Row {
            case: "an expiry an hour ahead",
            expires_in: 3_600,
            resolves: true,
        },
        Row {
            case: "an expiry exactly at the call",
            expires_in: 0,
            resolves: false,
        },
        Row {
            case: "an expiry one second past",
            expires_in: -1,
            resolves: false,
        },
        Row {
            case: "an expiry ninety days past",
            expires_in: -90 * 86_400,
            resolves: false,
        },
    ]
}

/// A registration aged so that its advertised expiry falls `expires_in` seconds from now,
/// with the two independent refresh grants and the secret the cases below present.
///
/// The wall clock cannot be moved, so the persisted expiry is — the way every other case
/// in this crate ages a record.
struct Aged {
    client_id: String,
    client_secret: String,
    /// The refresh grant the IAM-authenticated endpoint is asked to rotate.
    iam_refresh_token: String,
    /// A second, independent grant, so the secret-authenticated endpoint is asked to
    /// rotate a grant the first case has not already spent.
    secret_refresh_token: String,
}

async fn aged_registration(emulator: &Emulator, name: &str, expires_in: i64) -> Aged {
    let (client_id, client_secret) = emulator
        .registered_client(json!({"clientName": name}))
        .await;
    let first = device_flow_token(emulator, &client_id, &client_secret).await;
    let second = device_flow_token(emulator, &client_id, &client_secret).await;
    {
        let state = emulator.state();
        let mut store = state.lock();
        let client = store
            .clients
            .get_mut(&client_id)
            .expect("the registration just minted is on record");
        client.client_secret_expires_at = epoch_seconds(SystemTime::now()) + expires_in;
    }
    Aged {
        client_id,
        client_secret,
        iam_refresh_token: text(&first, "refreshToken"),
        secret_refresh_token: text(&second, "refreshToken"),
    }
}

/// Call `CreateTokenWithIAM` in [`REGION`].
async fn create_token_with_iam(emulator: &Emulator, body: &Value) -> (u16, Value) {
    emulator.post(IAM_TOKEN_PATH, REGION, body).await
}

/// Assert the `error_description` of a refusal, so a case pins the sentence and not only
/// the shape.
fn assert_description(case: &str, body: &Value, expected: &str) {
    assert_eq!(
        body["error_description"].as_str(),
        Some(expected),
        "case {case:?}: expected the description {expected:?}, got {body}"
    );
}

/// RULE: a registration resolves only while the instant its `clientSecretExpiresAt`
/// advertised is still ahead — at that instant and after it its `clientId` and its
/// `clientSecret` are both invalid — so every operation that resolves a registration
/// refuses from then on, whichever member of the pair the request presents.
#[tokio::test]
async fn no_operation_resolves_a_registration_past_its_advertised_expiry() {
    let emulator = Emulator::new();
    // The subject of a token exchange is "an access token issued by IAM Identity Center to
    // a different client", so it comes from a registration of its own that stays live.
    let (subject_id, subject_secret) = emulator
        .registered_client(json!({"clientName": "subject-app"}))
        .await;

    for row in rows() {
        let aged = aged_registration(&emulator, "aged-app", row.expires_in).await;
        let subject_token = text(
            &device_flow_token(&emulator, &subject_id, &subject_secret).await,
            "accessToken",
        );

        // `CreateTokenWithIAM`, refresh-token grant: the `clientId` alone, no secret.
        let case = format!("{}: the IAM endpoint rotating a refresh grant", row.case);
        let (status, response) = create_token_with_iam(
            &emulator,
            &json!({
                "clientId": aged.client_id,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": aged.iam_refresh_token,
            }),
        )
        .await;
        if row.resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {response}"
            );
            // The rotation a live registration gets is backed by state: the token it
            // answered is persisted, and the grant it spent is not.
            let minted = text(&response, "accessToken");
            let state = emulator.state();
            let store = state.lock();
            assert!(
                store.access_tokens.contains_key(&minted),
                "case {case:?}: the rotation's access token must be persisted"
            );
            assert!(
                !store.refresh_tokens.contains_key(&aged.iam_refresh_token),
                "case {case:?}: the rotation must spend the grant it was handed"
            );
        } else {
            assert_failure(
                &case,
                status,
                &response,
                400,
                "InvalidGrantException",
                "invalid_grant",
            );
            assert_description(&case, &response, DESCRIPTION_INVALID_REFRESH_TOKEN);
            // A refused request mints nothing and spends nothing: the grant it presented
            // is still held, unrotated, until the reclaim frees it.
            assert!(
                emulator
                    .state()
                    .lock()
                    .refresh_tokens
                    .contains_key(&aged.iam_refresh_token),
                "case {case:?}: the refused rotation must leave the grant it presented on \
                 record"
            );
        }

        // `CreateTokenWithIAM`, token-exchange grant: the same `clientId`, a grant built
        // on another registration's access token.
        let case = format!("{}: the IAM endpoint exchanging a subject token", row.case);
        let (status, response) = create_token_with_iam(
            &emulator,
            &json!({
                "clientId": aged.client_id,
                "grantType": GRANT_TYPE_TOKEN_EXCHANGE,
                "subjectToken": subject_token,
            }),
        )
        .await;
        if row.resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {response}"
            );
        } else {
            assert_failure(
                &case,
                status,
                &response,
                400,
                "InvalidGrantException",
                "invalid_grant",
            );
            assert_description(&case, &response, DESCRIPTION_INVALID_GRANT);
        }

        // `CreateToken`, refresh-token grant: the pair, authenticated. The grant it
        // presents belongs to the same expired registration, so it resolves to nothing
        // before the pair is ever read.
        let case = format!("{}: the secret-authenticated endpoint", row.case);
        let (status, response) = emulator
            .create_token(&json!({
                "clientId": aged.client_id,
                "clientSecret": aged.client_secret,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": aged.secret_refresh_token,
            }))
            .await;
        if row.resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {response}"
            );
        } else {
            assert_failure(
                &case,
                status,
                &response,
                400,
                "InvalidGrantException",
                "invalid_grant",
            );
            assert_description(&case, &response, DESCRIPTION_INVALID_REFRESH_TOKEN);
        }

        // `StartDeviceAuthorization`: the pair again, at the operation that starts a flow
        // and resolves no grant at all, so what it answers is the credential-level refusal
        // the model documents for "an expired clientSecret".
        let case = format!("{}: starting a device authorization", row.case);
        let (status, response) = emulator
            .start_device_authorization(&json!({
                "clientId": aged.client_id,
                "clientSecret": aged.client_secret,
                "startUrl": start_url(),
            }))
            .await;
        if row.resolves {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {response}"
            );
        } else {
            assert_failure(
                &case,
                status,
                &response,
                401,
                "InvalidClientException",
                "invalid_client",
            );
            assert_description(&case, &response, DESCRIPTION_INVALID_CLIENT_SECRET);
        }
    }
}

/// RULE: whether a registration still resolves is a fact of the CLOCK alone, so the answer
/// to one request does not turn on what some other caller did — a registration past its
/// expiry is refused identically before and after an unrelated `RegisterClient` brings the
/// reclaim that drops the record about.
#[tokio::test]
async fn the_answer_does_not_turn_on_an_unrelated_registration() {
    let emulator = Emulator::new();
    let aged = aged_registration(&emulator, "aged-app", -1).await;
    let request = json!({
        "clientId": aged.client_id,
        "grantType": GRANT_TYPE_REFRESH_TOKEN,
        "refreshToken": aged.iam_refresh_token,
    });

    // `(the case, whether an unrelated registration has been made by then)`.
    let mut answers = Vec::new();
    for (case, register_first) in [
        ("with no reclaim brought about", false),
        ("after an unrelated registration", true),
    ] {
        if register_first {
            let (status, response) = emulator
                .register_client(&json!({"clientName": "another-app", "clientType": "public"}))
                .await;
            assert_eq!(status, 200, "RegisterClient answered {status} {response}");
        }
        let (status, response) = create_token_with_iam(&emulator, &request).await;
        assert_failure(
            case,
            status,
            &response,
            400,
            "InvalidGrantException",
            "invalid_grant",
        );
        answers.push((case, status, response["error_description"].clone()));
    }

    let (first_case, first_status, first_description) = answers[0].clone();
    for (case, status, description) in &answers[1..] {
        assert_eq!(
            (*status, description),
            (first_status, &first_description),
            "case {case:?}: expected the same answer as {first_case:?} \
             ({first_status}, {first_description}), got ({status}, {description})"
        );
    }
}
