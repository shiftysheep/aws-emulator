Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-oidc.create-token-unsupported-grant-type-rejected sso-oidc.create-token-unsupported-urn-grant-types-rejected sso-oidc.register-client-accepts-grant-types-token-endpoint-refuses sso-oidc.register-client-password-grant-registers-without-start-url sso-oidc.create-token-with-iam-unsupported-grant-type-rejected sso-oidc.create-token-authorization-code-grant-refused-for-default-client sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted sso-oidc.create-token-with-iam-forged-signature-rejected sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected sso-oidc.create-token-with-iam-unissued-credentials-rejected sso-oidc.create-token-with-iam-refresh-grant-renews-access-token sso-oidc.create-token-with-iam-refresh-token-at-sibling-application-rejected sso-oidc.create-token-with-iam-refresh-token-issued-only-with-refresh-grant sso-oidc.create-token-with-iam-jwt-bearer-assertion-replay-rejected sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup sso-oidc.register-client-empty-client-type-rejected sso-oidc.start-device-authorization-malformed-start-url-rejected
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: sso-oidc|CreateToken|UnsupportedGrantTypeException
Issue-Key: sso-oidc.create-token-unsupported-urn-grant-types-rejected|run#9|AssertionError|assert got == _GRANT_REFUSED, f"grantType {grant!r} answered {got!r}, expected {_GRANT_REFUSED!r}"
Issue-Key: sso-oidc.register-client-accepts-grant-types-token-endpoint-refuses|run#7|AssertionError|assert got == _REFUSED_GRANT, (
Issue-Key: sso-oidc.register-client-password-grant-registers-without-start-url|run#13|AssertionError|assert password == ("InvalidRequestException", "Invalid request"), (
Issue-Key: sso-oidc|CreateTokenWithIAM|UnsupportedGrantTypeException
Issue-Key: sso-oidc.create-token-authorization-code-grant-refused-for-default-client|run#10|AssertionError|assert got == ("InvalidRequestException", "Invalid request"), (
Issue-Key: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted|run#14|AssertionError|assert unsigned == grant_refused, (
Issue-Key: sso-oidc.create-token-with-iam-forged-signature-rejected|run#11|AssertionError|assert control == grant_refused, (
Issue-Key: sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected|run#11|AssertionError|assert control == grant_refused, (
Issue-Key: sso-oidc.create-token-with-iam-unissued-credentials-rejected|run#11|AssertionError|assert control == grant_refused, (
Issue-Key: sso-oidc.create-token-with-iam-refresh-grant-renews-access-token|_opaque#8|AssertionError|assert isinstance(value, str) and re.fullmatch(r"\S+", value), f"{what} is not a non-empty token string"
Issue-Key: sso-oidc.create-token-with-iam-refresh-token-at-sibling-application-rejected|_opaque#9|AssertionError|assert isinstance(value, str) and re.fullmatch(r"\S+", value), f"{what} is not a non-empty token string"
Issue-Key: sso-oidc.create-token-with-iam-refresh-token-issued-only-with-refresh-grant|_opaque#32|AssertionError|assert isinstance(value, str) and re.fullmatch(r"\S+", value), f"{what} is not a non-empty token string"
Issue-Key: sso-oidc|CreateTokenWithIAM|InvalidGrantException
Issue-Key: sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup|run#12|AssertionError|assert got == lookup, f"unsigned request with an unissued refresh token answered {got!r}"
Issue-Key: sso-oidc|RegisterClient|InvalidClientMetadataException
Issue-Key: sso-oidc.start-device-authorization-malformed-start-url-rejected|run#8|AssertionError|assert malformed == ("InvalidRequestException", "Invalid start url provided"), (
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# sso-oidc: 9 net-new causes — the unserved-grantType arms regress to UnsupportedGrantTypeException, error bodies carry an extra __type, CreateTokenWithIAM mints no refreshToken, and five more refusal/validation divergences

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateToken

## Description
REOPENS 20261030T071719Z-sso-oidc-createtoken-answers-an-out-of-enum.md: its fix left the call refused.

Nine net-new root causes in the sso-oidc crate. All nine must be closed before this issue is submitted.

