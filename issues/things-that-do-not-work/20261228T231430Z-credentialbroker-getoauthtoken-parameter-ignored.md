Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 8b85ba07b94ef0a9c26b7d2475bf38b1e14720dd

# GetOAuthToken drops sessionUri for every grant but AUTHORIZATION_CODE, so a delegated exchange preserves another end user's identity

_Filed: 2026-12-28T23:14:30Z_
_Operation: GetOAuthToken | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `8b85ba07b94ef0a9c26b7d2475bf38b1e14720dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`input.session_uri` is read in exactly one place in the handler: inside the `if input.grant_type == CONSENT_GRANT` branch. For `TOKEN_EXCHANGE` and `JWT_AUTHORIZATION_GRANT` (and for `CLIENT_CREDENTIALS`) the member is accepted, never read and never stored — the delegated branch resolves the subject token with `store.stored_user_token(&provider.arn, now)`, which is documented in state.rs as "the consent session of THAT provider whose flow an end user completed" chosen by `max_by_key(|session| (session.expires_at, &session.session_uri))`, i.e. whichever of the provider's completed sessions happens to have the latest expiry. So a caller that names end user A's session handle in `sessionUri` with `grantType: TOKEN_EXCHANGE`, on a provider that also holds end user B's completed session, is answered 200 with a token whose `sub` claim is B's session — the opposite of "a token that preserves the identity of the caller the workload is acting for", and the named handle has no effect whatsoever on the result.

The same drop also silences the modelled output member: the delegated branch sets `session_uri: None` and therefore `status = None`, so no `sessionStatus` is reported even when the request did name a consent session. The machinery to honour the handle is already in this handler — the consent branch looks it up with `store.session(&session_uri).filter(|session| session.credential_provider_arn == provider.arn)` — so this is a path skipping a helper the crate already has, not a missing feature.

## Evidence

Model, `GetOAuthTokenRequest$sessionUri` (smithy_query query="doc" shape="GetOAuthTokenRequest" member="sessionUri"):
"Return the token obtained for a consent session that a user has already completed. Supply the handle returned when the session was started."
The member carries no restriction to one grant type; the handler restricts it to one.

Model, `GetOAuthTokenResponse$sessionStatus` (smithy_query query="doc" shape="GetOAuthTokenResponse" member="sessionStatus"):
"Status of the consent session named in the request, so a repeated call can tell whether the user has finished granting consent."

The only read of the member — services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/ops/get_o_auth_token.rs:250-267:
```
        let (what_it_was_obtained_for, status) = if input.grant_type == CONSENT_GRANT {
            let Some(session_uri) = input.session_uri.clone() else {
...
            let Some(session) = store
                .session(&session_uri)
                // A session of ANOTHER provider is no session of this request: the token the
                // consent granted is the named provider's, so the two have to agree.
                .filter(|session| session.credential_provider_arn == provider.arn)
```

The branch that ignores it — src/ops/get_o_auth_token.rs:306-337:
```
        } else if is_delegated_grant(&input.grant_type) {
...
            let Some(stored) = store.stored_user_token(&provider.arn, now) else {
...
                    // No consent session is NAMED by this request, so there is no session
                    // status to report and the token is not held on one: it is the exchanged
                    // token, not the consent that made the exchange possible.
                    session_uri: None,
                },
                None,
            )
```
(the comment asserts "No consent session is NAMED by this request" on a path reached whether or not `input.session_uri` was supplied — nothing above it inspects the member.)

Which session the exchange actually uses — src/state.rs:528-541:
```
    pub fn stored_user_token(
        &self,
        credential_provider_arn: &str,
        now: SystemTime,
    ) -> Option<&OAuthSession> {
        self.sessions
            .values()
            .filter(|session| {
                session.credential_provider_arn == credential_provider_arn
...
            .max_by_key(|session| (session.expires_at, &session.session_uri))
```
and that session's subject becomes the minted token's `sub` (src/state.rs:663: `claims.insert(SUBJECT_CLAIM.to_string(), grant.subject.to_string().into());`).

Test coverage: no test sends `sessionUri` with a delegated grant. tests/all/delegated_tokens.rs:129-133 and :351-354 build the delegated requests as `{"credentialProviderArn", "grantType"}` only, and tests/all/delegated_tokens.rs:152-156 asserts `!delegated.has("sessionStatus")` for exactly those sessionUri-less requests. tests/all/consent_flow.rs:1250-1269 is the only place a `sessionUri` is paired with a grant, and both rows use AUTHORIZATION_CODE.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider whose allowedGrantTypes includes AUTHORIZATION_CODE and TOKEN_EXCHANGE; wait for READY.
2. POST /StartOAuthSession for that provider with scopes ["openid"] -> note sessionUri A; POST /CompleteOAuthSessionBinding with sessionUri A (end user A now has a stored user token).
3. POST /StartOAuthSession again for the same provider with DIFFERENT scopes, e.g. ["profile"] (so the start is not answered from the held token) -> note sessionUri B; POST /CompleteOAuthSessionBinding with sessionUri B. B's token is minted later, so it has the later expiry.
4. POST /oauth2/token with {credentialProviderArn, grantType: "TOKEN_EXCHANGE", sessionUri: A} and base64url-decode the second segment of accessToken: `sub` is sessionUri B, not the session A the request named, and the response carries no sessionStatus.
5. Compare with GetOAuthTokenRequest$sessionUri ("Return the token obtained for a consent session that a user has already completed") and GetOAuthTokenResponse$sessionStatus ("Status of the consent session named in the request"): the named handle changed neither the token's subject nor the reported status.
