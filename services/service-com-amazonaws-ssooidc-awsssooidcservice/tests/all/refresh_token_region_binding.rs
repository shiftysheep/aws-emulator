// SPDX-License-Identifier: CC0-1.0

//! The region a token chain is bound to, over `CreateToken`'s refresh-token grant.
//!
//! Every case drives the service through the router the production emulator serves, so
//! what is asserted is the HTTP behaviour a client that polled two regional endpoints
//! sees. The harness (the emulator, `assert_failure`, `text`) is the one the device-flow
//! suite beside this file already builds.

use serde_json::{json, Value};

use ssooidc::state::{
    DESCRIPTION_INVALID_REFRESH_TOKEN, GRANT_TYPE_DEVICE_CODE, GRANT_TYPE_REFRESH_TOKEN,
};
use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;

use crate::device_authorization_flow::{assert_failure, start_url, text, Emulator};

/// A registration and the token pair it holds, both minted at one regional endpoint.
struct Pair {
    client_id: String,
    client_secret: String,
    access_token: String,
    refresh_token: String,
}

/// Mint a pair AT `region`'s endpoint: a registration, a device authorization its user
/// approves, and the poll that `region`'s endpoint answers — the endpoint that issues the
/// pair, and so the one the pair is recorded as issued by.
async fn pair_issued_in(emulator: &Emulator, region: &str, client_name: &str) -> Pair {
    let (status, registered) = emulator
        .post(
            "/client/register",
            region,
            &json!({"clientName": client_name, "clientType": "public"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {region:?}: RegisterClient answered {registered}"
    );
    let (client_id, client_secret) = (
        text(&registered, "clientId"),
        text(&registered, "clientSecret"),
    );

    let (status, started) = emulator
        .post(
            "/device_authorization",
            region,
            &json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "startUrl": start_url(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {region:?}: StartDeviceAuthorization answered {started}"
    );
    emulator.approve(&text(&started, "userCode"));

    let (status, token) = emulator
        .post(
            "/token",
            region,
            &json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_DEVICE_CODE,
                "deviceCode": text(&started, "deviceCode"),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {region:?}: the approved poll answered {token}"
    );
    Pair {
        client_id,
        client_secret,
        access_token: text(&token, "accessToken"),
        refresh_token: text(&token, "refreshToken"),
    }
}

/// The region the store records a refresh grant as issued by, or `None` when the store
/// holds no such grant at all.
fn stored_refresh_region(emulator: &Emulator, refresh_token: &str) -> Option<String> {
    emulator
        .state()
        .lock()
        .refresh_tokens
        .get(refresh_token)
        .map(|grant| grant.region.clone())
}

/// The region the store records an access token as issued by, or `None` when the store
/// holds no such token at all.
fn stored_access_region(emulator: &Emulator, access_token: &str) -> Option<String> {
    emulator
        .state()
        .lock()
        .access_tokens
        .get(access_token)
        .map(|token| token.region.clone())
}

/// Present `pair`'s refresh token to `region`'s `/token` endpoint.
async fn refresh_at(emulator: &Emulator, pair: &Pair, region: &str) -> (u16, Value) {
    emulator
        .post(
            "/token",
            region,
            &json!({
                "clientId": pair.client_id,
                "clientSecret": pair.client_secret,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": pair.refresh_token,
            }),
        )
        .await
}

/// RULE: a token this service issues is a grant only at the endpoint of the region that
/// issued it, so a `refreshToken` presented to any other region's endpoint resolves to
/// nothing there — `CreateToken`, which models no region-specific refusal, answers the
/// one refusal it has for a grant it cannot resolve (`InvalidGrantException` /
/// `invalid_grant`), spends nothing, and re-stamps no record with the presenting region.
/// The table varies the pair of regions the rule generalises over: which endpoint issued
/// the grant and which one it is presented to.
#[tokio::test]
async fn a_refresh_grant_of_another_regions_endpoint_is_no_grant_here() {
    let emulator = Emulator::new();

    // (case, the endpoint that issued the pair, the endpoint it is presented to).
    let rows: [(&str, &str, &str); 4] = [
        (
            "a grant of another region presented here",
            "eu-west-1",
            "us-west-2",
        ),
        (
            "a grant of this region presented elsewhere",
            "us-west-2",
            "eu-west-1",
        ),
        (
            "two regions, neither of them the default",
            "ap-southeast-2",
            "eu-central-1",
        ),
        (
            "a grant of the default region presented elsewhere",
            "us-east-1",
            "ap-southeast-2",
        ),
    ];

    for (case, issuing_region, presenting_region) in rows {
        let pair = pair_issued_in(&emulator, issuing_region, case).await;
        assert_eq!(
            stored_refresh_region(&emulator, &pair.refresh_token).as_deref(),
            Some(issuing_region),
            "case {case:?}: the pair must be recorded as issued by {issuing_region:?}, got {:?}",
            stored_refresh_region(&emulator, &pair.refresh_token)
        );

        let (status, response) = refresh_at(&emulator, &pair, presenting_region).await;
        assert_failure(
            case,
            status,
            &response,
            400,
            "InvalidGrantException",
            "invalid_grant",
        );
        assert_eq!(
            response["error_description"].as_str(),
            Some(DESCRIPTION_INVALID_REFRESH_TOKEN),
            "case {case:?}: expected the fixed refusal sentence, got {response}"
        );

        // Nothing was spent and nothing was re-stamped: the grant and the access token
        // it was issued with are still the issuing endpoint's own records.
        assert_eq!(
            stored_refresh_region(&emulator, &pair.refresh_token).as_deref(),
            Some(issuing_region),
            "case {case:?}: the refusal must leave the grant where it was, got {:?}",
            stored_refresh_region(&emulator, &pair.refresh_token)
        );
        assert_eq!(
            stored_access_region(&emulator, &pair.access_token).as_deref(),
            Some(issuing_region),
            "case {case:?}: the refusal must leave the access token where it was, got {:?}",
            stored_access_region(&emulator, &pair.access_token)
        );

        // And because nothing was spent, the holder can still rotate it at the endpoint
        // that issued it.
        let (status, rotated) = refresh_at(&emulator, &pair, issuing_region).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the grant must still rotate at {issuing_region:?}, got {status} with {rotated}"
        );
    }
}

/// RULE: the pair a rotation mints is issued by the endpoint that answered it, which is
/// the endpoint that issued the grant being spent, so the region a token chain is bound
/// to is the one it started in for every rotation of it. The table varies the region the
/// chain belongs to, and each row rotates twice to show the binding is kept rather than
/// re-derived once.
#[tokio::test]
async fn rotating_at_the_issuing_endpoint_keeps_the_chain_in_that_region() {
    let emulator = Emulator::new();

    for region in ["us-east-1", "us-west-2", "eu-west-1", "ap-southeast-2"] {
        let mut pair = pair_issued_in(&emulator, region, region).await;

        for round in 1..=2 {
            let case = format!("{region} rotation {round}");
            let spent = pair.refresh_token.clone();
            let superseded = pair.access_token.clone();

            let (status, rotated) = refresh_at(&emulator, &pair, region).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {rotated}"
            );
            pair.access_token = text(&rotated, "accessToken");
            pair.refresh_token = text(&rotated, "refreshToken");

            assert_ne!(
                pair.refresh_token, spent,
                "case {case:?}: the rotation must mint a fresh refresh token"
            );
            assert_eq!(
                stored_refresh_region(&emulator, &pair.refresh_token).as_deref(),
                Some(region),
                "case {case:?}: the new grant must be recorded as issued by {region:?}, got {:?}",
                stored_refresh_region(&emulator, &pair.refresh_token)
            );
            assert_eq!(
                stored_access_region(&emulator, &pair.access_token).as_deref(),
                Some(region),
                "case {case:?}: the new access token must be recorded as issued by {region:?}, got {:?}",
                stored_access_region(&emulator, &pair.access_token)
            );
            assert_eq!(
                stored_refresh_region(&emulator, &spent),
                None,
                "case {case:?}: the rotated refresh token must be spent"
            );
            assert_eq!(
                stored_access_region(&emulator, &superseded),
                None,
                "case {case:?}: the superseded access token must be dropped"
            );
        }
    }
}
