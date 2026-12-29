// SPDX-License-Identifier: CC0-1.0

//! The region a device authorization — and so the token chain its device code begins —
//! is bound to, over `CreateToken`'s device-code grant.
//!
//! Every case drives the service through the router the production emulator serves, so
//! what is asserted is the HTTP behaviour a client that addressed two regional endpoints
//! sees. The harness (the emulator, `assert_failure`, `text`) is the one the device-flow
//! suite beside this file already builds.

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{DeviceAuthStatus, DESCRIPTION_INVALID_DEVICE_CODE, GRANT_TYPE_DEVICE_CODE};

use crate::device_authorization_flow::{assert_failure, start_url, text, Emulator};

/// A registration and the approved device authorization it holds, both minted at one
/// regional endpoint.
struct Approved {
    client_id: String,
    client_secret: String,
    device_code: String,
}

/// Mint an approved authorization AT `region`'s endpoint: a registration, a device
/// authorization, and the approval its user makes at that region's verification page —
/// the endpoint that issues the authorization, and so the one it is recorded as issued
/// by.
async fn approved_authorization_in(emulator: &Emulator, region: &str, case: &str) -> Approved {
    let (status, registered) = emulator
        .post(
            "/client/register",
            region,
            &json!({"clientName": case, "clientType": "public"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RegisterClient answered {registered}"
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
        "case {case:?}: StartDeviceAuthorization answered {started}"
    );
    emulator.approve(&text(&started, "userCode"));

    Approved {
        client_id,
        client_secret,
        device_code: text(&started, "deviceCode"),
    }
}

/// The region the store records a device authorization as issued by, with the status it
/// stands in — `None` when the store holds no such authorization at all.
fn stored_authorization(
    emulator: &Emulator,
    device_code: &str,
) -> Option<(String, DeviceAuthStatus)> {
    emulator
        .state()
        .lock()
        .device_auths
        .get(device_code)
        .map(|authorization| (authorization.region.clone(), authorization.status))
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

/// Present `approved`'s device code to `region`'s `/token` endpoint.
async fn redeem_at(emulator: &Emulator, approved: &Approved, region: &str) -> (u16, Value) {
    emulator
        .post(
            "/token",
            region,
            &json!({
                "clientId": approved.client_id,
                "clientSecret": approved.client_secret,
                "grantType": GRANT_TYPE_DEVICE_CODE,
                "deviceCode": approved.device_code,
            }),
        )
        .await
}

/// RULE: a grant this service mints is a grant only at the endpoint of the region that
/// minted it, so a `deviceCode` presented to any other region's endpoint resolves to
/// nothing there — `CreateToken` answers the one refusal it has for a grant it cannot
/// resolve (`InvalidGrantException` / `invalid_grant`), spends nothing, and mints no
/// token stamped with the region its holder happened to poll. The table varies the pair
/// of regions the rule generalises over: which endpoint issued the authorization and
/// which one its device code is presented to.
#[tokio::test]
async fn a_device_authorization_of_another_regions_endpoint_is_no_grant_here() {
    let emulator = Emulator::new();

    // (case, the endpoint that issued the authorization, the endpoint it is presented to).
    let rows: [(&str, &str, &str); 4] = [
        (
            "an authorization of another region presented here",
            "eu-west-1",
            "us-west-2",
        ),
        (
            "an authorization of this region presented elsewhere",
            "us-west-2",
            "eu-west-1",
        ),
        (
            "two regions, neither of them the default",
            "ap-southeast-2",
            "eu-central-1",
        ),
        (
            "an authorization of the default region presented elsewhere",
            "us-east-1",
            "ap-southeast-2",
        ),
    ];

    for (case, issuing_region, presenting_region) in rows {
        let approved = approved_authorization_in(&emulator, issuing_region, case).await;
        assert_eq!(
            stored_authorization(&emulator, &approved.device_code),
            Some((issuing_region.to_string(), DeviceAuthStatus::Approved)),
            "case {case:?}: the authorization must be recorded as issued by \
             {issuing_region:?} and approved, got {:?}",
            stored_authorization(&emulator, &approved.device_code)
        );

        let (status, response) = redeem_at(&emulator, &approved, presenting_region).await;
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
            Some(DESCRIPTION_INVALID_DEVICE_CODE),
            "case {case:?}: expected the fixed refusal sentence, got {response}"
        );

        // Nothing was spent and nothing was re-stamped: the authorization is still the
        // issuing endpoint's own approved record.
        assert_eq!(
            stored_authorization(&emulator, &approved.device_code),
            Some((issuing_region.to_string(), DeviceAuthStatus::Approved)),
            "case {case:?}: the refusal must leave the authorization where it was, got {:?}",
            stored_authorization(&emulator, &approved.device_code)
        );

        // And because nothing was spent, the holder can still redeem it at the endpoint
        // that issued it — and the chain that begins there is bound to THAT region.
        let (status, token) = redeem_at(&emulator, &approved, issuing_region).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the authorization must still be redeemable at \
             {issuing_region:?}, got {status} with {token}"
        );
        let access_token = text(&token, "accessToken");
        assert_eq!(
            stored_access_region(&emulator, &access_token).as_deref(),
            Some(issuing_region),
            "case {case:?}: the minted access token must be recorded as issued by \
             {issuing_region:?}, got {:?}",
            stored_access_region(&emulator, &access_token)
        );
        if let Some(refresh_token) = token["refreshToken"].as_str() {
            assert_eq!(
                stored_refresh_region(&emulator, refresh_token).as_deref(),
                Some(issuing_region),
                "case {case:?}: the minted refresh grant must be recorded as issued by \
                 {issuing_region:?}, got {:?}",
                stored_refresh_region(&emulator, refresh_token)
            );
        }
        assert_eq!(
            stored_authorization(&emulator, &approved.device_code)
                .map(|(_, status)| status)
                .unwrap_or(DeviceAuthStatus::Consumed),
            DeviceAuthStatus::Consumed,
            "case {case:?}: the redeemed authorization must be spent"
        );
    }
}
