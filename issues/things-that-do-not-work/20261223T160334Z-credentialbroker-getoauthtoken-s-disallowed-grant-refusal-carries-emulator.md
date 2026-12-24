Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow
Issue-Shape-Id: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Key: credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow|run#19|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Trace-Services: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: d4f60929a313e80d7ca10f687f4d32fa2b8d0759

# credentialbroker: GetOAuthToken's disallowed-grant refusal carries emulator-authored wording instead of AWS's 'Grant type ... is not allowed for this credential provider. Allowed: [...]'

> _Note: this issue was identified against the code base at commit `d4f60929a313e80d7ca10f687f4d32fa2b8d0759`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOAuthToken

## Description
ONE net-new cause on the AWSTesseraDataPlane (sdkId 'CredentialBroker', restJson1), found replaying the behavioral suite. ONE cause must be closed before this issue is submitted.

Cause 1 of 1: GetOAuthToken refuses a grant type the credential provider was not created to allow with the right status (HTTP 400) and the right error code (ValidationException), but with a message the emulator authored itself — it states only the rejected grant and never names the grants the provider DOES allow.
  AWS: Smithy: GetOAuthToken, POST /oauth2/token, success 200; errors include ValidationException (HTTP 400). GetOAuthTokenRequest.grantType -> GrantType (required, enum AUTHORIZATION_CODE | CLIENT_CREDENTIALS | JWT_AUTHORIZATION_GRANT | TOKEN_EXCHANGE), documented as "How the token is obtained. Must be one of the grant types the provider allows; a grant the provider does not allow is rejected." The operation doc repeats "The grant type you name must be one the provider allows." Recorded behavior only for the refusal text: AWS answers HTTP 400 ValidationException with the message "Grant type '<grantType>' is not allowed for this credential provider. Allowed: [<allowedGrantTypes>]". Fixed text: "Grant type '", "' is not allowed for this credential provider. Allowed: [", "]" — including the single quotes around the rejected grant and the square brackets around the allowed set. Variable parts: <grantType> is taken verbatim from the request's grantType member, and <allowedGrantTypes> is taken from the provider's state (the allowedGrantTypes the provider was created with), rendered as a comma-separated list inside the brackets. TOKEN_EXCHANGE / CLIENT_CREDENTIALS in the recorded run are one provider's values filling that template, not part of it.
  Emulator: answers HTTP 400 ValidationException with reason GRANT_TYPE_NOT_ALLOWED and message "Grant type not allowed: TOKEN_EXCHANGE" — a different sentence entirely: a "Grant type not allowed: " prefix with the bare grant appended, no quoting of the value, and no "Allowed: [...]" clause naming what the provider does permit. The replay reports: a grant type the provider does not allow gave ('ValidationException', 'Grant type not allowed: TOKEN_EXCHANGE').
  Why: the error message is part of the API contract. A client (or operator reading a log) that relies on AWS's refusal gets neither the recognizable sentence nor the actionable half of it — the list of grants the provider actually allows — so it cannot tell the caller which grant to retry with and must re-read the provider through the control plane to recover information the refusal was supposed to carry. Tests and tooling that match AWS's wording fail on an otherwise correctly classified refusal.
  Fix: the shared refusal-wording helper in the data-plane crate's state module that the GetOAuthToken handler calls for this condition — it must render AWS's sentence and must be given the provider's allowed grant set (today it receives only the rejected grant, so it cannot name the allowed ones); the handler's disallowed-grant branch must pass the provider's allowedGrantTypes through. Status 400, code ValidationException and reason GRANT_TYPE_NOT_ALLOWED are already correct and must not change.
  Traces: credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow.

Note on neighboring open issues: 20261217T105943Z-credentialbroker-the-data-plane-cannot-resolve-a-control.md covers GetApiKey provider resolution and two CompleteOAuthSessionBinding refusal divergences on this same plane; it does not mention GetOAuthToken's grant-type refusal, so this cause is net-new and not covered by it.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (2/3 passed; the credentialbroker check below is the mismatch).

Check credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow, assertion at check line 269:
  assert refused == ('ValidationException', "Grant type 'TOKEN_EXCHANGE' is not allowed for this credential provider. Allowed: [CLIENT_CREDENTIALS]")
  AssertionError: a grant type the provider does not allow gave ('ValidationException', 'Grant type not allowed: TOKEN_EXCHANGE')

So for a provider created with allowedGrantTypes = [CLIENT_CREDENTIALS] and a GetOAuthToken naming grantType TOKEN_EXCHANGE:
  error code:   ValidationException   (expected ValidationException — matches)
  HTTP status:  400                   (matches)
  message:      expected "Grant type 'TOKEN_EXCHANGE' is not allowed for this credential provider. Allowed: [CLIENT_CREDENTIALS]"
                actual   "Grant type not allowed: TOKEN_EXCHANGE"
  (the quoted grant and the bracketed allowed-set are the request's grantType and the provider's stored allowedGrantTypes filling AWS's fixed template; the emulator emits neither shape)

Code read: services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state.rs:745-755 — grant_type_not_allowed_message(grant_type) returns format!("Grant type not allowed: {grant_type}"), taking only the rejected grant and deliberately following this plane's local "<condition>: <value>" house style rather than AWS's sentence; services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/ops/get_o_auth_token.rs:229-236 — the handler's `if !provider.allows_grant(&input.grant_type)` branch calls that helper with input.grant_type alone, never passing the provider's allowed grant set.

## Steps to Reproduce
1. Replay check credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow from behavioral suite simparity-behavioral-aws-v1.
2. Or by hand: create a credential provider pool and, in it, an OAuth credential provider whose providerConfigurationInput.oauthConfiguration.allowedGrantTypes is exactly ["CLIENT_CREDENTIALS"] (Cognito vendor configuration, confidential app client with the client_credentials flow); wait for both to report READY.
3. Call GetOAuthToken (POST /oauth2/token) with that provider's credentialProviderArn, grantType="CLIENT_CREDENTIALS" and a scope the provider's resource server declares — it returns an accessToken, confirming the provider is usable.
4. Call GetOAuthToken again on the same provider with grantType="TOKEN_EXCHANGE" (a grant the provider does not allow) and the same scope.
5. Inspect the 400 body: the emulator returns ValidationException with message "Grant type not allowed: TOKEN_EXCHANGE" instead of AWS's "Grant type 'TOKEN_EXCHANGE' is not allowed for this credential provider. Allowed: [CLIENT_CREDENTIALS]" — the allowed-grant list the provider holds never appears.