=== Cause 1 of 9: CreateToken answers a grantType it does not serve with UnsupportedGrantTypeException / "Invalid grant type provided" instead of InvalidRequestException / "Invalid request" ===
Failing checks: sso-oidc.create-token-unsupported-grant-type-rejected, sso-oidc.create-token-unsupported-urn-grant-types-rejected, sso-oidc.register-client-accepts-grant-types-token-endpoint-refuses, sso-oidc.register-client-password-grant-registers-without-start-url.
AWS: CreateToken matches grantType EXACTLY against the three grants it serves (refresh_token, urn:ietf:params:oauth:grant-type:device_code, authorization_code) and refuses every other value — including client_credentials, password, an undefined vendor string, urn:ietf:params:oauth:grant-type:jwt-bearer, urn:ietf:params:oauth:grant-type:token-exchange, the device-code URN with a trailing character, and the upper-case spelling REFRESH_TOKEN — with HTTP 400, error code InvalidRequestException and the error_description "Invalid request". That message is entirely fixed text for this error class: it has no part taken from the request or from state, and in particular it never echoes the offending grantType. The refusal does not depend on what the client was registered with: a client registered via RegisterClient with grantTypes [password, client_credentials, device_code URN] gets this same refusal for password and for client_credentials, while the device-code URN listed beside them clears grant-type validation and reaches device-code lookup (HTTP 400 InvalidGrantException / "Invalid device code provided"). Smithy (services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json): CreateToken declares BOTH InvalidRequestException (httpError 400) and UnsupportedGrantTypeException (httpError 400) among its errors, so the model does not decide which class covers an unserved grantType — the class, status and message above are recorded behavior only.
Emulator: the fallthrough arm of the grantType match now builds UnsupportedGrantTypeException with error_description "Invalid grant type provided", so client_credentials, password, an undefined grant, the jwt-bearer URN, the token-exchange URN, the suffixed device-code URN and REFRESH_TOKEN all come back with error code "UnsupportedGrantTypeException" and the message "Invalid grant type provided". This is a regression: the fixed issue 20261030T071719Z-sso-oidc-createtoken-answers-an-out-of-enum.md recorded exactly this divergence and its fix moved the arm onto InvalidRequestException; the still-open static issue 20261228T171607Z-sso-oidc-createtoken-error-response.md then argued from the model's prose that the modelled UnsupportedGrantTypeException should be raised here, and applying it has put the arm back where the recording contradicts it. 20261228T171607Z's prescription is wrong for CreateToken and must not be re-applied.
Why: a client that switches on the error type to tell "this request is malformed" from an unsupported-grant condition mis-routes the refusal, and the OAuth `error` code in the body flips from invalid_request to unsupported_grant_type. Any SDK handler or retry policy keyed on the modelled InvalidRequestException shape falls through to a generic branch, and assertions on the fixed per-class text ("Invalid request") fail.
Fix: the grantType dispatch in the CreateToken handler (its `_` fallthrough arm) must build the InvalidRequestException (400) response with the fixed description "Invalid request". Any pinned test that encodes the UnsupportedGrantTypeException answer for this arm moves with it.

