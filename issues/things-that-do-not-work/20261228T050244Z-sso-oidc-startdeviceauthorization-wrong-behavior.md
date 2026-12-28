Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 0cb2906b3679b65aaeab676af2859a978b33445e

# A device authorization records no issuing region, so its deviceCode is redeemable at every regional endpoint and the chain's region binding is set by whoever polls

_Filed: 2026-12-28T05:02:44Z_
_Operation: StartDeviceAuthorization | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0cb2906b3679b65aaeab676af2859a978b33445e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartDeviceAuthorization` persists a `DeviceAuthorization` that carries no region at all, although it computes a region-specific `verificationUri` for it from the request's region. `CreateToken`'s device-code arm therefore resolves a `deviceCode` from ANY region's endpoint, and mints the access token (and the refresh grant beside it) tagged with the region of the endpoint that answered the poll.

That is the exact outcome the crate states must not happen. The sibling arm of the very same function — `presented_grant`'s refresh-token arm — applies the issuing-region rule, with a general justification: a grant minted at another region's endpoint is no grant of THIS one, and the rotation "never runs, so the chain's region binding cannot migrate to the endpoint its holder last presented it to". `rotate_refresh_token`'s own doc says the same thing. But the START of every token chain this service mints — the device authorization — is settled at no endpoint at all, so the chain's region is decided by whichever `/token` endpoint the client happens to poll: a device authorization started (and approved at `https://device.sso.us-east-1.amazonaws.com/`) in us-east-1 can be redeemed at eu-west-1, after which the refresh grant is a eu-west-1 grant and the us-east-1 endpoint refuses it.

Every other record of this store carries the region that minted it (`IssuedToken::region`, `RefreshGrant::region`), each with the `InvalidRequestRegionException` sentence quoted as the reason; `DeviceAuthorization` is the one record that does not, and nothing on the redemption path compares one.

## Evidence

The record has no region — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs:455-468:
```
/// A device authorization minted by `StartDeviceAuthorization`.
#[derive(Clone)]
pub struct DeviceAuthorization {
    pub device_code: String,
    pub user_code: String,
    pub client_id: String,
    pub start_url: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub created_at: SystemTime,
    pub expires_in: i32,
    pub interval: i32,
    pub status: DeviceAuthStatus,
}
```
…while the handler does compute the region for it — src/ops/start_device_authorization.rs:275-287 (`let verification_uri = st::verification_uri(&region);` … `let authorization = st::DeviceAuthorization { … verification_uri, … }`), and `st::verification_uri` is region-specific (src/state.rs:1502-1504: `format!("https://device.sso.{region}.amazonaws.com/")`).

The rule the crate states, in the arm beside the device-code arm — src/ops/create_token.rs:270-284:
```
            // A token this service issued "was issued by and is only usable by calling
            // IAM Identity Center endpoints" in the region that minted it, so a grant
            // minted at another region's endpoint is no grant of THIS one. ... and the rotation
            // below never runs, so the chain's region binding cannot migrate to the
            // endpoint its holder last presented it to.
            if store
                .refresh_grant_issued_elsewhere(refresh_token, region)
                .is_some()
            {
                return Err(invalid_grant(st::DESCRIPTION_INVALID_REFRESH_TOKEN));
            }
```
and restated in the handler header — src/ops/create_token.rs:355-357: "A token this endpoint mints is only usable against this endpoint's own region, so the region it was issued by is recorded on the token." — and in the state module — src/state.rs:1200-1204: "The grant being spent must therefore already have been settled as a grant of THAT endpoint ([`Self::refresh_grant_issued_elsewhere`]): that is what keeps the region binding of a token chain from migrating to whichever endpoint its holder last presented it to."

The device-code arm applies none of it — src/ops/create_token.rs:254-257:
```
            if !store.device_auths.contains_key(device_code) {
                return Err(invalid_grant(st::DESCRIPTION_INVALID_DEVICE_CODE));
            }
            Ok(PresentedGrant::DeviceCode(device_code.to_string()))
```
and the redemption block that follows checks only the owner, the expiry and the status (src/ops/create_token.rs:418-437), then mints with the REQUEST's region (`store.issue_token(&input.client_id, &region, …)`, src/ops/create_token.rs:493-503).

Test coverage: `tests/all/refresh_token_region_binding.rs` pins the rule for the refresh grant only (its helper `pair_issued_in` starts and polls the device flow at one region, lines 30-86); `tests/all/device_authorization_flow.rs:605-693` asserts the regional `verificationUri` is computed and the record persisted, and asserts nothing about which endpoint may redeem the code. No test pins cross-region redemption as intended.

## Steps to Reproduce

1. POST /client/register signed for us-east-1 (`{"clientName":"demo","clientType":"public"}`) and keep the pair.
2. POST /device_authorization signed for us-east-1 with that pair and the account's portal `startUrl`; the response's `verificationUri` is `https://device.sso.us-east-1.amazonaws.com/`.
3. Approve the user code (`state.lock().approve_user_code(user_code, now)`, as the test harness does).
4. POST /token signed for eu-west-1 with `{clientId, clientSecret, grantType: urn:ietf:params:oauth:grant-type:device_code, deviceCode}` — observed HTTP 200: the device code of a us-east-1 authorization is redeemed at eu-west-1.
5. Read the store: the minted `IssuedToken.region` and `RefreshGrant.region` are `eu-west-1`, so presenting the refresh token back to the us-east-1 endpoint that issued the device authorization is now refused `InvalidGrantException` / "Invalid refresh token provided" — the chain's region binding followed the poller, which src/state.rs:1200-1204 states it must not.
