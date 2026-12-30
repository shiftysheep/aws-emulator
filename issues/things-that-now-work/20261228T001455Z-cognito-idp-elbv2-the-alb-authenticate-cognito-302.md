Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected
Issue-Key: cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui|run#56|AssertionError|assert domain_prefix in parsed.netloc, (
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target|run#66|AssertionError|assert (authorize.scheme, authorize.path) == ("https", "/oauth2/authorize") and (
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected|_begin#50|AssertionError|assert (authorize.scheme, authorize.path) == ("https", "/oauth2/authorize") and (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: a9c2f4f95c437fd63e428e52e52e346d7e7660c7

# cognito-idp__elbv2: the ALB authenticate-cognito 302 sends the client to the emulator's bare <ip>:<port> authority, which carries none of the hosted-UI's <prefix>.auth.<region> labels

## Resolution note

The host SHAPE this report is about is fixed: the address this emulator publishes for a user
pool's hosted authorization server now carries the DOMAIN's own leading labels — the
`<prefix>.auth.<region>` labels Amazon Cognito's own form writes, or a custom domain's
fully-qualified name — written in front of the zone this emulator is reached in and on the port
it is served at, and this emulator ANSWERS that pool's managed-login and OAuth2 paths on it
(`/oauth2/authorize` -> `/login` -> the sign-in POST). The `authenticate-cognito` redirect
builder needed no change: it already reads the address from the service that owns the pool.
The replay check this report names first,
`alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui`, passes.

The other two checks get past that assertion and stop at the step behind it: the replay
harness's own address helper refuses the labelled host — "endpoint_url was given
https://<prefix>.auth.<region>.<served zone>:<port> ... its host is not one of the emulator's
own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>" — which
admits only the emulator's bare `host:port`, whatever the port. Those two checks therefore ask
for a host carrying labels AND a host with none of them, and the resolution note of
20261224T044249Z records the same refusal for both labelled forms that were tried there. What
would serve both halves is an emulator reached under a name of its own that the harness counts
among its hosts.

