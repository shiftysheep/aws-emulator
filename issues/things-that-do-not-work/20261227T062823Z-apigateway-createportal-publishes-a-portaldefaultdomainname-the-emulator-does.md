Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-portal-with-included-portal-product
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-portal-with-included-portal-product apigatewayv2-portal-with-included-product
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa

# apigateway CreatePortal publishes a portalDefaultDomainName the emulator does not serve

> _Note: this issue was identified against the code base at commit `9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePortal

## Description
The portal endpoint-configuration builder used by CreatePortal mints a default domain under a synthetic `.localhost` label that is not an address the emulator answers on, so the address the control plane says it published for the portal is unreachable. ONE root cause, on service `apigateway`. It must be closed before this issue is submitted.

Cause 1 of 1: CreatePortal's $.endpointConfiguration.portalDefaultDomainName is not a host the emulator serves (fixture apigatewayv2-portal-with-included-portal-product, step setup#2).
AWS: Smithy (com.amazonaws.apigatewayv2): CreatePortal is POST /v2/portals -> 201, output CreatePortalResponse.EndpointConfiguration targets EndpointConfigurationResponse. Its member PortalDefaultDomainName (jsonName portalDefaultDomainName) is clientOptional+@required, target __stringMin3Max256, @length 3..256, documented "The portal default domain name. This domain name is generated and managed by API Gateway." The sibling PortalDomainHostedZoneId is likewise @required (@length 1..64), which is only meaningful if the published name is a real, dialable DNS name that the service itself serves the portal website on. The recorded response shows the generated form `<portal-label>.apigw-portal.<region>.on.aws` — a public AWS-served DNS name whose only variable parts are the generated portal label and the region; the `apigw-portal` label and the `on.aws` suffix are fixed text.
Emulator: CreatePortal answers 201 but returns `portalDefaultDomainName` of the form `p-<portalId>.apigw-portal.<region>.localhost` — replay verdict `host_not_own`: the announced host is not one of the emulator's own hosts (the emulator is reached on 127.0.0.1:<port>, a different port each run), so nothing listens on the name the response publishes. The portal id, region label and port in the recorded text are per-run values and are not part of the requirement; the requirement is that the announced host be an address the emulator actually serves.
Why: a client takes portalDefaultDomainName from CreatePortal and dials it, builds a Route 53 alias from it together with portalDomainHostedZoneId, or registers it as an OAuth/sign-in callback. Against the emulator that name resolves to nothing the emulator listens on, so every request to the portal's own domain fails even though CreatePortal reported success — the control plane claims a portal with a published address whose data plane has no reachable address at all. Publish/disable flows and any product-page flow that dials the portal domain cannot be exercised.
Fix: the portal endpoint-configuration builder in the apigateway/apigatewayv2 portal handlers (shared by CreatePortal, GetPortal and ListPortals) must derive portalDefaultDomainName from the host/authority the emulator is actually reached on (the inbound Host header or the configured external endpoint) and serve the portal on it, instead of emitting a hard-coded `.localhost` suffix under a synthetic `apigw-portal.<region>` label; portalDomainHostedZoneId, owned by the same builder, must stay consistent with whatever name is published.
Traces: apigatewayv2-portal-with-included-portal-product#setup#2 (representative); the same cluster also fails at apigatewayv2-portal-with-included-product#setup#2.

Related open issues, none of which cover this wire step: 20261226T232956Z-apigatewayv2-portals-publish-a-portaldefaultdomainname-the-emulator-does.md is a BEHAVIORAL finding on service `apigatewayv2` about GetPortal and the publish/disable data plane and carries no wire replay key for CreatePortal; 20261225T155220Z-apiportal-portal-reads-omit-publishstatus-and-preview-serve.md records a non-own default domain on service `apiportal` (a different service token); 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md is about ListPortals publishing a host:port form. The replay reports this step as unowned by any open issue.

## Evidence
Wire corpus replay (trace set simparity-wire-aws-v1) against the emulator built from this checkout: 1505 steps, 1483 passed, 22 mismatched; score 98.5%.

[mismatch] service=apigateway CreatePortal, status 201 -> 201
  fixture apigatewayv2-portal-with-included-portal-product, step setup#2
  detail: $.endpointConfiguration.portalDefaultDomainName: host_not_own
    expected 'p-{{bundling_portal_id}}.apigw-portal.us-west-2.on.aws'
    actual   'p-z1hvlts8lq.apigw-portal.us-west-2.localhost'
  affected (2): apigatewayv2-portal-with-included-portal-product#setup#2, apigatewayv2-portal-with-included-product#setup#2

Expected: the 201 CreatePortal response carries a portalDefaultDomainName whose host the emulator actually serves (fixed text `.apigw-portal.<region>.` + a public, served suffix; the portal label is generated per request).
Actual: a `.localhost` host that the emulator does not listen on; the published portal address is unreachable.
The portal label `p-z1hvlts8lq`, the `us-west-2` region label and any port are per-run values, not requirements.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json):
  CreatePortal — POST /v2/portals, code 201, errors AccessDeniedException(403), BadRequestException(400), TooManyRequestsException(429).
  CreatePortalResponse.EndpointConfiguration -> EndpointConfigurationResponse.
  EndpointConfigurationResponse.PortalDefaultDomainName — jsonName portalDefaultDomainName, clientOptional true, required true, target __stringMin3Max256, @length 3..256, doc "The portal default domain name. This domain name is generated and managed by API Gateway."
  EndpointConfigurationResponse.PortalDomainHostedZoneId — jsonName portalDomainHostedZoneId, clientOptional true, required true, @length 1..64.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator.
2. Replay the wire fixture corpus simparity-wire-aws-v1, or replay fixture `apigatewayv2-portal-with-included-portal-product` alone and stop at step `setup#2`.
3. That step issues CreatePortal (POST /v2/portals) with PortalContent, Authorization, EndpointConfiguration and IncludedPortalProductArns.
4. Read `$.endpointConfiguration.portalDefaultDomainName` from the 201 response. The emulator returns `p-<portalId>.apigw-portal.<region>.localhost`.
5. Attempt to dial `https://<that domain>/`. The host is not one of the emulator's own hosts (the emulator answers on 127.0.0.1:<port>), so no request to the published portal address is possible; AWS serves the portal on the name it published.
6. The same divergence reproduces at `apigatewayv2-portal-with-included-product#setup#2`.
