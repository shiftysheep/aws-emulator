Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target|_hosted_ui_request#73|PublishedUrlRejected|url = urllib.parse.urlsplit(ctx.endpoint_url(hostname))
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected|run#53|AssertionError|assert forged["status"] == 401, (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__elbv2: the pool's hosted domain is published as an address the emulator does not serve, and /oauth2/idpresponse accepts a code the pool never issued (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Two net-new root causes behind the ALB authenticate-cognito action.

Cause 1 of 2: the hosted-UI domain the emulator announces is not an address it serves.
AWS: the pool's prefix domain resolves to a host that actually serves /oauth2/authorize, /oauth2/token and /oauth2/idpresponse, so an ALB authenticate-cognito action can complete the OIDC handshake against it.
Emulator: it publishes `https://<prefix>.auth.<region>.amazoncognito.com` as the endpoint for that pool, which is not one of the emulator's own hosts; the request is refused before it leaves (PublishedUrlRejected: "endpoint_url was given https://<prefix>.auth.<region>.amazoncognito.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts"). A customer needs the emulator's own host:port.
Why: no ALB-fronted Cognito login can be driven at all — the ES256-signed OIDC claims never reach the target.
Fix: the user-pool domain publication (the authority the emulator reports for a pool's hosted-UI/OAuth2 endpoints) must be a host it serves. The open issues 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261212T002310Z-cognito-idp-elbv2-the-alb-s-published-dnsname.md describe the same family for other call paths and do not carry this check.
Traces: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target.

Cause 2 of 2: /oauth2/idpresponse accepts a forged authorization code.
AWS: GET /oauth2/idpresponse carrying a code the user pool never issued is refused with HTTP 401; the caller is not sent back into the authorization flow.
Emulator: it answers HTTP 302 'Found' with location=`https://<prefix>.auth.<region>.amazoncognito.com/oauth2/authorize?client_id=...&redirect_uri=...&response_type=code&scope=openid%20email&state=...` and an empty body.
Why: an invalid/forged code is indistinguishable from a first visit — a client (or an ALB) that treats the 302 as a normal challenge loops instead of failing closed, and a security test for code forgery passes against the emulator.
Fix: the /oauth2/idpresponse handler's code validation (unknown code -> 401).
Traces: cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected.

## Evidence
Cause 1: simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-xsvc-e2a-<id>.auth.us-west-2.amazoncognito.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>. Cause 2: expected HTTP 401 for a code the user pool never issued; got 302 'Found' location='https://sim2real-xsvc-e2b-<id>.auth.us-west-2.amazoncognito.com/oauth2/authorize?client_id=...&response_type=code&scope=openid%20email&state=...' body=b''.

## Steps to Reproduce
1. Create a user pool with a prefix domain and an app client with the code flow. 2. Read the endpoint the emulator publishes for that domain — it is <prefix>.auth.<region>.amazoncognito.com, not a host the emulator serves. 3. GET <domain>/oauth2/idpresponse?code=<a code the pool never issued>&state=<state> and observe HTTP 302 back to /oauth2/authorize instead of HTTP 401.
