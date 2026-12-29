Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-portal-create-update-delete-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-portal-create-update-delete-lifecycle apigatewayv2-portal-multiple-isolation
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetPortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Key: apigateway|UpdatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: b64eb857f3add94da77a24e37b520b8d69cc9946

# apigateway portal reads and updates publish a host:port portalDefaultDomainName

> _Note: this issue was identified against the code base at commit `b64eb857f3add94da77a24e37b520b8d69cc9946`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPortal

## Description
The portal endpoint-configuration builder shared by the portal read and update handlers emits the emulator's own listener authority -- a `host:port` pair -- in `$.endpointConfiguration.portalDefaultDomainName`, where AWS publishes a generated DNS domain name. TWO root causes, both on service `apigateway`. BOTH must be closed before this issue is submitted.

Cause 1 of 2: GetPortal publishes a host:port authority as portalDefaultDomainName (fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#2).
AWS: Smithy (com.amazonaws.apigatewayv2): GetPortal returns 200 with EndpointConfiguration -> EndpointConfigurationResponse. Its member PortalDefaultDomainName (jsonName portalDefaultDomainName) is clientOptional+@required, target __stringMin3Max256, @length 3..256, documented "The portal default domain name. This domain name is generated and managed by API Gateway." The sibling PortalDomainHostedZoneId is likewise clientOptional+@required (__stringMin1Max64, @length 1..64), which is only meaningful when the published value is a DNS host name that can be aliased. A domain name has no port component; the recorded response carries the generated AWS form `<generated-portal-label>.apigw-portal.<region>.on.aws`, whose only variable parts are the generated portal label and the region -- the `apigw-portal` label and the public AWS suffix are fixed text.
Emulator: GetPortal answers 200 but sets `endpointConfiguration.portalDefaultDomainName` to the emulator's data-listener authority in `<host>:<port>` form (recorded as `127.0.0.1:37523`; the particular host and port are per-run values and are not the requirement). The value is an authority, not a domain name: it embeds a port and a bare loopback literal, so it is not a name any resolver can resolve and not a name the emulator announces as a served host. `portalDomainHostedZoneId` is still emitted alongside it.
Why: a client reads portalDefaultDomainName from a portal read and uses it as a DNS name -- dialing `https://<domain>/`, building a Route 53 alias target from it together with portalDomainHostedZoneId, or registering it as a sign-in/OAuth callback host. A `host:port` string is invalid in every one of those positions: an alias target is rejected, a URL built from it becomes `https://127.0.0.1:37523:443/`-style garbage or silently loses the scheme's port, and a callback registration is refused. The control plane reports a portal whose published address a client cannot consume at all, so publish/disable and product-page flows that dial the portal domain cannot be exercised.
Fix: the portal endpoint-configuration builder behind the portal read handler (the component that fills EndpointConfigurationResponse for GetPortal) must publish a DNS host name for the portal -- derived from the authority the emulator is actually reached on and actually served there -- with the port kept out of the domain-name member, and must keep portalDomainHostedZoneId consistent with whatever name it publishes.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#2 (representative); the same cluster also fails at apigatewayv2-portal-create-update-delete-lifecycle#task#5, apigatewayv2-portal-multiple-isolation#task#4 and apigatewayv2-portal-multiple-isolation#task#5.

Cause 2 of 2: UpdatePortal publishes the same host:port authority as portalDefaultDomainName (fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#4).
AWS: Smithy (com.amazonaws.apigatewayv2): UpdatePortal returns 200 with the same EndpointConfiguration -> EndpointConfigurationResponse shape; PortalDefaultDomainName is clientOptional+@required, @length 3..256, "generated and managed by API Gateway". An update to portal content does not change the generated domain, so the response re-publishes the same generated DNS name the create returned.
Emulator: UpdatePortal answers 200 but returns `endpointConfiguration.portalDefaultDomainName` as the emulator's listener authority in `<host>:<port>` form (recorded `127.0.0.1:37523`; host and port are per-run). Same defect as Cause 1, reached through the update path, so fixing only the read path leaves the value wrong on every update response.
Why: a client that re-reads the portal's published address after editing portal content (a common publish-then-verify loop) gets a port-bearing authority instead of a domain name, and the same alias/URL/callback uses fail as in Cause 1.
Fix: the UpdatePortal handler's response assembly must go through the same corrected portal endpoint-configuration builder as the read path rather than echoing the emulator's listener authority.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#4.

Related open issues, none of which cover these two wire steps: 20261227T062823Z-apigateway-createportal-publishes-a-portaldefaultdomainname-the-emulator-does.md is scoped to CreatePortal and to the earlier `.localhost` form, and carries no replay key for GetPortal or UpdatePortal; 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md covers the ListPortals summaries only (the replay reports the ListPortals clusters as owned by it and the GetPortal/UpdatePortal clusters as unowned); 20261226T232956Z-apigatewayv2-cognito-idp-a-cognito-authorized-portal-s.md and 20261225T155220Z-apiportal-portal-reads-omit-publishstatus-and-preview-serve.md are filed on the different service tokens `apigatewayv2` and `apiportal`.

## Evidence
Wire corpus replay (trace set simparity-wire-aws-v1) against the emulator built from this checkout: 169 fixtures replayed, 1505 steps, 1475 passed, 30 mismatched, 0 errored, 0 blocked; score 98.0%; 15 divergence clusters. These two clusters are the only ones the replay reports with no owning open issue and no stub.

[mismatch] service=apigateway GetPortal, status 200 -> 200
  fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#2
  divergence_key: service=apigateway|GetPortal|status=200->200|keys=$.endpointConfiguration.portalDefaultDomainName
  detail: $.endpointConfiguration.portalDefaultDomainName: value_mismatch
    expected '<shaped-not-asserted>' (a generated API Gateway portal DNS domain name)
    actual   '127.0.0.1:37523'
  affected (4): apigatewayv2-portal-create-update-delete-lifecycle#task#2, apigatewayv2-portal-create-update-delete-lifecycle#task#5, apigatewayv2-portal-multiple-isolation#task#4, apigatewayv2-portal-multiple-isolation#task#5

[mismatch] service=apigateway UpdatePortal, status 200 -> 200
  fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#4
  divergence_key: service=apigateway|UpdatePortal|status=200->200|keys=$.endpointConfiguration.portalDefaultDomainName
  detail: $.endpointConfiguration.portalDefaultDomainName: value_mismatch
    expected '<shaped-not-asserted>' (a generated API Gateway portal DNS domain name)
    actual   '127.0.0.1:37523'
  affected (1): apigatewayv2-portal-create-update-delete-lifecycle#task#4

Expected: both the 200 GetPortal and the 200 UpdatePortal responses carry endpointConfiguration.portalDefaultDomainName as a DNS host name that the emulator serves the portal on -- no port component -- with the generated portal label and the region as the only variable parts.
Actual: both carry the emulator's own data-listener authority in `<host>:<port>` form, which is not a domain name.
The literal host `127.0.0.1`, the port `37523`/`44317`, the portal ids (`z1hvlts8lq`, `rjj8vtb3km`), the display names and the lastModified timestamps in the recorded details are per-run values and are not part of the requirement.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json), via smithy_query shape=EndpointConfigurationResponse:
  EndpointConfigurationResponse.PortalDefaultDomainName — jsonName portalDefaultDomainName, clientOptional true, required true, target __stringMin3Max256, @length 3..256, doc "The portal default domain name. This domain name is generated and managed by API Gateway."
  EndpointConfigurationResponse.PortalDomainHostedZoneId — jsonName portalDomainHostedZoneId, clientOptional true, required true, target __stringMin1Max64, @length 1..64, doc "The portal domain hosted zone identifier."

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator.
2. Replay the wire fixture corpus simparity-wire-aws-v1 (replay_wire_corpus), or replay fixture `apigatewayv2-portal-create-update-delete-lifecycle` alone.
3. Cause 1 — stop at step `task#2`: that step issues GetPortal for the portal created in `task#1`. Read `$.endpointConfiguration.portalDefaultDomainName` from the 200 response: the emulator returns the `<host>:<port>` authority of its own data listener (recorded `127.0.0.1:37523`) instead of a generated portal DNS domain name. The same divergence reproduces at `task#5` of this fixture and at `task#4` and `task#5` of `apigatewayv2-portal-multiple-isolation`.
4. Cause 2 — continue to step `task#4`: that step issues UpdatePortal against the same portal. Read `$.endpointConfiguration.portalDefaultDomainName` from the 200 response: the same `<host>:<port>` authority is returned.
5. Treat either value as a DNS name — resolve it, use it as a Route 53 alias target together with the returned `portalDomainHostedZoneId`, or build `https://<domain>/` from it. Each use fails because the value carries a port and is not a resolvable host name; AWS returns a name it serves the portal on.
