Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery
Issue-Key: amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery|run#41|AssertionError|assert oidc["AuthorizationEndpoint"] == discovery["authorization_endpoint"], (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 2dee1cd64d8c2fceca93ea1dacc0febbe6f5dd59

# amplifygen3/cognito-idp: an app's resolved OIDC endpoints and the user pool's served openid-configuration name two different hosts for the same endpoints

> _Note: this issue was identified against the code base at commit `2dee1cd64d8c2fceca93ea1dacc0febbe6f5dd59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIdentityProviderConfig

## Description
One net-new root cause, grounded in a failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: the OIDC endpoints amplifygen3 resolves from a Cognito user pool issuer are not the endpoints that pool's own discovery document publishes (1 check) ===

AWS: Smithy (amplifygen3) — PutIdentityProviderConfig{AppName @httpLabel, IdentityProviderName, IdentityProviderConfig: IdentityProviderConfigRequest, ClientToken?} -> {Status: IdentityProviderStatus}, PUT /apps/{AppName}/identity-provider-config; in its Oidc arm OidcConfig makes IssuerUrl/ClientId/ClientSecret required and AuthorizationEndpoint and TokenEndpoint OPTIONAL (@pattern ^https://.*$), and GetIdentityProviderConfig's OidcConfigOutput reports AuthorizationEndpoint and TokenEndpoint. An endpoint the request omits is therefore the PROVIDER's to state, and AWS resolves it from the OpenID Connect discovery document published under the configured IssuerUrl (RFC 8414 §3, {IssuerUrl}/.well-known/openid-configuration). The content of that document is recorded behavior only — it is not a modelled shape: for an Amazon Cognito user pool that holds a hosted (prefix) domain, authorization_endpoint and token_endpoint are published there on the pool's hosted-domain host, at /oauth2/authorize and /oauth2/token. The requirement this check states is the invariant that follows from there being ONE document: the AuthorizationEndpoint/TokenEndpoint that GetIdentityProviderConfig reports are byte-for-byte the authorization_endpoint/token_endpoint a client reads from GET {issuer}/.well-known/openid-configuration for that same pool. The host and port of either value are environment-specific and are not themselves the requirement; their EQUALITY is.

Emulator: the two disagree, because the emulator derives them from two different renderings of the same document. The HTTP-served document (crate cognito-idp, state/openid_discovery.rs, UserPool::openid_configuration -> hosted_ui_base) names the hosted endpoints on the origin the emulator is reached on, while amplifygen3's PutIdentityProviderConfig resolves them in-process from UserPool::published_openid_configuration -> published_hosted_ui_base, which names them on the pool's published hosted-domain authority. For one pool holding one prefix domain, GetIdentityProviderConfig reported an AuthorizationEndpoint on the hosted-domain host of the form https://<domain>.auth.<region>.amazoncognito.com/oauth2/authorize while the pool's served discovery document announced /oauth2/authorize on the emulator's own origin — the same split applies to TokenEndpoint. No error is raised: both calls answer HTTP 200, so the divergence is silent.

Why: a client that bootstraps an app's sign-in from the pool's discovery document (the standard OIDC path) and a client that reads the app's stored provider configuration end up driving two different authorization servers for the same provider. Only one of the two hosts can be the one that actually answers, so one of the two clients is sent to an address that serves nothing; any check that the configured provider matches the issuer's published metadata fails, and the configuration cannot be validated against discovery at all.

Fix: the endpoint resolution shared by the two readings — amplifygen3's PutIdentityProviderConfig handler (services/service-com-amazonaws-amplifygen3-omega/src/ops/put_identity_provider_config.rs via state::discovered_oidc_endpoints / state/identity_provider.rs) and the cognito-idp discovery-document builder (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state/openid_discovery.rs, openid_configuration vs published_openid_configuration): one pool must publish ONE authorization_endpoint and ONE token_endpoint, and the value a storing service records must be the value the served document announces. Related OPEN issue 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md (Causes 1 and 2) asks for the pool's hosted prefix domain to be an address the emulator serves and for the served discovery document to name that domain; resolving it that way resolves this one too, but that issue does not carry this check's key and this cross-service disagreement between the two renderings is not described there.

Traces (check ids): amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery.

## Evidence
Cause 1 (1 check) — amplifygen3__cognito-idp.oidc-provider-endpoints-resolved-from-issuer-discovery:
```
File "check_amplifygen3__cognito_idp_oidc_provider_endpoints_resolved_from_issuer_discovery.py", line 207, in run
  assert oidc["AuthorizationEndpoint"] == discovery["authorization_endpoint"], (
AssertionError: stored authorization endpoint 'https://sim2real-behav-4265741d7ee6.auth.us-west-2.amazoncognito.com/oauth2/authorize' differs from discovery 'https://127.0.0.1:41763/oauth2/authorize'
```
Expected: for a pool that holds a prefix domain, GetIdentityProviderConfig(AppName).IdentityProviderConfig.Oidc.AuthorizationEndpoint equals the authorization_endpoint of GET {issuer}/.well-known/openid-configuration for that pool, and .TokenEndpoint equals its token_endpoint — one host, the pool's hosted authorization server, with paths /oauth2/authorize and /oauth2/token.
Actual: the stored value is on the pool's published hosted-domain host (<domain>.auth.<region>.amazoncognito.com) while the served discovery document announces the same paths on the emulator's own origin. The domain label, host and port shown above are per-run values and are not the requirement; the fact that the two sources name different hosts is. Both calls answer HTTP 200 and no error code or message is produced.

## Steps to Reproduce
1. cognito-idp: CreateUserPool; CreateUserPoolDomain(UserPoolId, Domain=<prefix>); CreateUserPoolClient(GenerateSecret=true, AllowedOAuthFlows=[code], AllowedOAuthScopes=[openid,email], AllowedOAuthFlowsUserPoolClient=true, CallbackURLs=[https://example.com], SupportedIdentityProviders=[COGNITO]); poll DescribeUserPoolDomain until Status=ACTIVE.
2. Fetch GET {cognito-idp endpoint}/{poolId}/.well-known/openid-configuration and read authorization_endpoint and token_endpoint.
3. iam: CreateRole trusting amplifygen3.amazonaws.com. amplifygen3: CreateApp(AppName, DefaultEnvironmentsConfiguration with that execution role).
4. amplifygen3: PutIdentityProviderConfig(AppName, IdentityProviderName=pooled, IdentityProviderConfig={Oidc:{IssuerUrl=https://cognito-idp.<region>.amazonaws.com/<poolId>, ClientId, ClientSecret}}) — stating NEITHER AuthorizationEndpoint NOR TokenEndpoint, so both are resolved from the issuer's document.
5. amplifygen3: GetIdentityProviderConfig(AppName) and compare IdentityProviderConfig.Oidc.AuthorizationEndpoint / .TokenEndpoint with the values read in step 2.
   Expected: identical strings. Actual: the stored pair names the pool's published hosted-domain host while the document named the emulator's origin.