=== Cause 2 of 9: CreateTokenWithIAM answers a grantType it does not serve with UnsupportedGrantTypeException instead of InvalidClientException (401) / "Invalid client provided" ===
Failing check: sso-oidc.create-token-with-iam-unsupported-grant-type-rejected.
AWS: CreateTokenWithIAM turns away a grantType outside the grants it serves — concretely urn:ietf:params:oauth:grant-type:device_code, CreateToken's grant, whose deviceCode this request shape does not even model — as an unusable client: HTTP 401, error code InvalidClientException, error_description "Invalid client provided". That text is fixed for the class and carries no request- or state-derived part. The refusal is decided BEFORE any client record is read: a well-formed but nonexistent application ARN (arn:aws:sso::<account>:application/ssoins-<16>/apl-<16>) still gets this class, while the SAME ARN under a grant the operation does serve (refresh_token with an unknown refreshToken) reaches grant lookup and yields HTTP 400 InvalidGrantException / "Invalid refresh token provided". Smithy: CreateTokenWithIAM declares InvalidClientException (httpError 401), InvalidRequestException (400) and UnsupportedGrantTypeException (400); the model does not state which covers an unserved grantType, so this is recorded behavior only.
Emulator: the unserved-grant fallthrough of the CreateTokenWithIAM grant dispatch now answers error code "UnsupportedGrantTypeException" with error_description "Invalid grant type provided" (HTTP 400). The refresh_token contrast leg in the same check already matches AWS, so the divergence is confined to that arm. The open issue 20261226T062636Z-sso-oidc-createtokenwithiam-answers-an-unsupported-granttype-device-code-with.md describes this same arm but records the previous answer (InvalidRequestException, 400); the arm has since moved again and now answers UnsupportedGrantTypeException, so that issue no longer states what the emulator does. The fixed issues 20261029T184601Z-sso-oidc-the-modeled-unsupportedgranttypeexception-is-raised-where.md and 20261228T033056Z-sso-oidc-createtokenwithiam-error-response--r2.md have pushed this arm back and forth between the two classes; the recording is unambiguous that it is InvalidClientException / 401 / "Invalid client provided".
Why: the HTTP status flips from 401 to 400, so credential-refresh and retry logic keyed on 401 never fires, and a client distinguishing "this endpoint will not authenticate you as a client at all" from an unsupported-grant condition mis-routes the refusal.
Fix: the `_` arm of the grantType match in the CreateTokenWithIAM handler must build the InvalidClientException (401) response with the fixed description "Invalid client provided". Note that CreateToken and CreateTokenWithIAM genuinely differ here (Cause 1 vs Cause 2) — that difference is recorded behavior, not an inconsistency to reconcile.

=== Cause 3 of 9: CreateToken performs an authorization-code lookup for the authorization_code grant where AWS refuses the grant outright ===
Failing check: sso-oidc.create-token-authorization-code-grant-refused-for-default-client.
AWS: a CreateToken request carrying grantType "authorization_code" together with code, redirectUri and an RFC 7636 codeVerifier is refused HTTP 400, error code InvalidRequestException, error_description "Invalid request" — for EVERY client: one registered without grantTypes presenting its own clientSecret, the same client presenting a malformed secret, and a clientId that was never registered at all. The message is fixed text for the class, with no part from the request. The same credentials are not broken: a device_code grant from them reaches device-code lookup (HTTP 400 InvalidGrantException / "Invalid device code provided"), which pins that the authorization_code refusal is decided before client-credential and code lookup.
Emulator: the authorization_code arm runs a code lookup first and answers error code "InvalidGrantException" with error_description "Invalid authorization code provided", i.e. it reports the code as unknown rather than the grant as unusable for this client.
Why: a client cannot distinguish "this authorization code expired or was already redeemed, retry the flow" from "this endpoint does not serve the authorization_code grant to you"; the first is retryable by re-running the browser leg, the second is not. Both the error code and the error_description diverge.
Fix: the authorization_code branch of the CreateToken handler's grant dispatch and its ordering relative to client-credential and code resolution.

=== Cause 4 of 9: every sso-oidc error body carries an extra `__type` member that AWS's body does not ===
Failing checks: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted, sso-oidc.create-token-with-iam-forged-signature-rejected, sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected, sso-oidc.create-token-with-iam-unissued-credentials-rejected.
AWS: an sso-oidc error response names its shape in the x-amzn-ErrorType response header and its JSON body holds ONLY the members the error shape models — for the token endpoint that is {"error": "<oauth code>", "error_description": "<fixed per-class text>"}. For an unknown device code the body is exactly {"error": "invalid_grant", "error_description": "Invalid device code provided"}; for an unknown refresh token exactly {"error": "invalid_grant", "error_description": "Invalid refresh token provided"}. There is no `__type` member in the body. Recorded behavior only (the model fixes the members of the error shapes, not the presence of a protocol `__type` discriminator).
Emulator: the serializer adds a `__type` key naming the exception, so the same refusals come back as {"__type": "InvalidGrantException", "error": "invalid_grant", "error_description": "Invalid device code provided"} and {"__type": "InvalidGrantException", "error": "invalid_grant", "error_description": "Invalid refresh token provided"}. The status (400) and the x-amzn-ErrorType header are correct; only the body has the extra member.
Why: a client that parses the token endpoint's body as an OAuth 2.0 error object (RFC 6749 §5.2) — which is what this endpoint serves and what the SSO OIDC reference documents — sees an unmodelled field, and any consumer doing strict/exhaustive decoding of the body rejects the response. Because these four checks stop at their first leg, the later legs they carry (403 InvalidSignatureException with the fixed message "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details." for a zeroed signature, and 403 InvalidSignatureException with "Credential should be scoped to correct service: 'awsssooidc'. " for a signature scoped to the 'sso' signing name) were never exercised and remain unverified.
Fix: the error serializer shared by the sso-oidc operations — the token-endpoint error body must be serialized from the error shape's modelled members alone, with the shape name carried in x-amzn-ErrorType.

