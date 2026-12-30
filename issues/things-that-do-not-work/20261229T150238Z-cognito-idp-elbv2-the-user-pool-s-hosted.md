Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target|_hosted_ui_request#73|PublishedUrlRejected|url = urllib.parse.urlsplit(ctx.endpoint_url(hostname))
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected|_hosted_ui_request#60|PublishedUrlRejected|url = urllib.parse.urlsplit(ctx.endpoint_url(hostname))
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# cognito-idp__elbv2: the user pool's hosted-UI domain is published on a host the emulator does not serve, so an ALB Cognito login session can never be driven

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
One root cause, grounded in two failing behavioral checks of this suite (both ALB-with-Cognito checks in the cognito-idp__elbv2 group). Open issues 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md describe the same published-host defect for the pool's own /oauth2 endpoints; neither carries these ALB checks, so they do not cover them — if the hosted-UI host is fixed there, re-replay the two checks named here to confirm.

Cause 1 of 1 — the hosted-UI/OAuth2 endpoint the emulator publishes for a user-pool domain is not one of the emulator's own hosts.
AWS: CreateUserPoolDomain with a prefix publishes the hosted UI and the OAuth2 endpoints on a host that actually serves them, and an Application Load Balancer configured with authenticate-cognito drives the authorization-code flow against that host: the listener redirects to /oauth2/authorize, the user signs in, /oauth2/idpResponse exchanges the code, and the target receives the ES256-signed x-amzn-oidc-data claims; a forged authorization code at /oauth2/idpResponse is rejected instead of minting a session.
Emulator: the endpoint it publishes for the pool's domain is https://<prefix>.auth.<region>.localhost:<port> — a host the emulator does not answer on. The harness refuses the published URL ("its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener"), so neither the login leg nor the forged-code rejection can be reached.
Why: any client that follows the endpoint the emulator itself published — an ALB authenticate-cognito action, a browser redirect, an OIDC library reading discovery — dials an address that does not resolve or does not answer, so the whole hosted-UI/ALB login surface is unreachable even though the underlying operations exist. The announced address must be one the emulator is reached on.
Fix: the host the user-pool-domain/hosted-UI endpoints are published as in the cognito-idp service's domain and discovery responses (and the listener that would have to serve it), so published endpoints name an address the emulator serves.
Traces: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target, cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected

## Evidence
Both checks fail before their first ALB request with simparity.published.PublishedUrlRejected: "endpoint_url was given https://sim2real-xsvc-e2a-6f72c6f7648e.auth.us-west-2.localhost:38033 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:38033/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (second check: https://sim2real-xsvc-e2b-f2122c29b73f.auth.us-west-2.localhost:44603). Expected: the hosted-UI/OAuth2 endpoint for the pool's domain is served by the emulator, so /oauth2/authorize and /oauth2/idpResponse answer and the ALB session (or the forged-code rejection) can be observed. The host and port values above are per-run; the requirement is that the published host is one the emulator answers on.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Create a user pool, an app client with the code flow, and CreateUserPoolDomain with a prefix.
3. Read the endpoint the emulator publishes for that domain (DescribeUserPoolDomain / the pool's openid-configuration) and dial it.
4. Observe the host is <prefix>.auth.<region>.localhost:<port>, which the emulator does not serve; configure an ALB listener with an authenticate-cognito action pointing at it and send a request — the login leg never completes.
