Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.disable-portal-revokes-access-server-side apigatewayv2.e2e-portal-product-publish-flow
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.disable-portal-revokes-access-server-side|run#7|PublishedUrlRejected|url = f"{ctx.endpoint_url(domain)}/"
Issue-Key: apigatewayv2.e2e-portal-product-publish-flow|_fetch_status#15|PublishedUrlRejected|req = urllib.request.Request(f"{ctx.endpoint_url(host)}{path}", method="GET")
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: c5f69533c7dbc7e4b5b50f43524fe95770c1692a

# apigatewayv2 portals publish a PortalDefaultDomainName the emulator does not serve, so a published portal's website is unreachable

> _Note: this issue was identified against the code base at commit `c5f69533c7dbc7e4b5b50f43524fe95770c1692a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPortal

## Description
The portal endpoint-configuration builder mints a default domain in a private namespace that is not an address the emulator answers on, so no client can ever reach the portal website the control plane says it published. ONE root cause, on service apigatewayv2, reached through the portal publish lifecycle (CreatePortal -> PublishPortal -> GetPortal -> dial EndpointConfiguration.PortalDefaultDomainName -> DisablePortal). It must be closed before this issue is submitted.

Cause 1 of 1: EndpointConfiguration.PortalDefaultDomainName advertises a host that is not one of the emulator's own hosts.
AWS: Smithy (com.amazonaws.apigatewayv2): GetPortal -> GetPortalResponse.EndpointConfiguration, target EndpointConfigurationResponse; its member PortalDefaultDomainName (jsonName portalDefaultDomainName) is clientOptional+@required, target __stringMin3Max256, @length 3..256, documented "The portal default domain name. This domain name is generated and managed by API Gateway." The sibling PortalDomainHostedZoneId is likewise required, which is only meaningful if the name is a real, dialable DNS name. CreatePortal returns the same EndpointConfigurationResponse. PublishPortal is POST /v2/portals/{PortalId}/publish -> 202 and DisablePortal is DELETE /v2/portals/{PortalId}/publish -> 204; the documented contract (apigateway-portals-disable-portal) is that while PublishStatus is PUBLISHED the default domain serves the portal with HTTP 200, and after DisablePortal it stops serving 200. The name AWS generates is therefore the address on which the portal is actually served and reachable by the caller.
Emulator: GetPortal/CreatePortal return a PortalDefaultDomainName of the form `p-<portalId>.apigw-portal.<region>.localhost` (observed `p-z1hvlts8lq.apigw-portal.us-west-2.localhost`). That host is not one of the emulator's own hosts — the emulator is reached on `127.0.0.1:<port>` (a different port in each run) — so the harness rejects the announced address before any request can be made: `simparity.published.PublishedUrlRejected: endpoint_url was given https://p-<portalId>.apigw-portal.<region>.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The generated id, region label and port in that text are per-run values; the requirement is only that the announced host be an address the emulator serves. Note that the emulator does accept the control-plane calls (CreatePortal, CreatePortalProduct, CreateProductPage, PublishPortal, GetPortal reaching PublishStatus=PUBLISHED, DisablePortal), so the control plane reports a published, serving portal whose data plane has no reachable address at all.
Why: a client takes PortalDefaultDomainName and dials it (directly, or builds a Route 53 alias from it together with PortalDomainHostedZoneId, or registers it as an OAuth callback). Against the emulator that name resolves to nothing the emulator listens on, so every request to the portal's own domain fails even though PublishPortal returned 202 and GetPortal reports PUBLISHED. Any portal publish/disable workflow, any product-page publish flow, and any check that the portal stops serving after DisablePortal is impossible to exercise — the failure is silent at the control plane and only appears when the advertised address is used.
Fix: the portal endpoint-configuration builder in the apigatewayv2 portal handlers (shared by CreatePortal/GetPortal/ListPortals) must derive PortalDefaultDomainName from the host/authority the emulator is actually reached on (the inbound Host header or the configured external endpoint), and a per-resource listener must serve the portal content on it, rather than emitting a hard-coded `.localhost` suffix under a synthetic `apigw-portal.<region>` label. The same builder owns PortalDomainHostedZoneId, which must stay consistent with whatever name is published. The publish/disable state must gate whether that listener answers 200.
Related open issue, which does NOT cover this: 20261225T155220Z-apiportal-portal-reads-omit-publishstatus-and-preview-serve.md records the same non-own default domain on service `apiportal` (wire corpus, portalDefaultDomainName host_not_own) — a different service token and a different corpus; it does not carry these behavioral check keys and never exercises the published portal's data plane. 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md is about ListPortals publishing a host:port form on service `apigateway`, which is the opposite defect on a different operation and service.
Traces: apigatewayv2.disable-portal-revokes-access-server-side; apigatewayv2.e2e-portal-product-publish-flow.

