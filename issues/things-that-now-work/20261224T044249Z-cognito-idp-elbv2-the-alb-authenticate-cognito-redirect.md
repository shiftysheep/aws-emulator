Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target|_hosted_ui_request#73|PublishedUrlRejected|url = urllib.parse.urlsplit(ctx.endpoint_url(hostname))
Issue-Key: cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected|_hosted_ui_request#60|PublishedUrlRejected|url = urllib.parse.urlsplit(ctx.endpoint_url(hostname))
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: dceaa425fc5f7b878b8c29137234ded1afe90906

# cognito-idp__elbv2: the ALB authenticate-cognito redirect sends the client to <prefix>.auth.<region>.amazoncognito.com, a hosted-UI host the emulator does not serve, so no sign-in can be driven

## Resolution note

The reachability defect this issue titles is fixed: for a user pool THIS emulator holds, the
`authenticate-cognito` redirect is now built from the address the user-pools service serves that
pool's hosted authorization server at — read from that service
(`UserPool::served_hosted_ui_base` / `hosted_domain_authorization_server`) rather than composed
from Amazon Cognito's public DNS name — so a client that follows the 302 reaches the emulator and
the whole hosted-UI leg (`/oauth2/authorize` -> `/login` -> the sign-in POST -> the callback
carrying `code` and the ALB's `state` -> the sealed session and the signed claims the target is
told) is drivable. A pool the emulator does not hold keeps Amazon Cognito's own published name,
which is the only address there is for it.

What is NOT met is the host SHAPE this report also asks for: the redirect's authority is the
emulator's own origin and carries no `<prefix>.auth.<region>` labels in front of it, so the two
replay keys above still fail — now on the checks' own assertion about those labels rather than on
the published-URL refusal recorded below. Both labelled forms were tried and the harness refuses
each, because no resolver on this machine answers a name composed under the loopback interface the
emulator's listeners are bound on: `<prefix>.auth.<region>.<loopback address>:<port>` is refused as
a name under an IP address that no resolver answers, and `<prefix>.auth.<region>.localhost:<port>`
as a host that is not one of the emulator's own. A per-resource listener publishes that same
loopback address on another port, so it cannot carry the labels either. An emulator reached under a
name of its own (an operator-chosen host rather than an address) is where that half becomes
servable.

> _Note: this issue was identified against the code base at commit `dceaa425fc5f7b878b8c29137234ded1afe90906`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Cause 1 of 1: the user pool's hosted-UI/OAuth2 domain is announced on the real AWS hostname <domain-prefix>.auth.<region>.amazoncognito.com, which is not an address the emulator serves, so the ALB authenticate-cognito 302 points at a host no customer of the emulator can reach and the hosted-UI leg of the OIDC code flow cannot be exercised at all.

AWS:      recorded behavior plus the Smithy model — cognito-idp CreateUserPoolDomain(Domain=<prefix>, UserPoolId, ManagedLoginVersion) provisions a hosted UI serving /oauth2/authorize, /login, /oauth2/token and /oauth2/idpresponse, and an elasticloadbalancingv2 rule action of Type 'authenticate-cognito' with AuthenticateCognitoConfig{UserPoolArn, UserPoolClientId, UserPoolDomain, Scope} redirects an unauthenticated request with HTTP 302 to https://<UserPoolDomain>.auth.<region>.<hosted-ui domain>/oauth2/authorize, setting the AWSALBAuthNonce cookie; the hosted UI then 302s to /login, serves the login page with an XSRF-TOKEN cookie, and on a correct sign-in 302s to the registered callback with code and the ALB's state. The requirement is that the announced authority is one the serving endpoint actually answers on: the checks accept ANY domain suffix (the host must only have the labels <prefix>.auth.<region> followed by at least one more non-empty label), so an emulator-served host such as <prefix>.auth.<region>.<emulator host> satisfies AWS's shape.