> _Note: this issue was identified against the code base at commit `a9c2f4f95c437fd63e428e52e52e346d7e7660c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Cause 1 of 1: the Location an elasticloadbalancingv2 `authenticate-cognito` rule action redirects an unauthenticated request to names the pool's hosted authorization server on an authority that has no hosted-UI labels at all — it is the emulator's bare serving authority — so the redirect does not identify the user-pool domain the action names.

AWS:      recorded behavior plus the Smithy model — cognito-idp CreateUserPoolDomain(Domain=<prefix>, UserPoolId, ManagedLoginVersion) provisions the pool's hosted UI, and an elbv2 rule Action of Type 'authenticate-cognito' with AuthenticateCognitoConfig{UserPoolArn, UserPoolClientId, UserPoolDomain=<prefix>, Scope, OnUnauthenticatedRequest} answers an unauthenticated request with HTTP 302 whose Location is https://<prefix>.auth.<region>.<hosted-ui domain>/oauth2/authorize?client_id=...&redirect_uri=...&response_type=code&scope=...&state=..., plus the AWSALBAuthNonce cookie. The requirement these checks assert is the authority's SHAPE, not one environment's host: they accept ANY trailing domain (`_hosted_ui_host` requires only that the first three labels are exactly [<prefix>, 'auth', <region>] followed by at least one further non-empty label), so a host the emulator itself serves, e.g. <prefix>.auth.<region>.<emulator's own host>, satisfies it. The query string, the nonce cookie, the /login leg and the callback carrying `code` + the ALB's `state` already match and are not at issue.

Emulator: the 302 Location is https://127.0.0.1:<port>/oauth2/authorize?... — the emulator's own listener authority with no <prefix>.auth.<region> labels in front of it, so the redirect names nothing about which pool domain is being used. All three checks stop at that assertion; the two xsvc checks never get to the session-cookie/forged-code legs that follow it. Resolved issue 20261224T044249Z-cognito-idp-elbv2-the-alb-authenticate-cognito-redirect.md fixed the REACHABILITY half of this (the redirect used to name <prefix>.auth.<region>.amazoncognito.com, which the emulator does not serve) and its own resolution note records that the host-shape half was left unmet and that these two replay keys still fail; a resolved issue does not cover a live failure, and the third check here (alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui) is not in it at all. Related open issues name the same announced authority on the cognito-idp side but carry none of these replay keys: 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md.

Why:      a browser — and any client that follows the ALB's own 302 — is sent to an authority that does not identify the user pool domain, so nothing downstream can tell which pool's hosted UI it landed on, and code written against AWS that derives the issuer, the cookie domain or the logout/authorize URLs from the redirect host (or asserts the host belongs to the configured UserPoolDomain) gets a host with no relation to the AuthenticateCognitoConfig.UserPoolDomain it configured. A host-based reverse proxy or a test fixture pinned to the hosted-UI host cannot be exercised at all.

Fix:      the component that publishes the pool's hosted authorization-server address (the cognito-idp user-pool-domain/hosted-UI publisher that CreateUserPoolDomain and DescribeUserPoolDomain render, and the listener serving it) must announce an authority whose leading labels are <prefix>.auth.<region> under a host the emulator serves and answers /oauth2/authorize, /login and /oauth2/idpresponse on; the elbv2 authenticate-cognito redirect builder must emit that same served authority. Since the resolution note of the resolved issue reports that labels composed under the loopback address are not resolvable on this machine, the serving side has to offer a name of its own that the harness accepts as one of the emulator's hosts — the fix belongs to that published-address/listener component, not to the redirect builder alone.

Traces:   cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui, cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target, cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against this checkout: service cognito-idp__elbv2 0/3 (0%), all three failing on the redirect authority. No check in this group is marked ALREADY FILED or OWNED.

```
check_..._alb_authenticate_cognito_redirects_an_unauthenticated_request_to_the_hosted_ui.py, line 225, in run
    assert domain_prefix in parsed.netloc, (
AssertionError: the redirect host must be the hosted UI of the domain created here (sim2real-xsvc-cipalb-<id>), got '127.0.0.1:<port>' from 'https://127.0.0.1:<port>/oauth2/authorize?client_id=...&redirect_uri=...%2Foauth2%2Fidpresponse&response_type=code&scope=openid%20email&state=...'

check_..._xsvc_elbv2_2_alb_cognito_login_session_forwards_es256_signed_oidc_claims_to_the_target.py, line 214, in run
    assert (authorize.scheme, authorize.path) == ("https", "/oauth2/authorize") and (_hosted_ui_host(authorize.netloc, domain_prefix, ctx.region))
AssertionError: the redirect must target https://sim2real-xsvc-e2a-<id>.auth.us-west-2.<domain>/oauth2/authorize, got 'https://127.0.0.1:<port>/oauth2/authorize?...'

check_..._xsvc_elbv2_2_alb_idpresponse_with_a_forged_authorization_code_rejected.py, line 168, in _begin
    assert (authorize.scheme, authorize.path) == ("https", "/oauth2/authorize") and (...)
AssertionError: the redirect must target https://sim2real-xsvc-e2b-<id>.auth.us-west-2.<domain>/oauth2/authorize, got 'https://127.0.0.1:<port>/oauth2/authorize?...'
```

The shape the checks accept (`_hosted_ui_host`): netloc.split('.')[:3] == [<domain prefix created by CreateUserPoolDomain>, 'auth', <region>] with at least one further non-empty label — any trailing domain passes.
Expected: 302 with Location https://<prefix>.auth.<region>.<served domain>/oauth2/authorize?client_id=..&redirect_uri=..&response_type=code&scope=..&state=.. and the AWSALBAuthNonce cookie.
Actual:   302 with Location https://127.0.0.1:<port>/oauth2/authorize?... — scheme, path, query and cookie all match; the authority carries none of the three leading labels.
The concrete prefixes, ports and generated client ids above are per-run values; the requirement is the label shape on an address the emulator answers.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the acm, cognito-idp, ec2, elbv2 and iam clients.
2. Import a leaf certificate via acm ImportCertificate and create an internet-facing ALB with an HTTPS listener using it, plus a target group.
3. CreateUserPool, then CreateUserPoolDomain(Domain=<lowercase prefix>, UserPoolId=<pool>, ManagedLoginVersion=1), then CreateUserPoolClient with AllowedOAuthFlows=['code'], scopes 'openid email' and CallbackURLs=['https://<alb host>/oauth2/idpresponse'].
4. CreateRule on the HTTPS listener with Action[0] Type='authenticate-cognito' (AuthenticateCognitoConfig: UserPoolArn, UserPoolClientId, UserPoolDomain=<prefix>, Scope='openid email', OnUnauthenticatedRequest='authenticate') and Action[1] Type='forward' to the target group.
5. Send an unauthenticated HTTPS GET for the protected path through the ALB and read the 302 Location header.
   Expect: host labels [<prefix>, 'auth', <region>, ...] — e.g. https://<prefix>.auth.<region>.<a host the emulator serves>/oauth2/authorize.
   Observe: https://127.0.0.1:<port>/oauth2/authorize — the bare listener authority.
6. Follow the redirect: the announced authority must answer /oauth2/authorize (302 to /login), /login (200 + XSRF-TOKEN cookie) and the sign-in POST (302 to the registered callback with code and the ALB's state), so the two xsvc checks can go on to the sealed session cookie, the x-amzn-oidc-data/x-amzn-oidc-identity headers and the forged-code refusal.
7. Re-replay the three check ids in trace_ids to confirm the fix.
