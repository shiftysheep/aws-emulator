Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 81c4496c5b7615eddd6635c0ba46e239e1b8f9c2

# Token exchange drops the subject token's bound identity, so the minted token carries the user's sign-in session but no user

_Filed: 2026-12-24T08:04:13Z_
_Operation: CreateTokenWithIAM | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `81c4496c5b7615eddd6635c0ba46e239e1b8f9c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The token-exchange grant of `CreateTokenWithIAM` mints its token with `store.issue_token(..)`, which hard-codes `identity: None` / `id_token: None` / `identity_context: None`. When the subject token is an IDENTITY-BOUND token — the kind this same file's JWT-bearer arm mints through `store.issue_identity_bound_token(..)` — the exchange clones the whole subject record, carries its sign-in session over (`SignInSession::Continued(&subject.sign_in_session)`), and silently discards `subject.identity`. The stored token therefore belongs to the user's sign-in session while recording no user at all, and the response states no `idToken` and no `awsAdditionalDetails.identityContext`.

The handler justifies the two absent members with a comment that is false for this input: it asserts the exchange has no identity to describe, which only holds when the subject token is a client-only token. Nothing in the arm looks at `subject.identity`, although the crate already has the writer that records one (`issue_identity_bound_token`, used by `exchange_assertion` in the same file) and the state module states that the identity is kept on the token precisely so it is not re-derived later.

## Evidence

services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs:680-693 (the claim under which the members are left absent):
```
            // `idToken` "identifies the user associated with the issued access
            // token", and `awsAdditionalDetails.identityContext` is a context
            // assertion about that same user. The two grants resolved here are
            // issued to clients and neither authenticates an Identity Center user —
            // the JWT-bearer grant is the one that does, and it answers from
            // `exchange_assertion` below — so there is no identity to describe:
            // both are left absent rather than filled with a value nothing
            // computed.
            id_token: issued.token.id_token,
            ...
            aws_additional_details: None,
```
But the same arm already holds the subject record and uses only its session, not its identity — create_token_with_iam.rs:613 and :657-667:
```
                let Some(subject) = store.access_tokens.get(subject_token).cloned() else {
...
                let token = store.issue_token(
                    &input.client_id,
                    &region,
                    scopes,
                    with_refresh_token,
                    st::SignInSession::Continued(&subject.sign_in_session),
                    now,
                );
```
and `issue_token` hard-codes no identity — src/state.rs:936-939:
```
            // A grant that authenticated only a client binds no identity; the one grant
            // that does binds it through `issue_identity_bound_token` below.
            identity: None,
```
The crate states the opposite rule for the record — src/state.rs:502-507:
```
    /// The Identity Center identity this token is BOUND to, for a token minted from a
    /// grant that authenticated a user of an identity store (the JWT-bearer grant's
    /// assertion) ... It is what [`Self::id_token`] states and what makes the token identity-bound, so
    /// it is recorded on the token rather than re-derived from whoever presents it.
```
and an identity-bound token is deliberately kept resident so it CAN be presented as a subject — src/state.rs:811-813:
```
        self.access_tokens.retain(|_, token| {
            token.identity.is_some() || live_clients.contains_key(&token.client_id)
        });
```
Consumer that reads the dropped field (cited, not a sibling): services/service-com-amazonaws-sso-swbportalservice/src/state/sign_in.rs:226-235 attributes a sign-in to `issued.identity`, falling back to `issued.client_id` when it is `None`.

Test coverage: no test exercises an exchange whose subjectToken is identity-bound. tests/all/create_token_with_iam.rs:785-884 only writes an identity-bound token through `issue_identity_bound_token` and asserts the reclaim keeps it ("the kept record must carry the identity the exchange answered"); tests/all/create_token_with_iam.rs:85-219 exercises the exchange with client-only subject tokens.

## Steps to Reproduce

1. Mint an identity-bound token: `state.lock().issue_identity_bound_token(&application_arn, REGION, vec![], bound_identity, now)` (as tests/all/create_token_with_iam.rs:810-820 does), keeping its `accessToken`.
2. Register a second client/application (a different `clientId`).
3. POST /token?aws_iam=t with `{clientId: <the second client>, grantType: "urn:ietf:params:oauth:grant-type:token-exchange", subjectToken: <the identity-bound accessToken>}`.
4. Observe the 200 carries no `idToken` and no `awsAdditionalDetails`, and `state.access_tokens[<new accessToken>].identity` is `None` while `sign_in_session` equals the subject token's session — the token is a token of the user's sign-in session that records no user.
