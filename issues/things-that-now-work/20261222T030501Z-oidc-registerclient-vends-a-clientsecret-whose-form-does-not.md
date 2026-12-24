Issue-Source: trace-sweep-divergence
Issue-Trace: sso-oidc-register-public-client-basic
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-oidc-register-public-client-basic
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: oidc|RegisterClient|2xx->2xx|$.clientSecret
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 6cf8e71f60cc5a74b78adcd3609496694b618c74

# RegisterClient vends a clientSecret whose form does not match the one IAM Identity Center issues

> _Note: this issue was identified against the code base at commit `6cf8e71f60cc5a74b78adcd3609496694b618c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
One cause.

Cause 1 of 1: the `clientSecret` member of a successful `RegisterClient` response is minted in a form the recorded wire does not accept. The call itself is accepted (HTTP 200) and every other member of the response body matches the recording — only `$.clientSecret` diverges (divergence_key `service=oidc|RegisterClient|status=200->200|keys=$.clientSecret`). Fixture `sso-oidc-register-public-client-basic`, step `task#1`.

AWS: `RegisterClient` (POST /client/register, restJson1, HTTP 200) returns `clientSecret` (shape `com.amazonaws.ssooidc#ClientSecret`, a `@sensitive` string). The model puts NO length, pattern or range constraint on that shape, so its FORM is recorded behavior only; the only statement of the form inside the model is this service's own `CreateToken` `smithy.api#examples`, whose `clientId`/`clientSecret` pair is a `RegisterClient`-issued one: clientId `_yzkThXVzLWVhc3QtMQEXAMPLECLIENTID`, clientSecret `VERYLONGSECRETeyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0` — i.e. a VERY long opaque secret body with the base64url of its compact-JWS protected header (`{"kid":"key-<n>","alg":"HS384"}`, RFC 7515 §4) appended at the TAIL. The recorded response for this step carries the corpus' own clientSecret expectation for the fixture, `{{client_secret_basic}}`; the replayed value has to satisfy it the way the equally per-run `clientId` satisfies its own expectation in the same response (clientId passed; only clientSecret did not). Smithy consulted: `RegisterClient` operation signature (output clientId/clientSecret/clientIdIssuedAt/clientSecretExpiresAt/authorizationEndpoint/tokenEndpoint), shapes `ClientSecret` and `ClientId` (string, no constraints), and `CreateToken`'s examples.

Emulator: answers 200 and returns a 137-character secret built as base64url(16-byte nonce ‖ 48-byte HMAC-SHA384 authenticator) — 86 characters — immediately followed by the 51-character base64url of `{"kid":"key-<epoch-second-of-key-creation>","alg":"HS384"}`, with no separator. The replay reports `$.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got '<86 base64url chars>eyJraWQiOiJrZXktMTc5NzkwODQ2MCIsImFsZyI6IkhTMzg0In0')`. The tail header and the `HS384` alg are right; what the recording does not accept is the value as a whole. Two candidate properties of it, labelled as such — Hypothesis: (a) the opaque body ahead of the header is far shorter than the vended secret the model example stands in for with the literal `VERYLONGSECRET`, and (b) the header's `kid` is `key-` plus the epoch second the emulator minted its in-process key at, so it names the process' own start instant rather than a service key id of the recorded shape. Neither the model nor the recording states a length or a `kid` rule, so the requirement is only that the vended value be of the recorded clientSecret form; which of those two properties fails the recorded expectation is for the fix to settle by re-replaying the fixture.

Why: a client persists the registration pair and presents it back on `CreateToken`/`CreateTokenWithIAM`, and tooling that reads a persisted IAM Identity Center registration (the SSO credential cache, an SDK's token provider, a test asserting the credential it was vended) recognises a client secret by this form. A secret the emulator mints in a different form round-trips inside the emulator — `CreateToken` authenticates it, which is why the rest of the corpus passes — but anything that validates, re-serialises through a length-bounded field, or asserts the vended credential against what AWS returns sees a value AWS would never have issued, and the divergence surfaces only outside the emulator.

Fix: the registration credential minter in this service's state, not the operation handler — the handler already delegates both members to the store (`store.mint_client_credentials(&region, now)`), and the secret's form is decided entirely in the client-credential module beside its reader, so the minter and the `client_secret_protected_header` reader must be changed together so what is minted and what the form is said to be stay in step.

Traces: `sso-oidc-register-public-client-basic#task#1` (the only affected step; affected_count 1). No open issue covers this operation — a search of the open issues for `RegisterClient` and for `oidc` returns none that names this service's registration surface (the open OIDC-flavoured issues are cognito-idp, eks and amplifygen3 identity-provider issues, which are other services' OIDC configuration, not IAM Identity Center OIDC's `RegisterClient`).

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 4 fixtures replayed, 6 steps, 5 passed, 1 mismatched, score 83.3%, divergence_count 1, bootstrap_signal false.

Divergence cluster (verbatim):
  fixture_id: sso-oidc-register-public-client-basic
  step_key: task#1 (index 1)
  service: oidc, operation: RegisterClient, verdict: mismatch
  expected_status: 200, actual_status: 200
  detail: $.clientSecret: value_mismatch (expected '{{client_secret_basic}}', got 'PXRqH3BIdj7XNuTZQrFyuwyJaDe9Ums3u--70Ph8299AZUwIRUuTotvxdsfMgzTJ-4qlWkuDJfHeTY99gnSSRweyJraWQiOiJrZXktMTc5NzkwODQ2MCIsImFsZyI6IkhTMzg0In0')
  divergence_key: service=oidc|RegisterClient|status=200->200|keys=$.clientSecret
  affected: [sso-oidc-register-public-client-basic#task#1], affected_count 1
  stub_path: (empty), owned_by: (empty)

Expected (AWS, recorded + model): a 200 whose clientSecret satisfies the fixture's recorded clientSecret expectation — the long opaque body plus tail base64url protected header the model's CreateToken examples show (`VERYLONGSECRETeyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0`). Fixed part of that form: the base64url protected header at the tail carrying `kid` then `alg`, with alg `HS384`. Variable parts: the opaque body (per registration) and the `kid` value (the service's key id) — neither recording's literal body or kid is a requirement.

Actual (emulator): 200 with clientSecret = 86 chars of base64url(nonce‖HMAC-SHA384) + 51 chars of base64url({"kid":"key-<epoch>","alg":"HS384"}) = 137 chars, which the recorded expectation rejects. The quoted 137-char value above is ONE run's draw: its nonce, MAC and the `key-1797908460` epoch are per-run and are not themselves the requirement.

Source of the emulator behaviour (citations only): services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/register_client.rs:370 (handler delegates to `store.mint_client_credentials`) and services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs:197-233 (`mint_secret`/`draw_secret` build base64url(nonce‖authenticator) followed by base64url(protected_header); `CLIENT_SECRET_NONCE_BYTES` 16, `CLIENT_SECRET_AUTHENTICATOR_BYTES` 48, kid = `key-` + epoch seconds of key creation).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout (the :33159 data listener answers and /__admin/health returns 200).
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus with no arguments).
3. Fixture sso-oidc-register-public-client-basic, step task#1: POST /client/register against the oidc (SSO OIDC) endpoint with the fixture's RegisterClient body (clientType "public", a clientName).
4. The emulator answers HTTP 200 with a well-formed RegisterClient body; compare $.clientSecret against the fixture's recorded clientSecret expectation.
5. Observe the only diverging member: $.clientSecret -> value_mismatch (expected '{{client_secret_basic}}'), while status (200) and every other response member match. Re-replay the same fixture/step to confirm a fix.
