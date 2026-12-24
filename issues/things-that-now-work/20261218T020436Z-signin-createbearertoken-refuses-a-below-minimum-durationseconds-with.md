Issue-Source: trace-sweep-divergence
Issue-Trace: signin-bearer-token-minimum-lifetime-introspected
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: signin-bearer-token-minimum-lifetime-introspected
Issue-Shape-Id: com.amazonaws.signin#Signin
Issue-Key: signin|CreateBearerToken|4xx->4xx|$.error
Issue-Key: signin|CreateBearerToken|4xx->4xx|$.error_description
Issue-Key: signin|CreateBearerToken|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.signin#Signin
Issue-Trace-Services: com.amazonaws.signin#Signin
Issue-Commit: 3321d0783e287e3bf1f6186d7da3ebc354f9b1fb

# signin CreateBearerToken refuses a below-minimum durationSeconds with the generic AWS validation envelope instead of the /v1/token OAuth 2.0 error object

> _Note: this issue was identified against the code base at commit `3321d0783e287e3bf1f6186d7da3ebc354f9b1fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBearerToken

## Description
One cause. `CreateBearerToken` is the bearer form of Sign-In's OAuth 2.0 token endpoint (`POST /v1/token?x-amz-token-request-type=bearer`), but its pre-handler refusals are not rendered in that endpoint's error vocabulary: a request whose `durationSeconds` is below the modelled minimum comes back as the generic AWS constraint-violation envelope rather than the RFC 6749 §5.2 error object, so the refusal is missing the error CODE a client branches on.

Cause 1 of 1: a `durationSeconds` below the 300-second minimum is refused 400 with only a Smithy constraint message, with no `error` and no `error_description` (fixture signin-bearer-token-minimum-lifetime-introspected, step task#3).

AWS: Smithy (services/service-com-amazonaws-signin-signin/smithy-model/com-amazonaws-signin-signin.json): `CreateBearerToken` is `POST /v1/token?x-amz-token-request-type=bearer`, auth [aws.auth#sigv4]; input member `durationSeconds` (jsonName `duration`) targets `TokenDuration`, an integer `@range(min: 300)` documented "Requested token lifetime in seconds, at least 300 (5 minutes)"; the operation models `ValidationException` (`@httpError(400)`, errorKind client, "The request failed because it contains a malformed, missing, or invalid parameter") whose members `error` (target `OAuth2ErrorCode`) and `message` are BOTH `@required`. `OAuth2ErrorCode` declares the lowercase member value `invalid_request`. Recorded behaviour of this endpoint adds the unmodelled `error_description` member beside `error` and `message` — the model declares no such member, so the recording is the authority for it. The recorded refusal of a sub-minimum duration is therefore HTTP 400 with `error` = `invalid_request`, and `error_description` and `message` both carrying RFC 6749 §5.2's description of that error class, "The request is missing a required parameter, includes an invalid parameter value, or is otherwise malformed." — wholly fixed text for the class, interpolating nothing from the request (it names neither the member nor the rejected value). The emulator already holds that exact sentence as `crate::state::INVALID_REQUEST_MESSAGE` and documents it as the model's own wording for `INVALID_REQUEST` / RFC 6749 §5.2.

Emulator: the request is refused 400, but with a body carrying ONLY `message`, set to the shared AWS constraint-walk wording of the form "N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>" — in the replayed step, "1 validation error detected: Value '299' at 'durationSeconds' failed to satisfy constraint: Member must have value greater than or equal to 300". The `@required` member `error` is absent entirely (expected `invalid_request`, got none) and `error_description` is absent entirely. The status (400) and the error shape are right; only the error document is wrong.

Why: a client of an OAuth 2.0 token endpoint branches on the `error` code, not on prose — the code is what distinguishes `invalid_request` from `invalid_grant`, `unsupported_grant_type` or `invalid_client`, and `error_description` is the sentence it surfaces. The bearer grant returns neither, so an OAuth client cannot classify the failure at all, and a modelled `@required` member is missing from a response the SDK deserialises, which is not a shape `ValidationException` admits. The emulator is also internally inconsistent: the two other `/v1/token` forms (`CreateOAuth2Token`, `CreateOAuth2TokenWithIAM`) DO answer the OAuth error object, so the same endpoint refuses the same class of parameter error in two different vocabularies depending on which form was called.

Fix: the service's token-endpoint wiring and its refusal rendering, not the handler's logic. `services/service-com-amazonaws-signin-signin/src/service.rs` installs `OAuth2TokenEndpoint` (which owns the RFC 6749 §5.2 error object: `error`, `error_description`, and the same sentence as `message`) for `CreateOAuth2Token` and `CreateOAuth2TokenWithIAM` only; the bearer form of `POST /v1/token` is served straight off the generated routing table, so its pre-handler constraint refusal falls through to `override_refusal`'s shared `service_common::validation_message::aws_validation_refusal` rendering. `CreateBearerToken` must be served behind the same endpoint wrapper (or the service must otherwise render a `/v1/token` constraint refusal as the OAuth error object), so that a parameter-value violation on the bearer grant is answered as `error` = `invalid_request` with `error_description`/`message` = the invalid_request description; note the endpoint's recorded code is the LOWERCASE enum value `invalid_request`, not the `INVALID_REQUEST` that `crate::state::VALIDATION_ERROR_CODE` carries for this service's non-OAuth operations.

Traces: fixture signin-bearer-token-minimum-lifetime-introspected, step task#3 (CreateBearerToken, verdict mismatch, expected 400 / actual 400, diverging keys $.error, $.error_description, $.message).

Not covered by an open issue: the replay reports no owning issue for this step. The open signin issues 20261216T212306Z-signin-2-net-new-causes-in-the-iam (CreateBearerToken authorization and the minted token's sub/userId) and 20261102T032217Z-signin-resource-policy-and-console-authorization-operations-are-0875c7 (the host the resource-policy/console-authorization operations are addressed to) concern other defects and carry neither this fixture nor this step.

## Evidence
Wire corpus simparity-wire-aws-v1: 19/20 steps passed (95.0%), 1 mismatch, emulator up (/__admin/health 200).

Divergence (verdict mismatch, divergence_key service=signin|CreateBearerToken|status=400->400|keys=$.error,$.error_description,$.message):
  fixture_id: signin-bearer-token-minimum-lifetime-introspected
  step_key:   task#3
  service:    signin, operation CreateBearerToken
  expected_status 400, actual_status 400
  $.error:             missing — expected 'invalid_request', got None
  $.error_description: missing — expected 'The request is missing a required parameter, includes an invalid parameter value, or is otherwise malformed.', got None
  $.message:           value_mismatch — expected 'The request is missing a required parameter, includes an invalid parameter value, or is otherwise malformed.', got "1 validation error detected: Value '299' at 'durationSeconds' failed to satisfy constraint: Member must have value greater than or equal to 300"
  affected (1): signin-bearer-token-minimum-lifetime-introspected#task#3
  stub_path: none, owned_by: none

Model evidence: smithy_query(model_path="services/service-com-amazonaws-signin-signin/smithy-model/com-amazonaws-signin-signin.json", query="operation", operation="CreateBearerToken") — durationSeconds -> TokenDuration, range {min: 300}, jsonName "duration"; errors include ValidationException (httpError 400, errorKind client); http POST /v1/token?x-amz-token-request-type=bearer. query="shape", shape="ValidationException,TokenDuration,OAuth2ErrorCode" — ValidationException members error (OAuth2ErrorCode, @required) and message (@required); OAuth2ErrorCode values include the lowercase `invalid_request` and the member INVALID_REQUEST documented "The request is missing a required parameter, includes an invalid parameter value, or is otherwise malformed."

Code evidence: services/service-com-amazonaws-signin-signin/src/service.rs lines 79-99 — only CreateOAuth2Token and CreateOAuth2TokenWithIAM are wrapped in OAuth2TokenEndpoint; CreateBearerToken is not, so it is served by the generated table. Lines 142-159 — override_refusal returns service_common::validation_message::aws_validation_refusal(refusal), the shared AWS "N validation error(s) detected:" envelope, which carries no `error`/`error_description`. services/service-com-amazonaws-signin-signin/src/service/oauth2_token_endpoint.rs lines 3-31 and 102-138 — the wrapper that does state the RFC 6749 §5.2 error object (`error`, `error_description`, same sentence as `message`) at REFUSED_STATUS 400 under x-amzn-errortype ValidationException. services/service-com-amazonaws-signin-signin/src/state.rs lines 118-126 (INVALID_REQUEST_MESSAGE is exactly the expected sentence), line 81 (VALIDATION_ERROR_CODE = "INVALID_REQUEST", the uppercase form), lines 1192-1198 (validation_failed builds error+message). services/service-com-amazonaws-signin-signin/src/ops/create_bearer_token.rs lines 163-194 — the handler never sees a sub-minimum duration; it only checks the upper ceiling, so the minimum is enforced by the generic constraint walk ahead of it.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1 and observe the single mismatch: fixture signin-bearer-token-minimum-lifetime-introspected, step task#3.
3. By hand: POST to the signin endpoint `/v1/token?x-amz-token-request-type=bearer` with SigV4 and body {"grant_type":"client_credentials","resource":"ecr.amazonaws.com","duration":299} — i.e. CreateBearerToken with a durationSeconds below the modelled minimum of 300.
4. Observed: HTTP 400 with body {"message":"1 validation error detected: Value '299' at 'durationSeconds' failed to satisfy constraint: Member must have value greater than or equal to 300"} — no `error`, no `error_description`.
5. Expected: HTTP 400 with `error` = "invalid_request" and `error_description` and `message` both = "The request is missing a required parameter, includes an invalid parameter value, or is otherwise malformed."
6. Contrast with the same class of parameter error on `POST /v1/token` and `POST /v1/token?x-amz-client-auth-method=iam` (CreateOAuth2Token / CreateOAuth2TokenWithIAM), which do answer the OAuth 2.0 error object — the bearer form is the one that does not.
