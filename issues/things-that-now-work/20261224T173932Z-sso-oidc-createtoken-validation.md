Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 63705d524dc7028843fa12953e9adb42af1afd9a

# CreateToken rotates a refresh token issued by another region's endpoint and rewrites its region

_Filed: 2026-12-24T17:39:32Z_
_Operation: CreateToken | Class: validation_

> _Note: this issue was identified against the code base at commit `63705d524dc7028843fa12953e9adb42af1afd9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate records the issuing region on every token and states that a token is usable only against that region's endpoint. `CreateTokenWithIAM` enforces it for the refresh-token grant before rotating. `CreateToken`'s refresh arm — the other caller of the same `rotate_refresh_token` path — applies no region check at all: it hands the REQUEST's region straight to `rotate_refresh_token`, so a refresh token issued by `oidc.us-east-1` is happily rotated at `oidc.eu-west-1`, and the new access token and refresh grant are persisted with `region = eu-west-1`.

Two things are wrong, both against this crate's own stated rules: the cross-region grant is spent instead of refused, and the region of the rotated grant is re-derived from whoever presented it — exactly what `IssuedToken::region`'s doc comment says it must not be. After one cross-region refresh the whole token chain has silently migrated region, so `CreateTokenWithIAM`'s region check on the same chain now answers against the presenter's region rather than the issuing one.

## Evidence

This service's own rule, `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs:530-534`:
```
    /// The region of the endpoint that issued this token: a token "was issued by
    /// and is only usable by calling IAM Identity Center endpoints" in one region
    /// (`InvalidRequestRegionException` documentation), so the region is part of
    /// the record rather than re-derived from whoever presents it.
    pub region: String,
```
and the same statement in the handler, `src/ops/create_token.rs:332-334`:
```
        // A token this endpoint mints is only usable against this endpoint's own
        // region, so the region it was issued by is recorded on the token.
        let region = st::request_region(ctx.parts());
```

The sibling handler applies the check, `src/ops/create_token_with_iam.rs:547-557`:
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

`CreateToken` skips it and overwrites the record's region, `src/ops/create_token.rs:477-486`:
```
            PresentedGrant::RefreshToken(refresh_token) => {
                let refresh_token = refresh_token.as_str();
                let narrowed = (!requested_scopes.is_empty()).then_some(requested_scopes);
                match store.rotate_refresh_token(
                    refresh_token,
                    &input.client_id,
                    &region,
```
(`rotate_refresh_token` passes that `region` into `issue_token`, `src/state.rs:1174-1181`, so the new pair records the PRESENTING region.) No comment anywhere in the crate justifies the omission.

Test coverage of the rule on the sibling only: `tests/all/create_token_with_iam.rs:624-629`, "RULE: a token is usable only against the endpoint of the region that issued it, so a token presented to another region's endpoint is refused with `InvalidRequestRegionException` naming the region and endpoint the caller may use." There is no corresponding case for `CreateToken`.

## Steps to Reproduce

1. Register a client and run the device flow signed for us-east-1 until `CreateToken` returns an accessToken and a refreshToken; the stored grant records region=us-east-1.
2. POST /token signed for eu-west-1 (Host oidc.eu-west-1.amazonaws.com, SigV4 credential scope eu-west-1) with grantType=refresh_token and that refreshToken.
3. Observe HTTP 200: the grant of another region's endpoint was spent.
4. Inspect the store: the new access token and refresh grant are recorded with region=eu-west-1, i.e. the issuing region was re-derived from the presenter. The same request against /token?aws_iam=t is refused with InvalidRequestRegionException.
