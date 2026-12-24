Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 81c4496c5b7615eddd6635c0ba46e239e1b8f9c2

# CreateToken's refresh-token grant rotates a refresh token issued by another region's endpoint and re-tags the new token with the request's region

_Filed: 2026-12-24T08:04:13Z_
_Operation: CreateToken | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `81c4496c5b7615eddd6635c0ba46e239e1b8f9c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every token record in this crate carries the region of the endpoint that issued it, and the crate states that a token is usable only against that region's endpoint. `CreateTokenWithIAM` enforces exactly that on the refresh-token grant: it reads `refresh_tokens[token].region` and refuses a grant issued elsewhere. `CreateToken`'s refresh-token arm reads no region at all — it passes the REQUEST's region straight into `rotate_refresh_token`, which stamps it onto the new access token and the new refresh grant. A refresh grant minted at `oidc.eu-west-1.amazonaws.com` can therefore be rotated at `oidc.us-east-1.amazonaws.com`, and the pair it yields is recorded as a us-east-1 token, so the stored region binding of the chain silently migrates to whatever endpoint the client last polled. Nothing in `create_token.rs` notes why this grant is region-blind while the sibling arm is not — the handler's own comment states the rule it then skips, and the arm already has a refusal for a grant that is not the caller's to spend.

## Evidence

The rule, stated in the handler that breaks it — src/ops/create_token.rs:332-334:
```
        // A token this endpoint mints is only usable against this endpoint's own
        // region, so the region it was issued by is recorded on the token.
        let region = st::request_region(ctx.parts());
```
and on the record itself — src/state.rs:517-521:
```
    /// The region of the endpoint that issued this token: a token "was issued by
    /// and is only usable by calling IAM Identity Center endpoints" in one region
    /// (`InvalidRequestRegionException` documentation), so the region is part of
    /// the record rather than re-derived from whoever presents it.
```
The sibling handler enforces it on the SAME stored field for the same grant — src/ops/create_token_with_iam.rs:550-560:
```
                // A token is usable only against the endpoint of the region that
                // issued it, so one issued elsewhere is refused with the region
                // and endpoint the caller may retry against.
                let issued_elsewhere = store
                    .refresh_tokens
                    .get(refresh_token)
                    .map(|grant| grant.region.clone())
                    .filter(|issuing_region| issuing_region != &region);
                if let Some(issuing_region) = issued_elsewhere {
                    return Err(invalid_request_region(&issuing_region));
                }
```
`CreateToken`'s arm skips it — src/ops/create_token.rs:480-496:
```
            PresentedGrant::RefreshToken(refresh_token) => {
                let refresh_token = refresh_token.as_str();
                let narrowed = (!requested_scopes.is_empty()).then_some(requested_scopes);
                match store.rotate_refresh_token(
                    refresh_token,
                    &input.client_id,
                    &region,
```
and `rotate_refresh_token` uses `region` only to STAMP the new pair — src/state.rs:1160-1172 (`self.refresh_tokens.remove(..)` … `self.issue_token(client_id, region, scopes, true, ..)`), so the grant's own `region` is never compared.

The crate's own test states the rule as a RULE — tests/all/create_token_with_iam.rs:624-627:
```
/// RULE: a token is usable only against the endpoint of the region that issued it, so a
/// token presented to another region's endpoint is refused with
/// `InvalidRequestRegionException` naming the region and endpoint the caller may use.
```
No test exercises `CreateToken` rotating a foreign-region refresh token (tests/all/device_authorization_flow.rs varies the region only for `StartDeviceAuthorization`, lines 600-683).

## Steps to Reproduce

1. RegisterClient, StartDeviceAuthorization and approve the user code.
2. POST /token signed for eu-west-1 (`Credential=.../eu-west-1/sso-oauth/...`, host `oidc.eu-west-1.amazonaws.com`) with the device-code grant; keep the `refreshToken`. The stored grant records region `eu-west-1`.
3. POST /token signed for us-east-1 with `{grantType: "refresh_token", refreshToken: <that token>}`.
4. Observe HTTP 200: the grant is spent and `state.access_tokens[<new accessToken>].region == "us-east-1"`, while presenting the same foreign token to `CreateTokenWithIAM` is refused with `InvalidRequestRegionException` naming `eu-west-1`.
