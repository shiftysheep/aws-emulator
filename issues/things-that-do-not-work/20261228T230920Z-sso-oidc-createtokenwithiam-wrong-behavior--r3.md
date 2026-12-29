Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 06adb69c29c3a7937f07bf8ede9fc1cd7e056e3f

# An expired subjectToken is refused as an invalid grant once any CreateToken call has reclaimed it

_Filed: 2026-12-28T23:09:20Z_
_Operation: CreateTokenWithIAM | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `06adb69c29c3a7937f07bf8ede9fc1cd7e056e3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The token-exchange arm has a dedicated refusal for a subject access token whose own lifetime has run out (`ExpiredTokenException` / `expired_token` / "Expired subject token provided"), and the handler deliberately orders its own reclamation AFTER resolving the subject so that a caller presenting an expired token "still learns that". But the reclamation itself is global and unconditional: `purge_expired_tokens` drops every expired ACCESS token outright (no retention window), and `CreateToken` runs it at the top of EVERY request, before it looks at anything the request carries. So as soon as any other caller makes any `CreateToken` call (or any other token-exchange / jwt-bearer exchange) after the subject token expires, the record is gone and the identical `CreateTokenWithIAM` token-exchange request is refused by `presented_grant` as `InvalidGrantException` / `invalid_grant` / "Invalid token provided" instead — the branch at create_token_with_iam.rs:648 is never reached.

The outcome of an identical request therefore depends on whether an unrelated caller happened to hit `/token` in the meantime. The crate shows it knows this problem and solved it for the other grant: a refresh token is kept `EXPIRED_RETENTION` past its own expiry expressly "so a client that presents one back just too late is still told that its token expired rather than that its grant was never issued", while the access token the exchange spends gets no such window, although that retention doc says it applies "to the tokens of a sign-in session" (an access token is one). The crate's own lifetime suite only passes because nothing purges between the ageing and the exchange.

## Evidence

The refusal the handler states for this case — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs:648-649: "if subject.is_expired(now) {\n    return Err(expired_token(st::DESCRIPTION_EXPIRED_SUBJECT_TOKEN));" (st::DESCRIPTION_EXPIRED_SUBJECT_TOKEN = "Expired subject token provided", src/state.rs:279-280: "/// A `subjectToken` past its own lifetime (`expired_token`).").
The same handler orders its own purge so that refusal stays reachable — create_token_with_iam.rs:678-682: "// This grant adds a token to the store, so reclaim what the clock\n// has already expired and then refuse rather than grow the store\n// past its bound. The subject token was resolved above, so a\n// caller presenting an expired one still learns that.\nstore.purge_expired_tokens(now);".
The sibling handler destroys it for everybody — src/ops/create_token.rs:382: "store.purge_expired_tokens(now);" (run on every CreateToken request, before `presented_grant`), and src/state.rs:887-888: "pub fn purge_expired_tokens(&mut self, now: SystemTime) {\n    self.access_tokens.retain(|_, token| !token.is_expired(now));".
After which this handler answers the other class — create_token_with_iam.rs:408-410: "if !store.access_tokens.contains_key(subject_token) {\n    return Err(invalid_grant(st::DESCRIPTION_INVALID_SUBJECT_TOKEN));" ("Invalid token provided", src/state.rs:201).
The asymmetry the crate documents for the other grant — src/state.rs:316-324: "/// How long an expired TOKEN THIS SERVICE ISSUED is kept before it is reclaimed,\n/// so a client that presents one back just too late is still told that its token\n/// expired rather than that its grant was never issued. CHOSEN: ten minutes.\n///\n/// It applies to the tokens of a sign-in session only." — while src/state.rs:889-890 applies the window to `refresh_tokens` alone.
Test coverage: tests/all/record_lifetime_rule.rs:177-213 pins "an access token <row>" presented as a `subjectToken` answering ("ExpiredTokenException", "expired_token", DESCRIPTION_EXPIRED_SUBJECT_TOKEN); it ages the stored `issued_at` and calls the exchange immediately, with no intervening CreateToken, so the purge never runs inside the test.

## Steps to Reproduce

1. RegisterClient a subject client, run the device flow and poll CreateToken to get an access token (the subject token); RegisterClient a second client as the requester.
2. Age the subject token past its lifetime the way the crate's own test does: `state.lock().access_tokens.get_mut(&subject_token).unwrap().issued_at -= Duration::from_secs(ACCESS_TOKEN_EXPIRES_IN + 1)`.
3. POST /token?aws_iam=t with {clientId: requester, grantType: urn:ietf:params:oauth:grant-type:token-exchange, subjectToken} — Observed: HTTP 400 ExpiredTokenException / expired_token / "Expired subject token provided" (the pinned answer).
4. Repeat steps 1-2, then make ONE unrelated CreateToken call first (any body, e.g. {clientId, clientSecret, grantType: refresh_token, refreshToken: "nothing-issued-this"}), which runs `purge_expired_tokens` at create_token.rs:382 before refusing.
5. Now POST the same token-exchange request — Observed: HTTP 400 InvalidGrantException / invalid_grant / "Invalid token provided": the same request answers a different refusal class depending on unrelated traffic.