## Evidence
Behavioral suite replay against the emulator built from this checkout (467/496 passed; 28 mismatched, 1 errored).

[mismatch] apigatewayv2.disable-portal-revokes-access-server-side
  The check creates a portal, calls PublishPortal, polls GetPortal until PublishStatus == "PUBLISHED", then reads
    domain = portal["EndpointConfiguration"]["PortalDefaultDomainName"]
    url = f"{ctx.endpoint_url(domain)}/"
  and fails before issuing a single data-plane request:
    File "context.py", line 740, in endpoint_route
      return self._published_target(url, "endpoint_url"), {}
    File "context.py", line 756, in _published_target
      raise PublishedUrlRejected(...)
    simparity.published.PublishedUrlRejected: endpoint_url was given https://p-z1hvlts8lq.apigw-portal.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:44217/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] apigatewayv2.e2e-portal-product-publish-flow
  Creates a PortalProduct + ProductPage, creates a portal with IncludedPortalProductArns, reads
    domain = portal["EndpointConfiguration"]["PortalDefaultDomainName"]
  (which is non-empty, so the assert on its presence passes), publishes, polls to PUBLISHED, then fails identically:
    simparity.published.PublishedUrlRejected: endpoint_url was given https://p-z1hvlts8lq.apigw-portal.us-west-2.localhost ... its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:33171/<resource path> ...

Expected: PortalDefaultDomainName is a name the emulator serves, and a GET of `https://<that name>/` returns HTTP 200 while PublishStatus is PUBLISHED and stops returning 200 after DisablePortal.
Actual: PortalDefaultDomainName is `p-<portalId>.apigw-portal.<region>.localhost`, a host the emulator does not listen on; no data-plane request is possible.
The `p-z1hvlts8lq` id, the `us-west-2` label and the ports 44217/33171 are per-run values, not part of the requirement.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json):
  EndpointConfigurationResponse.PortalDefaultDomainName — jsonName portalDefaultDomainName, clientOptional true, required true, target __stringMin3Max256, @length 3..256, doc "The portal default domain name. This domain name is generated and managed by API Gateway."
  EndpointConfigurationResponse.PortalDomainHostedZoneId — jsonName portalDomainHostedZoneId, clientOptional true, required true, @length 1..64.
  GetPortal — GET /v2/portals/{PortalId}, 200, output carries EndpointConfiguration and PublishStatus (enum).
  PublishPortal — POST /v2/portals/{PortalId}/publish, 202.
  DisablePortal — DELETE /v2/portals/{PortalId}/publish, 204.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and run the behavioral suite.
2. CreatePortal with PortalContent (DisplayName, Theme) and, for the product flow, IncludedPortalProductArns referencing a PortalProduct that has a ProductPage.
3. Read EndpointConfiguration.PortalDefaultDomainName from the CreatePortal response (and from GetPortal). Observe a value of the form `p-<portalId>.apigw-portal.<region>.localhost`.
4. PublishPortal(PortalId=...) and poll GetPortal until PublishStatus == "PUBLISHED".
5. Issue `GET https://<PortalDefaultDomainName>/`. The host is not an address the emulator listens on, so the request cannot be made at all (the harness raises PublishedUrlRejected naming the emulator's actual 127.0.0.1:<port> address). AWS serves HTTP 200 here.
6. DisablePortal(PortalId=...) and repeat the GET; AWS stops serving 200. Neither side of the publish/disable transition can be observed against the emulator.
7. Reproduces as behavioral checks apigatewayv2.disable-portal-revokes-access-server-side and apigatewayv2.e2e-portal-product-publish-flow.
