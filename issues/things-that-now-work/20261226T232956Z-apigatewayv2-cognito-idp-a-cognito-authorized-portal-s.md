Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in
Issue-Key: apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in|run#27|PublishedUrlRejected|url = ctx.endpoint_url(host)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: c5f69533c7dbc7e4b5b50f43524fe95770c1692a

# apigatewayv2__cognito-idp: a Cognito-authorized portal's PortalDefaultDomainName is not an address the emulator serves, so the anonymous sign-in redirect cannot be observed

> _Note: this issue was identified against the code base at commit `c5f69533c7dbc7e4b5b50f43524fe95770c1692a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPortal

## Description
A portal whose Authorization points at a Cognito user pool advertises a default domain the emulator does not answer on, so the anonymous-visitor redirect to the hosted sign-in UI can never be exercised. ONE root cause, grounded in the apigatewayv2__cognito-idp portal-authorization check. It must be closed before this issue is submitted.

Cause 1 of 1: EndpointConfiguration.PortalDefaultDomainName advertises a host that is not one of the emulator's own hosts, and is simultaneously registered as the Cognito client CallbackURL.
AWS: Smithy (com.amazonaws.apigatewayv2): CreatePortal/GetPortal return EndpointConfiguration of shape EndpointConfigurationResponse, whose PortalDefaultDomainName (jsonName portalDefaultDomainName) is clientOptional+@required, target __stringMin3Max256, @length 3..256, documented "The portal default domain name. This domain name is generated and managed by API Gateway."; PortalDomainHostedZoneId is required beside it. Recorded behavior: the check builds `https://<PortalDefaultDomainName>` and registers it via cognito-idp UpdateUserPoolClient as the client's CallbackURL with AllowedOAuthFlows=["code"], AllowedOAuthScopes=["openid"], then dials the portal's own domain anonymously and expects a redirect to the Cognito hosted sign-in endpoint carrying that same URL as redirect_uri. That only works if the generated name is a real, dialable address on which the portal is served.
Emulator: PortalDefaultDomainName comes back as `p-<portalId>.apigw-portal.<region>.localhost` (observed `p-z1hvlts8lq.apigw-portal.us-west-2.localhost`). The emulator is reached on `127.0.0.1:<port>` and does not listen on that name, so the announced address is refused before any request: `simparity.published.PublishedUrlRejected: endpoint_url was given https://p-<portalId>.apigw-portal.<region>.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The portal id, region label and port in that text are per-run values; the requirement is that the announced host be one the emulator serves.
Why: the portal's default domain is the only address an end user visits, and it is also the OAuth redirect_uri the portal registers with Cognito. Because the emulator announces a host it does not serve, an anonymous visitor gets no response at all instead of a 302 to the hosted UI, and the redirect_uri baked into the authorize URL points nowhere, so the authorization-code round trip cannot complete. A client validating a Cognito-protected portal sees a fully healthy control plane (CreatePortal, UpdateUserPoolClient and GetPortal all succeed) with a data plane that does not exist.
Fix: the apigatewayv2 portal endpoint-configuration builder must derive PortalDefaultDomainName from the host/authority the emulator is actually reached on and stand up a per-resource listener that serves the portal there, applying the portal's Authorization (the Cognito redirect for an unauthenticated request) on that listener; PortalDomainHostedZoneId must stay consistent with the published name.
Related open issues, which do NOT cover this: 20261225T155220Z-apiportal-portal-reads-omit-publishstatus-and-preview-serve.md records a non-own portalDefaultDomainName on service `apiportal` from the wire corpus and carries none of these behavioral check keys; 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md concerns ListPortals on service `apigateway`. The same cause on the plain apigatewayv2 portal publish/disable path is filed separately in this sweep, under service `apigatewayv2`, because a single issue carries one service token.
Traces: apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in.

## Evidence
Behavioral suite replay against the emulator built from this checkout (467/496 passed; 28 mismatched, 1 errored). Service apigatewayv2__cognito-idp: 1/2 (50%), 1 failed.

[mismatch] apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in
  The check creates a Cognito user pool + client, creates a PortalProduct, then CreatePortal with PortalContent={DisplayName, Theme} and IncludedPortalProductArns, and reads:
    host = portal["EndpointConfiguration"]["PortalDefaultDomainName"]
    portal_url = f"https://{host}"   # the https callback URL is graded in the redirect
    idp.update_user_pool_client(UserPoolId=..., ClientId=..., ClientName="portal",
        AllowedOAuthFlows=["code"], AllowedOAuthScopes=["openid"],
        AllowedOAuthFlowsUserPoolClient=True, SupportedIdentityProviders=["COGNITO"],
        CallbackURLs=[portal_url])
  It then fails resolving the portal's own address, before any anonymous request is sent:
    File "context.py", line 740, in endpoint_route
      return self._published_target(url, "endpoint_url"), {}
    File "context.py", line 756, in _published_target
      raise PublishedUrlRejected(...)
    simparity.published.PublishedUrlRejected: endpoint_url was given https://p-z1hvlts8lq.apigw-portal.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:37257/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected: PortalDefaultDomainName is a name the emulator serves; an anonymous GET of `https://<that name>` on a portal with Cognito Authorization returns a redirect to the user pool's hosted sign-in endpoint whose redirect_uri is that same portal URL.
Actual: PortalDefaultDomainName is `p-<portalId>.apigw-portal.<region>.localhost`, a host the emulator does not listen on; the anonymous request cannot be issued and no redirect is produced.
The `p-z1hvlts8lq` id, the `us-west-2` label and the port 37257 are per-run values, not part of the requirement.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json):
  EndpointConfigurationResponse.PortalDefaultDomainName — jsonName portalDefaultDomainName, clientOptional true, required true, @length 3..256, doc "The portal default domain name. This domain name is generated and managed by API Gateway."
  EndpointConfigurationResponse.PortalDomainHostedZoneId — jsonName portalDomainHostedZoneId, clientOptional true, required true, @length 1..64.
  GetPortal — GET /v2/portals/{PortalId}, 200, output carries EndpointConfiguration, Authorization and PublishStatus.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and run the behavioral suite.
2. Create a cognito-idp user pool, a domain and an app client.
3. CreatePortalProduct, then CreatePortal with PortalContent={DisplayName, Theme}, IncludedPortalProductArns=[the product ARN] and an Authorization referencing the user pool.
4. Read EndpointConfiguration.PortalDefaultDomainName. Observe `p-<portalId>.apigw-portal.<region>.localhost`.
5. UpdateUserPoolClient with CallbackURLs=[f"https://{PortalDefaultDomainName}"], AllowedOAuthFlows=["code"], AllowedOAuthScopes=["openid"], AllowedOAuthFlowsUserPoolClient=True, SupportedIdentityProviders=["COGNITO"].
6. Issue an anonymous `GET https://<PortalDefaultDomainName>`. The host is not an address the emulator listens on, so the request cannot be made (the harness raises PublishedUrlRejected naming the emulator's actual 127.0.0.1:<port> address) and the expected redirect to the Cognito hosted sign-in UI is never produced.
7. Reproduces as behavioral check apigatewayv2__cognito-idp.portal-with-cognito-authorization-redirects-an-anonymous-visitor-to-sign-in.