=== Cause 5 of 9: a CreateTokenWithIAM jwt-bearer exchange never returns a refreshToken, even for an application holding the refresh_token grant ===
Failing checks: sso-oidc.create-token-with-iam-refresh-grant-renews-access-token, sso-oidc.create-token-with-iam-refresh-token-at-sibling-application-rejected, sso-oidc.create-token-with-iam-refresh-token-issued-only-with-refresh-grant.
AWS: when a customer-managed application has had PutApplicationGrant(GrantType="refresh_token", Grant={"RefreshToken": {}}) applied, a successful CreateTokenWithIAM jwt-bearer exchange at that application returns a refreshToken alongside accessToken and idToken — an opaque, whitespace-free token string distinct from the accessToken — and that refreshToken is redeemable at the SAME application with grantType refresh_token for a new accessToken and idToken naming the same directory user, with the same expiresIn and the same scope set. An application WITHOUT that grant returns no refreshToken member at all (that leg passes today, so the grant-conditional half is right). Smithy: CreateTokenWithIAMResponse models refreshToken (target RefreshToken, sensitive); the model does not state when it is populated, so the grant-conditional rule above is recorded behavior only.
Emulator: the jwt-bearer exchange returns {accessToken, awsAdditionalDetails, expiresIn, idToken, issuedTokenType, scope, tokenType} and NO refreshToken, for the application with the refresh_token grant as well as the one without it, even though GetApplicationGrant reads the grant back with "RefreshToken" present. The refresh grant is therefore unreachable for anything an exchange issued.
Why: no client can complete the documented IAM token flow — mint once by assertion, then renew without a new assertion — so every renewal forces a fresh sign-in; the per-application binding of a refresh token (a sibling application must refuse another application's refresh token with InvalidGrantException / "Invalid refresh token provided") can never be exercised at all.
Fix: the jwt-bearer branch of the CreateTokenWithIAM handler and the token state it writes — it must mint and store a refresh token bound to the issuing application whenever that application holds the refresh_token grant, and populate the response member.

=== Cause 6 of 9: replaying an already-redeemed jwt-bearer assertion is reported as an invalid assertion, not as a redeemed one ===
Failing check: sso-oidc.create-token-with-iam-jwt-bearer-assertion-replay-rejected.
AWS: a jwt-bearer assertion that has already been exchanged once at an application is refused on a second presentation at that application with error code InvalidGrantException and error_description "JWT is already redeemed" — fixed text for this condition, with no part taken from the assertion. A freshly minted assertion for the same user is still exchanged afterwards. Recorded behavior only (the model does not enumerate InvalidGrantException's conditions).
Emulator: the replay is refused InvalidGrantException with error_description "Invalid assertion provided", i.e. the generic unparseable/untrusted-assertion text, so single-use enforcement is indistinguishable from a bad assertion.
Why: a client retrying an exchange after a network timeout cannot tell "your first attempt already succeeded, stop retrying and use that token" from "your assertion is unusable, re-authenticate", and takes the wrong recovery path. The error code is right; the message is the whole divergence.
Fix: the assertion-replay check in the CreateTokenWithIAM jwt-bearer branch must build InvalidGrantException with the "JWT is already redeemed" description, distinct from the invalid-assertion description.

=== Cause 7 of 9: an unsigned CreateTokenWithIAM request is refused 403 AccessDenied "Sign the request with the emulator credentials" instead of being judged on its grant ===
Failing check: sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup.
AWS: a CreateTokenWithIAM refresh_token request sent with NO SigV4 signature is judged on its grant exactly as the signed one: an unissued refreshToken is HTTP 400 InvalidGrantException / "Invalid refresh token provided", and an absent refreshToken is HTTP 400 InvalidRequestException / "Refresh token is required" (both messages fixed text for their class; the member name "Refresh token" comes from the modelled input member). It is never a missing-authentication refusal. The signed legs of the same check pass, so only the unsigned path diverges. Recorded behavior only.
Emulator: the unsigned request is turned away before the handler with HTTP 403, error code "AccessDenied" and the message "Sign the request with the emulator credentials" — an emulator-authored message and an error code sso-oidc does not model at all. Note the raw-HTTP POST to /token with no Authorization header IS admitted, so the refusal is specific to the aws_iam=t route.
Why: a caller exercising the IAM token endpoint anonymously gets a 403 with a non-AWS error code and emulator prose instead of the grant verdict, and no client error handler can match it.
Fix: the auth gate in front of the CreateTokenWithIAM route — the operation must reach its handler unsigned and answer from grant validation; the emulator-authored "Sign the request..." message must not be served for it.

=== Cause 8 of 9: RegisterClient matches clientType case-sensitively where AWS matches it case-insensitively ===
Failing check: sso-oidc.register-client-empty-client-type-rejected.
AWS: RegisterClient resolves clientType without regard to case — "PUBLIC" and "Public" each register a distinct client whose clientId/clientSecret CreateToken then accepts as far as device-code lookup (HTTP 400 InvalidGrantException / "Invalid device code provided"). Only an EMPTY clientType is refused, as InvalidClientMetadataException / "Invalid client type provided" (that leg passes today). Smithy: RegisterClientRequest$clientType targets ClientType, a plain required string with no enum constraint, and RegisterClient declares InvalidClientMetadataException (httpError 400); the case-insensitive matching is recorded behavior only.
Emulator: RegisterClient with clientType="PUBLIC" raises InvalidClientMetadataException "Invalid client type provided" — the refusal reserved for an unusable client type — so only the exact lower-case spelling registers.
Why: a client that spells the type "Public" cannot register at all and gets the same refusal as one that sent nothing, which makes a legitimate registration look like a malformed one.
Fix: the clientType comparison in the RegisterClient handler's validation.

=== Cause 9 of 9: StartDeviceAuthorization answers a malformed startUrl with the generic "Invalid request" instead of "Invalid start url provided" ===
Failing check: sso-oidc.start-device-authorization-malformed-start-url-rejected.
AWS: StartDeviceAuthorization distinguishes a startUrl that is not a URL at all from a well-formed one that names no instance. A startUrl that is not a URL is HTTP 400 InvalidRequestException with error_description "Invalid start url provided" — fixed text for that condition, naming no value from the request. A syntactically valid startUrl that resolves to no Identity Center instance (e.g. https://d-0000000000.awsapps.com/start) is HTTP 400 InvalidRequestException with the generic "Invalid request"; that contrast leg passes today, so the two conditions must stay distinguishable. Smithy: StartDeviceAuthorizationRequest$startUrl is a required URI and the operation declares InvalidRequestException (httpError 400); the per-condition descriptions are recorded behavior only.
Emulator: a startUrl of "sim2real-not-a-url" is refused InvalidRequestException with error_description "Invalid request", collapsing the malformed-URL condition into the unresolved-instance one.
Why: a CLI or SDK cannot tell the user "the start URL you typed is not a URL" from "that start URL names no SSO instance" — the first is a local typo, the second needs a different portal. The error code and status are right; the message is the divergence.
Fix: the startUrl validation in the StartDeviceAuthorization handler must emit its own description before instance resolution.

Traces: see trace_ids; each cause lists its own failing check ids above.

## Evidence
Suite: simparity-behavioral-aws-v1, sso-oidc 27/44 (61%), 17 failed.

Cause 1 — expected (AWS) vs actual (emulator) for CreateToken with an unserved grantType:
  expected: HTTP 400, Error.Code=InvalidRequestException, Error.Message="Invalid request"
  actual:   Error.Code='UnsupportedGrantTypeException', Error.Message='Invalid grant type provided'
  sso-oidc.create-token-unsupported-grant-type-rejected: "AssertionError: expected InvalidRequestException, got 'UnsupportedGrantTypeException'" (grantType=client_credentials)
  sso-oidc.create-token-unsupported-urn-grant-types-rejected: "AssertionError: grantType 'urn:ietf:params:oauth:grant-type:jwt-bearer' answered ('UnsupportedGrantTypeException', 'Invalid grant type provided'), expected ('InvalidRequestException', 'Invalid request')"
  sso-oidc.register-client-accepts-grant-types-token-endpoint-refuses: "AssertionError: a 'password' grant for a client registered with it answered ('UnsupportedGrantTypeException', 'Invalid grant type provided')"
  sso-oidc.register-client-password-grant-registers-without-start-url: "AssertionError: the password grant of the client registered for it answered ('UnsupportedGrantTypeException', 'Invalid grant type provided')"
  Passing contrast in the same checks: refresh_token with an unissued token -> ('InvalidGrantException','Invalid refresh token provided'); the device-code URN with an unissued code -> ('InvalidGrantException','Invalid device code provided').

Cause 2 — CreateTokenWithIAM, grantType='urn:ietf:params:oauth:grant-type:device_code', clientId a nonexistent application ARN:
  expected: HTTP 401, Error.Code=InvalidClientException, Error.Message="Invalid client provided"
  actual:   Error.Code='UnsupportedGrantTypeException'
  sso-oidc.create-token-with-iam-unsupported-grant-type-rejected: "AssertionError: expected InvalidClientException, got 'UnsupportedGrantTypeException'"
  Passing contrast, same ARN, grantType=refresh_token with an unknown refreshToken: HTTP 400 InvalidGrantException / "Invalid refresh token provided".

Cause 3 — CreateToken, grantType='authorization_code' with code+redirectUri+codeVerifier:
  expected: ('InvalidRequestException', 'Invalid request') for a client with its own secret, with a malformed secret, and for an unregistered clientId
  actual:   ('InvalidGrantException', 'Invalid authorization code provided')
  sso-oidc.create-token-authorization-code-grant-refused-for-default-client, line 61.
  Passing contrast from the same credentials: device_code grant -> ('InvalidGrantException','Invalid device code provided').

Cause 4 — raw POST to /token (and /token?aws_iam=t), JSON error body:
  expected body: {'error': 'invalid_grant', 'error_description': 'Invalid device code provided'}
  actual body:   {'__type': 'InvalidGrantException', 'error': 'invalid_grant', 'error_description': 'Invalid device code provided'}
  sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted: "AssertionError: the unsigned request for a never-issued device code answered (400, 'InvalidGrantException', {'__type': 'InvalidGrantException', 'error': 'invalid_grant', 'error_description': 'Invalid device code provided'})"
  sso-oidc.create-token-with-iam-forged-signature-rejected: "... a correctly signed request with a never-issued refresh token answered (400, 'InvalidGrantException', {'__type': 'InvalidGrantException', 'error': 'invalid_grant', 'error_description': 'Invalid refresh token provided'})"
  sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected: "... the request scoped to 'sso-oauth' answered (400, 'InvalidGrantException', {'__type': ...})"
  sso-oidc.create-token-with-iam-unissued-credentials-rejected: "... the request signed with the caller's own credentials answered (400, 'InvalidGrantException', {'__type': ...})"
  In all four the HTTP status (400) and the x-amzn-ErrorType header (InvalidGrantException) already match; `__type` in the body is the only difference, and the checks abort before their 403 InvalidSignatureException legs.

Cause 5 — CreateTokenWithIAM jwt-bearer exchange at an application carrying PutApplicationGrant(refresh_token):
  expected: response contains refreshToken, an opaque non-whitespace token distinct from accessToken
  actual:   response keys are ['accessToken','awsAdditionalDetails','expiresIn','idToken','issuedTokenType','scope','tokenType'] — no refreshToken
  sso-oidc.create-token-with-iam-refresh-grant-renews-access-token line 238; sso-oidc.create-token-with-iam-refresh-token-at-sibling-application-rejected line 240; sso-oidc.create-token-with-iam-refresh-token-issued-only-with-refresh-grant line 253.
  Passing contrast in the third check: GetApplicationGrant(ApplicationArn, GrantType='refresh_token') reads the grant back with 'RefreshToken' present, and the application WITHOUT the grant correctly omits refreshToken.

Cause 6 — CreateTokenWithIAM, the same jwt-bearer assertion presented twice at one application:
  expected: ('InvalidGrantException', 'JWT is already redeemed')
  actual:   ('InvalidGrantException', 'Invalid assertion provided')
  sso-oidc.create-token-with-iam-jwt-bearer-assertion-replay-rejected line 251. The first exchange succeeds and its idToken sub names the directory user, so only the replay verdict diverges.

Cause 7 — CreateTokenWithIAM sent with botocore signature_version=UNSIGNED:
  expected: (400, 'InvalidGrantException', 'Invalid refresh token provided') for an unissued refreshToken, and (400, 'InvalidRequestException', 'Refresh token is required') for an absent one
  actual:   (403, 'AccessDenied', 'Sign the request with the emulator credentials')
  sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup line 56. The signed leg immediately before it passes with the expected (400, 'InvalidGrantException', 'Invalid refresh token provided').

Cause 8 — RegisterClient(clientName=..., clientType='PUBLIC'):
  expected: a successful registration returning a distinct clientId/clientSecret (and the same for 'Public')
  actual:   botocore.errorfactory.InvalidClientMetadataException: An error occurred (InvalidClientMetadataException) when calling the RegisterClient operation: Invalid client type provided
  sso-oidc.register-client-empty-client-type-rejected [error], raised at line 2207 of the check's loop over ('PUBLIC','Public'). The empty-clientType leg before it passes with ('InvalidClientMetadataException','Invalid client type provided').

Cause 9 — StartDeviceAuthorization(startUrl='sim2real-not-a-url'):
  expected: ('InvalidRequestException', 'Invalid start url provided')
  actual:   ('InvalidRequestException', 'Invalid request')
  sso-oidc.start-device-authorization-malformed-start-url-rejected line 65. The passing contrast leg: startUrl='https://d-0000000000.awsapps.com/start' -> ('InvalidRequestException','Invalid request').

Smithy model (services/service-com-amazonaws-ssooidc-awsssooidcservice/smithy-model/com-amazonaws-ssooidc-awsssooidcservice.json):
  CreateToken: POST /token, optionalAuth; errors include InvalidClientException(401), InvalidGrantException(400), InvalidRequestException(400), UnsupportedGrantTypeException(400).
  CreateTokenWithIAM: POST /token?aws_iam=t; errors include InvalidClientException(401), InvalidGrantException(400), InvalidRequestException(400), UnsupportedGrantTypeException(400); output models refreshToken, idToken, scope, issuedTokenType, awsAdditionalDetails.
  RegisterClient: POST /client/register, optionalAuth; clientType required, target ClientType (unconstrained string); errors include InvalidClientMetadataException(400).
  StartDeviceAuthorization: POST /device_authorization; startUrl required URI; errors include InvalidRequestException(400).

Related filed issues: 20261030T071719Z-sso-oidc-createtoken-answers-an-out-of-enum.md (fixed — Cause 1 is its regression), 20261228T171607Z-sso-oidc-createtoken-error-response.md (open — its prescription of UnsupportedGrantTypeException for CreateToken is what the recording contradicts), 20261226T062636Z-sso-oidc-createtokenwithiam-answers-an-unsupported-granttype-device-code-with.md (open — same arm as Cause 2 but records the earlier InvalidRequestException answer), 20261029T184601Z-sso-oidc-the-modeled-unsupportedgranttypeexception-is-raised-where.md and 20261228T033056Z-sso-oidc-createtokenwithiam-error-response--r2.md (fixed — these moved the Cause 2 arm back and forth). None of them covers Causes 3-9.

## Steps to Reproduce
Cause 1:
1. POST /client/register {clientName, clientType:"public"} -> keep clientId/clientSecret.
2. POST /token {clientId, clientSecret, grantType:"client_credentials"}. Observe UnsupportedGrantTypeException / "Invalid grant type provided"; AWS answers 400 InvalidRequestException / "Invalid request".
3. Repeat with grantType "password", "urn:ietf:params:oauth:grant-type:jwt-bearer", "urn:ietf:params:oauth:grant-type:token-exchange", "urn:ietf:params:oauth:grant-type:device_codex" and "REFRESH_TOKEN" — all must be 400 InvalidRequestException / "Invalid request".
4. Register a client with grantTypes ["password","client_credentials","urn:ietf:params:oauth:grant-type:device_code"] and repeat step 2 for password: registering the grant must not change the refusal.

Cause 2:
1. POST /token?aws_iam=t {clientId:"arn:aws:sso::111122223333:application/ssoins-0000000000000000/apl-0000000000000000", grantType:"urn:ietf:params:oauth:grant-type:device_code"}.
2. Observe UnsupportedGrantTypeException (400); AWS answers HTTP 401 InvalidClientException / "Invalid client provided".
3. Contrast with the same clientId and {grantType:"refresh_token", refreshToken:"anything"} — both agree on 400 InvalidGrantException / "Invalid refresh token provided".

Cause 3:
1. Register a public client with no grantTypes.
2. POST /token {clientId, clientSecret, grantType:"authorization_code", code:<never issued>, redirectUri:"https://example.com/callback", codeVerifier:<43-128 chars>}.
3. Observe InvalidGrantException / "Invalid authorization code provided"; AWS answers 400 InvalidRequestException / "Invalid request". Repeat with a malformed clientSecret and with a clientId never registered — all three must give the same refusal.

Cause 4:
1. Register a public client.
2. POST /token with Content-Type: application/json and no Authorization header, body {clientId, clientSecret, grantType:"urn:ietf:params:oauth:grant-type:device_code", deviceCode:<never issued>}.
3. Read the response body: it contains "__type":"InvalidGrantException" beside "error" and "error_description". AWS's body holds only {"error":"invalid_grant","error_description":"Invalid device code provided"}; the shape name belongs in x-amzn-ErrorType only.

Cause 5:
1. Create an Identity Center instance, a Cognito user pool + public app client, a matching identity-store user and an OIDC_JWT trusted token issuer.
2. CreateApplication (custom provider), PutApplicationAssignmentConfiguration(AssignmentRequired=false), PutApplicationGrant(GrantType=jwt-bearer URN, AuthorizedTokenIssuers=[issuer/audience]), PutApplicationGrant(GrantType="refresh_token", Grant={"RefreshToken":{}}), PutApplicationAuthenticationMethod(IAM actor policy allowing sso-oauth:CreateTokenWithIAM).
3. AdminInitiateAuth to get an ID token; CreateTokenWithIAM(clientId=<app ARN>, grantType=<jwt-bearer URN>, assertion=<ID token>).
4. Observe the response has no refreshToken. AWS returns one (opaque, != accessToken), redeemable at the SAME application via CreateTokenWithIAM(grantType="refresh_token", refreshToken=...) and refused at a sibling application with 400 InvalidGrantException / "Invalid refresh token provided".

Cause 6:
1. Set up as in Cause 5 and exchange an assertion once (success).
2. CreateTokenWithIAM with the SAME assertion again. Observe InvalidGrantException / "Invalid assertion provided"; AWS answers InvalidGrantException / "JWT is already redeemed".
3. A freshly minted assertion for the same user must still be exchanged.

Cause 7:
1. Build an sso-oidc client with botocore Config(signature_version=UNSIGNED).
2. create_token_with_iam(clientId="arn:aws:sso::<account>:application/ssoins-<16hex>/apl-<16hex>", grantType="refresh_token", refreshToken=<never issued>).
3. Observe (403, 'AccessDenied', 'Sign the request with the emulator credentials'); AWS answers (400, 'InvalidGrantException', 'Invalid refresh token provided'). Repeat with refreshToken omitted: AWS answers (400, 'InvalidRequestException', 'Refresh token is required').

Cause 8:
1. POST /client/register {clientName:<unique>, clientType:"PUBLIC"}.
2. Observe InvalidClientMetadataException / "Invalid client type provided"; AWS registers the client. Repeat with "Public" — it must register a client with a DIFFERENT clientId, and CreateToken with those credentials and an unissued device code must reach 400 InvalidGrantException / "Invalid device code provided".

Cause 9:
1. Register a public client.
2. POST /device_authorization {clientId, clientSecret, startUrl:"sim2real-not-a-url"}.
3. Observe InvalidRequestException / "Invalid request"; AWS answers InvalidRequestException / "Invalid start url provided".
4. Contrast with startUrl:"https://d-0000000000.awsapps.com/start" — that one is "Invalid request" in both.

Then re-replay all 17 checks listed in trace_ids.