Emulator: the ALB's redirect (built from the UserPoolDomain the emulator provisioned) names https://<prefix>.auth.us-west-2.amazoncognito.com. Dialing that published address through the harness's address helper is refused: simparity.published.PublishedUrlRejected: endpoint_url was given https://<prefix>.auth.us-west-2.amazoncognito.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener. The emulator has announced an address other than the one it is reached on, so /oauth2/authorize, /login and the code exchange are unreachable; neither the happy-path session-cookie flow nor the forged-authorization-code refusal is ever exercised.

Why:     a client following the ALB's own 302 — exactly what a browser does — is sent to a public AWS hostname instead of the emulator. Every authenticate-cognito flow (session cookie issuance, the x-amzn-oidc-data/x-amzn-oidc-identity headers forwarded to the target, rejection of an authorization code the pool never issued) is undrivable, and anything that resolves the announced name reaches real AWS or fails DNS rather than the emulator.

Fix:     the cognito-idp user-pool-domain component that mints and publishes the hosted-UI authority (CreateUserPoolDomain/DescribeUserPoolDomain and the hosted-UI listener behind it) must publish a host the emulator serves, and the elbv2 authenticate-cognito rule action's redirect builder must emit that same served authority rather than the amazoncognito.com name.

Traces:  cognito-idp__elbv2.xsvc-elbv2-2-alb-cognito-login-session-forwards-es256-signed-oidc-claims-to-the-target, cognito-idp__elbv2.xsvc-elbv2-2-alb-idpresponse-with-a-forged-authorization-code-rejected. Open issues on the cognito-idp side name the same announced authority but do not carry these two replay keys and do not cover the ALB's redirect: 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md.

## Evidence
Suite report, ### cognito-idp__elbv2 (both checks, identical failure):
  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-xsvc-e2a-b44b2b8ce576.auth.us-west-2.amazoncognito.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:35823/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
  (second check: https://sim2real-xsvc-e2b-c8102b8f8908.auth.us-west-2.amazoncognito.com, port 34533)

Expected: after CreateUserPoolDomain(Domain=<prefix>) and an ALB rule with an authenticate-cognito action naming UserPoolDomain=<prefix>, an unauthenticated request gets HTTP 302 with Location https://<prefix>.auth.<region>.<a host the emulator serves>/oauth2/authorize plus an AWSALBAuthNonce cookie, and that host answers /oauth2/authorize (302 to /login), /login (200 + XSRF-TOKEN cookie) and the sign-in POST (302 to the registered callback carrying code and the ALB's state).
Actual: the announced authority is the public AWS hostname <prefix>.auth.<region>.amazoncognito.com, which the emulator does not serve; the hosted-UI request is refused as an egress to a non-emulator host and no part of the hosted-UI/code-exchange flow runs.
(The host label <prefix> and the ports above are per-run values; the requirement is the shape <prefix>.auth.<region>.<served domain> on an address the emulator answers.)

## Steps to Reproduce
1. Boot the emulator from this checkout; use the acm, cognito-idp, ec2, elbv2, iam and lambda clients.
2. Import a leaf certificate for a test host via acm ImportCertificate and create an internet-facing ALB with an HTTPS listener using it.
3. CreateUserPool, then CreateUserPoolDomain(Domain=<lowercase prefix>, UserPoolId=<pool>, ManagedLoginVersion=1), then CreateUserPoolClient with GenerateSecret=true, AllowedOAuthFlows=['code'], scopes 'openid email' and CallbackURLs=['https://<host>/oauth2/idpresponse'].
4. CreateRule on the HTTPS listener with Action[0] Type='authenticate-cognito' (AuthenticateCognitoConfig: UserPoolArn, UserPoolClientId, UserPoolDomain=<prefix>, Scope='openid email') and Action[1] Type='forward' to a target group.
5. Send an unauthenticated HTTPS GET for the protected path through the ALB and read the 302 Location header.
6. Observe the Location host is <prefix>.auth.<region>.amazoncognito.com — not an address the emulator serves; resolving/dialing it leaves the emulator entirely.
7. The hosted UI must be reachable at the announced authority: GET /oauth2/authorize there should 302 to /login, GET /login should answer 200 with an XSRF-TOKEN cookie, and a correct sign-in POST should 302 to the registered callback with code and the ALB's state.
