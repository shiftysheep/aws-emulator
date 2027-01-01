Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-portal-create-update-delete-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-portal-create-update-delete-lifecycle apigatewayv2-portal-multiple-isolation
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 0d64a803dac47dc20901e225693c503aac051ae0

# apigateway CreatePortal publishes a host:port portalDefaultDomainName instead of a DNS domain name

> _Note: this issue was identified against the code base at commit `0d64a803dac47dc20901e225693c503aac051ae0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePortal

## Description
ONE root cause on service `apigateway`.

Cause 1 of 1: the CreatePortal 201 response publishes the emulator's own data-listener authority as endpointConfiguration.portalDefaultDomainName (fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#1).
AWS: Smithy (com.amazonaws.apigatewayv2): CreatePortal POST /v2/portals, success code 201, output CreatePortalResponse with EndpointConfiguration (jsonName endpointConfiguration) -> EndpointConfigurationResponse. Its member PortalDefaultDomainName (jsonName portalDefaultDomainName, target __stringMin3Max256, @length 3..256) is clientOptional+@required and documented "The portal default domain name. This domain name is generated and managed by API Gateway."; the sibling PortalDomainHostedZoneId (jsonName portalDomainHostedZoneId, __stringMin1Max64, @length 1..64) is likewise clientOptional+@required and is only meaningful when the published value is a DNS host that can be aliased. A domain name has no port component. The create response publishes the generated AWS domain form whose only variable parts are the generated portal label and the region — the fixed labels and the public AWS suffix are not per-run values.
Emulator: CreatePortal answers 201 but sets `endpointConfiguration.portalDefaultDomainName` to the emulator's data-listener authority in `<host>:<port>` form (recorded `127.0.0.1:32777` / `127.0.0.1:40065`; the particular host and port are per-run values and are NOT the requirement). The value is an authority, not a domain name: it embeds a port and a bare loopback literal, so no resolver can resolve it and it is not a host the emulator announces as serving the portal. `portalDomainHostedZoneId` is emitted alongside it regardless.
Why: a client takes the domain name straight out of the create response — that is the only place it learns the portal's address before any read — and uses it as a DNS name: dialing `https://<domain>/`, building a Route 53 alias target from it together with portalDomainHostedZoneId, or registering it as a sign-in/OAuth callback host. A `host:port` string is invalid in every one of those positions: an alias target is rejected, a URL built from it loses or doubles the port, and a callback registration is refused. So the publish/disable and product-page flows that dial the portal domain cannot be exercised at all from a freshly created portal.
Fix: the portal endpoint-configuration builder used by the CreatePortal handler must publish a DNS host name for the portal — derived from the authority the emulator is actually reached on and actually served there — keeping the port out of the domain-name member, and must keep portalDomainHostedZoneId consistent with the name it publishes. It is the same builder the read/update paths use, so the create path must not assemble the value itself.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#1 (representative); the same cluster also fails at apigatewayv2-portal-multiple-isolation#task#1 and apigatewayv2-portal-multiple-isolation#task#2.

Related open issues, none of which covers this wire step: 20261228T181810Z-apigateway-portal-reads-and-updates-publish-a-host.md carries replay keys for GetPortal and UpdatePortal only (the replay reports those clusters as owned by it and this CreatePortal cluster as unowned); 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md covers the ListPortals summaries only; 20261227T062823Z-apigateway-createportal-publishes-a-portaldefaultdomainname-the-emulator-does.md is scoped to the earlier `.localhost` form of the value and carries no replay key for this step or this `<host>:<port>` form; 20261225T155220Z-apiportal-portal-reads-omit-publishstatus-and-preview-serve.md is filed on the different service token `apiportal`.

## Evidence
Wire corpus replay (trace set simparity-wire-aws-v1) against the emulator built from this checkout: 169 fixtures replayed, 1505 steps, 1482 passed, 23 mismatched, 0 errored, 0 blocked; score 98.5%; 11 divergence clusters. This cluster is reported with owned_by [] and stub_path "".

[mismatch] service=apigateway CreatePortal, status 201 -> 201
  fixture apigatewayv2-portal-create-update-delete-lifecycle, step task#1
  divergence_key: service=apigateway|CreatePortal|status=201->201|keys=$.endpointConfiguration.portalDefaultDomainName
  detail: $.endpointConfiguration.portalDefaultDomainName: value_mismatch
    expected '<shaped-not-asserted>' (a generated API Gateway portal DNS domain name)
    actual   '127.0.0.1:32777'
  affected (3): apigatewayv2-portal-create-update-delete-lifecycle#task#1, apigatewayv2-portal-multiple-isolation#task#1, apigatewayv2-portal-multiple-isolation#task#2

Expected: the 201 CreatePortal response carries endpointConfiguration.portalDefaultDomainName as a DNS host name that the emulator serves the portal on — no port component — with the generated portal label and the region as the only variable parts, and portalDomainHostedZoneId consistent with that name.
Actual: it carries the emulator's own data-listener authority in `<host>:<port>` form, which is not a domain name.
The literal host `127.0.0.1`, the ports `32777`/`40065`, the generated portal ids and display names and the lastModified timestamps in the recorded responses are per-run values and are not part of the requirement.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json), via smithy_query:
  CreatePortal — POST /v2/portals, code 201; output CreatePortalResponse.EndpointConfiguration (jsonName endpointConfiguration) -> EndpointConfigurationResponse.
  EndpointConfigurationResponse.PortalDefaultDomainName — jsonName portalDefaultDomainName, clientOptional true, required true, target __stringMin3Max256, @length 3..256, doc "The portal default domain name. This domain name is generated and managed by API Gateway."
  EndpointConfigurationResponse.PortalDomainHostedZoneId — jsonName portalDomainHostedZoneId, clientOptional true, required true, target __stringMin1Max64, @length 1..64.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator.
2. Replay the wire fixture corpus simparity-wire-aws-v1 (replay_wire_corpus), or replay fixture `apigatewayv2-portal-create-update-delete-lifecycle` alone.
3. Stop at step `task#1`: it issues CreatePortal. Read `$.endpointConfiguration.portalDefaultDomainName` from the 201 response — the emulator returns the `<host>:<port>` authority of its own data listener instead of a generated portal DNS domain name. The same divergence reproduces at `task#1` and `task#2` of `apigatewayv2-portal-multiple-isolation`.
4. Treat the returned value as a DNS name: resolve it, use it as a Route 53 alias target together with the returned `portalDomainHostedZoneId`, or build `https://<domain>/` from it. Each use fails because the value carries a port and is not a resolvable host name.
5. Re-run after the fix: the create response must publish a port-free DNS host name that the emulator actually serves the portal on, matching what the GetPortal/UpdatePortal paths publish.
