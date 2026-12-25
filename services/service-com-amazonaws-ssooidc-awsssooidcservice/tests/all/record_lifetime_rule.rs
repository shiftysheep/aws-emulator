// SPDX-License-Identifier: CC0-1.0

//! The ONE lifetime rule every record this service hands out is read through, driven
//! end to end through the operation that spends each kind of record.
//!
//! A device authorization, an access token and a refresh token all carry an `expiresIn`
//! and all stop being usable that many seconds after they were minted, so one
//! computation answers for all three. This suite pins that the three kinds really are
//! read through it: for every row of the table the three records are aged to the same
//! point of their OWN lifetimes, and the operation that spends each — `CreateToken`'s
//! device-code grant, `CreateToken`'s refresh-token grant and `CreateTokenWithIAM`'s
//! token exchange — must agree on whether the record is still live.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{
    ACCESS_TOKEN_EXPIRES_IN, DESCRIPTION_EXPIRED_REFRESH_TOKEN, DESCRIPTION_EXPIRED_SUBJECT_TOKEN,
    DESCRIPTION_INVALID_DEVICE_CODE, DEVICE_CODE_EXPIRES_IN, GRANT_TYPE_DEVICE_CODE,
    GRANT_TYPE_REFRESH_TOKEN, GRANT_TYPE_TOKEN_EXCHANGE, REFRESH_TOKEN_EXPIRES_IN,
};

use crate::device_authorization_flow::{
    assert_failure, device_flow_token, seconds, start_url, text, Emulator, REGION,
};

/// The route `CreateTokenWithIAM` is bound to: `/token` with the `aws_iam=t` query
/// literal the model's `@http` URI carries.
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";

/// One row of the lifetime table: the case, and where the record's stored start instant
/// is moved to, as an offset in seconds from its own expiry. A negative row leaves part
/// of the lifetime still to run, so the record must be served; a row of zero falls on
/// the expiry instant itself, which the rule counts as spent.
///
/// The rows past the expiry stay inside the window a spent refresh token is retained
/// for, so every kind is still resident and the rows differ only in how far past the
/// expiry they are.
const ROWS: &[(&str, i64)] = &[
    ("with five minutes of its lifetime still to run", -300),
    ("at exactly its own expiry", 0),
    ("one second past its expiry", 1),
    ("five minutes past its expiry", 300),
];

/// How far back a record's start instant is moved so that it sits `offset` seconds past
/// the end of its `lifetime`.
fn aged(lifetime: i32, offset: i64) -> Duration {
    let lifetime = i64::try_from(seconds(lifetime)).expect("a modeled lifetime fits in an i64");
    let aged = lifetime + offset;
    Duration::from_secs(u64::try_from(aged).expect("no row ages a record before it was minted"))
}

/// Assert the answer a row expects of one operation: a record with lifetime left is
/// served, and a spent one is refused with the modeled shape, the OAuth `error` and the
/// fixed text that refusal carries.
fn assert_answer(
    case: &str,
    live: bool,
    status: u16,
    response: &Value,
    shape: &str,
    error: &str,
    description: &str,
) {
    if live {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the record to still be spendable, got {status} with \
             {response}"
        );
        assert!(
            !text(response, "accessToken").is_empty(),
            "case {case:?}: expected a minted access token, got {response}"
        );
    } else {
        assert_failure(case, status, response, 400, shape, error);
        assert_eq!(
            response["error_description"].as_str(),
            Some(description),
            "case {case:?}: expected the fixed text {description:?}, got {response}"
        );
    }
}

/// RULE: every record this service hands out under an `expiresIn` is usable until the
/// instant that many seconds after it was minted and spent at that instant and after it,
/// whichever kind of record it is and whichever operation spends it.
///
/// The table varies what the rule generalises over: how far the record sits from its own
/// expiry (inside it, exactly on it, past it) and which kind of record — and so which
/// operation and which refusal — the row is read through.
#[tokio::test]
async fn a_record_of_every_kind_is_spent_at_its_own_expiry() {
    for &(row, offset) in ROWS {
        let live = offset < 0;
        let emulator = Emulator::new();
        let (client_id, client_secret) = emulator.registered_client(json!({})).await;

        // The device authorization `CreateToken`'s device-code grant spends. It is
        // approved first, so the lifetime is the only thing left to refuse it.
        let case = format!("a device authorization {row}");
        let (status, started) = emulator
            .start_device_authorization(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "startUrl": start_url(),
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartDeviceAuthorization answered {started}"
        );
        let device_code = text(&started, "deviceCode");
        emulator.approve(&text(&started, "userCode"));
        {
            // The wall clock cannot be moved, so the stored start instant is.
            let state = emulator.state();
            let mut store = state.lock();
            store
                .device_auths
                .get_mut(&device_code)
                .expect("the authorization is persisted")
                .created_at -= aged(DEVICE_CODE_EXPIRES_IN, offset);
        }
        let (status, response) = emulator
            .create_token(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_DEVICE_CODE,
                "deviceCode": device_code,
            }))
            .await;
        assert_answer(
            &case,
            live,
            status,
            &response,
            "InvalidGrantException",
            "invalid_grant",
            DESCRIPTION_INVALID_DEVICE_CODE,
        );

        // The refresh token `CreateToken`'s refresh-token grant spends.
        let case = format!("a refresh token {row}");
        let pair = device_flow_token(&emulator, &client_id, &client_secret).await;
        let refresh_token = text(&pair, "refreshToken");
        {
            let state = emulator.state();
            let mut store = state.lock();
            store
                .refresh_tokens
                .get_mut(&refresh_token)
                .expect("the device flow persisted a refresh token")
                .issued_at -= aged(REFRESH_TOKEN_EXPIRES_IN, offset);
        }
        let (status, response) = emulator
            .create_token(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": refresh_token,
            }))
            .await;
        assert_answer(
            &case,
            live,
            status,
            &response,
            "ExpiredTokenException",
            "expired_token",
            DESCRIPTION_EXPIRED_REFRESH_TOKEN,
        );

        // The access token `CreateTokenWithIAM`'s token exchange spends as its
        // `subjectToken`, which another registration presents.
        let case = format!("an access token {row}");
        let subject = device_flow_token(&emulator, &client_id, &client_secret).await;
        let subject_token = text(&subject, "accessToken");
        let (requester_id, _) = emulator
            .registered_client(json!({"clientName": "requesting-app"}))
            .await;
        {
            let state = emulator.state();
            let mut store = state.lock();
            store
                .access_tokens
                .get_mut(&subject_token)
                .expect("the device flow persisted an access token")
                .issued_at -= aged(ACCESS_TOKEN_EXPIRES_IN, offset);
        }
        let (status, response) = emulator
            .post(
                IAM_TOKEN_PATH,
                REGION,
                &json!({
                    "clientId": requester_id,
                    "grantType": GRANT_TYPE_TOKEN_EXCHANGE,
                    "subjectToken": subject_token,
                }),
            )
            .await;
        assert_answer(
            &case,
            live,
            status,
            &response,
            "ExpiredTokenException",
            "expired_token",
            DESCRIPTION_EXPIRED_SUBJECT_TOKEN,
        );
    }
}
