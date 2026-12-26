Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-oidc.create-token-with-iam-unsupported-grant-type-rejected
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: sso-oidc|CreateTokenWithIAM|InvalidRequestException
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 222f654cb267f6ee7bee2602815d7f2a3b57a2ef

# CreateTokenWithIAM answers an unsupported grantType (device_code) with InvalidRequestException (400) instead of AWS's InvalidClientException (401) "Invalid client provided"

> _Note: this issue was identified against the code base at commit `222f654cb267f6ee7bee2602815d7f2a3b57a2ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTokenWithIAM

## Description
REOPENS 20261225T040929Z-sso-oidc-createtokenwithiam-error-response.md: its fix left the call refused.

Cause 1 of 1: CreateTokenWithIAM classifies a grantType it does not serve as a malformed request instead of as an unauthenticated client.

AWS: CreateTokenWithIAM refuses a grantType outside the grants it serves — concretely `urn:ietf:params:oauth:grant-type:device_code`, which is CreateToken's grant and whose deviceCode this request shape does not model — with HTTP 401, error code `InvalidClientException`, error_description `Invalid client provided`. That message is entirely fixed text for this error class: it has no variable part taken from the request or from state, and in particular it does not echo the clientId. The refusal is decided before any client record is read: the recording presents a clientId that is a well-formed but nonexistent application ARN (`arn:aws:sso::<account>:application/ssoins-<id>/apl-<id>`) and still gets this class. The contrast in the same recording fixes the ordering: the SAME nonexistent application ARN under a grant the operation DOES serve (`refresh_token`, with an unknown refreshToken) reaches grant lookup and yields HTTP 400 `InvalidGrantException` / `Invalid refresh token provided` — so an unserved grant shape is turned away as an unusable client BEFORE grant lookup, while a served grant shape proceeds to it. Smithy: CreateTokenWithIAM declares both `InvalidClientException` (httpError 401) and `InvalidRequestException` (httpError 400) among its errors, and `CreateTokenWithIAMRequest` models no `clientSecret`; the model does not state which class covers an unserved grantType, so the class, status and message above are recorded behavior only.

Emulator: the grant dispatch in src/ops/create_token_with_iam.rs matches the four grants it serves and sends every other value down a `_` arm that builds `invalid_request(DESCRIPTION_INVALID_REQUEST)`, so the device_code grant comes back as HTTP 400 with error code `InvalidRequestException` instead of HTTP 401 `InvalidClientException` / `Invalid client provided`. The refresh_token contrast leg already matches AWS (`InvalidGrantException` / `Invalid refresh token provided`), so the divergence is confined to the unserved-grant arm. This is a regression introduced by the fix for 20261225T040929Z-sso-oidc-createtokenwithiam-error-response.md, which reasoned from the model's prose that the request was malformed and moved this arm off InvalidClientException; the recorded service does use InvalidClientException here, so that issue's prescription was wrong and the open issue 20261224T134424Z-sso-oidc-createtoken-error-response.md, which prescribes UnsupportedGrantTypeException for the same arm, is wrong in the same way and must not be applied to CreateTokenWithIAM. (It remains correct that CreateToken answers its own unserved grantType with InvalidRequestException — the two siblings genuinely differ, and that difference is the recorded behavior, not a defect to reconcile.)

Why: a client that catches InvalidClientException to distinguish "this endpoint will not authenticate you as a client at all" from "your request body was malformed" mis-routes this refusal. The HTTP status also flips from 401 to 400, so retry/credential-refresh logic keyed on 401 never fires, and an SDK error handler matching on the modeled InvalidClientException shape falls through to a generic branch. The error_description text also changes, breaking any assertion on the fixed per-class text this crate otherwise reproduces.

Fix: the grant-dispatch arm for unserved grantType values in the CreateTokenWithIAM handler — the fallthrough arm of the grantType match must build the InvalidClientException (401) response with the fixed description, not the InvalidRequestException one. The pinned test that encodes the 400 answer for this arm has to move with it.

Traces: sso-oidc.create-token-with-iam-unsupported-grant-type-rejected.

## Evidence
Failing check: sso-oidc.create-token-with-iam-unsupported-grant-type-rejected (mismatch).

    AssertionError: expected InvalidClientException, got 'InvalidRequestException'
    check_sso_oidc_create_token_with_iam_unsupported_grant_type_rejected.py, line 29

Expected (AWS, as recorded) for CreateTokenWithIAM with grantType="urn:ietf:params:oauth:grant-type:device_code" and a nonexistent application ARN as clientId:
  HTTP 401
  Error.Code    = InvalidClientException
  Error.Message = "Invalid client provided"   (fixed text for the class; no request- or state-derived part)

Actual (emulator):
  HTTP 400
  Error.Code    = InvalidRequestException

Contrast leg in the same check, which PASSES and pins the ordering — same nonexistent application ARN, grantType="refresh_token", unknown refreshToken:
  HTTP 400, Error.Code = InvalidGrantException, Error.Message = "Invalid refresh token provided"
(so a served grant reaches grant lookup; an unserved grant is refused as an invalid client first).

Positive control in the same check (RegisterClient returns a clientId) passes, so credential plumbing and routing are fine; only the grant-dispatch classification diverges.

Smithy (services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json): CreateTokenWithIAM errors include InvalidClientException (httpError 401), InvalidRequestException (httpError 400), InvalidGrantException (httpError 400), UnsupportedGrantTypeException (httpError 400); input has no clientSecret member; http = POST /token?aws_iam=t.

Emulator source: services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token_with_iam.rs:438-451 — the `_` arm of the grantType match returns `invalid_request(st::DESCRIPTION_INVALID_REQUEST)`; the InvalidClientException builder lives at src/ops/create_token_with_iam.rs:250-256. The refresh_token arm at src/ops/create_token_with_iam.rs:392-394 produces the matching InvalidGrantException contrast.

Related filed issues: 20261225T040929Z-sso-oidc-createtokenwithiam-error-response.md (fixed — its fix moved this arm from InvalidClientException to InvalidRequestException and is what the recording contradicts) and 20261224T134424Z-sso-oidc-createtoken-error-response.md (open — prescribes UnsupportedGrantTypeException for this same arm, which the recording also contradicts for CreateTokenWithIAM).

## Steps to Reproduce
1. POST /client/register with a clientName and clientType="public" to confirm the service answers (returns a clientId).
2. POST /token?aws_iam=t with body {"clientId": "arn:aws:sso::111122223333:application/ssoins-0000000000000000/apl-0000000000000000", "grantType": "urn:ietf:params:oauth:grant-type:device_code"} — i.e. sso_oidc.create_token_with_iam(clientId=<that ARN>, grantType="urn:ietf:params:oauth:grant-type:device_code").
3. Observe the emulator answers HTTP 400 with error code InvalidRequestException. AWS answers HTTP 401 with error code InvalidClientException and error_description "Invalid client provided".
4. Contrast, to confirm the ordering is otherwise right: POST /token?aws_iam=t with the SAME clientId ARN, {"grantType": "refresh_token", "refreshToken": "<any unknown token>"} — both AWS and the emulator answer HTTP 400 InvalidGrantException / "Invalid refresh token provided", so the unserved-grant arm is the only divergence.
5. Re-replay check sso-oidc.create-token-with-iam-unsupported-grant-type-rejected to confirm the fix.
