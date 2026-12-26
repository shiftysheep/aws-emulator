Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-domain-routing-rule-bogus-child-and-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-domain-routing-rule-bogus-child-and-bounds
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|GetDomainName|2xx->2xx|$.domainNameConfigurations[*].apiGatewayDomainName
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 0926bf5b740110956e24f10847a9522582bdaff1

# apigatewayv2 GetDomainName publishes an unroutable .localhost apiGatewayDomainName

> _Note: this issue was identified against the code base at commit `0926bf5b740110956e24f10847a9522582bdaff1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
One cause: the apigatewayv2 custom-domain read path publishes a service-generated endpoint host name that is not a resolvable DNS name for the endpoint actually serving the API.

Cause 1 of 1 - GetDomainName (GET /v2/domainnames/{DomainName}, 200).
AWS: domainNameConfigurations[].apiGatewayDomainName is the service-generated, resolvable DNS hostname that fronts the custom domain - for a REGIONAL endpoint of the form d-<generated-id>.execute-api.<region>.amazonaws.com, for EDGE a CloudFront distribution name. Smithy (com.amazonaws.apigatewayv2#DomainNameConfiguration): member ApiGatewayDomainName (jsonName apiGatewayDomainName, target __string) 'A domain name for the API', paired with HostedZoneId 'The Amazon Route 53 Hosted Zone ID of the endpoint' - i.e. the value's contract is that it is a DNS name usable as a Route 53 alias / CNAME target and as the TLS SNI host for the domain. The generated d-<id> label and the region are variable; the '.execute-api.<region>.amazonaws.com' suffix form, and the fact that the name resolves to the endpoint that actually serves the API, are the requirement - never a single run's literal id.
Emulator: status 200 matches, but the field comes back as 'd-<id>.execute-api.<region>.localhost' (replay verdict host_not_own) - an authority the emulator does not answer on and that resolves nowhere near the address the response was served from.
Why: a client (or Route 53 / CloudFormation / CDK) takes apiGatewayDomainName verbatim as an alias target or connects to it directly. A '.localhost' name is not served, so the custom domain and every API mapping built on it fail to connect, and the failure is silent until connect time.
Fix: the apigatewayv2 domain-name read handler / its serializer-or-state address-publication path, i.e. whatever composes the published endpoint authority for a stored domain name, so the published value is a DNS host the emulator actually serves.
Traces: apigatewayv2-domain-routing-rule-bogus-child-and-bounds#task#3.

Related open issue that does NOT carry this fixture step's replay key (so it does not cover this cause): 20261209T020246Z-apigateway-custom-domain-and-portal-responses-publish-unroutable.md covers the same fault under the 'apigateway' service token and the fixture apigatewayv2-domain-name-create-server-defaults steps task#2/task#3; this divergence is reported under the 'apigatewayv2' service token on a different fixture and step, and the replay report left its owned_by empty.

## Evidence
Replay of fixture apigatewayv2-domain-routing-rule-bogus-child-and-bounds, step task#3, operation GetDomainName (service apigatewayv2): expected status 200, actual status 200 - the status matches. Field $.domainNameConfigurations[0].apiGatewayDomainName: verdict host_not_own; expected a shaped service-generated DNS host of the d-<id>.execute-api.<region>.amazonaws.com form that resolves to the serving endpoint, got 'd-22ftwv00cl.execute-api.us-west-2.localhost'. The 'd-22ftwv00cl' label and the region in the recorded value are per-run/per-environment and are NOT the requirement; the defect is the '.localhost' suffix form and the fact that the published host is not one the emulator serves. No other field or header diverged on this step.

## Steps to Reproduce
1. Replay fixture apigatewayv2-domain-routing-rule-bogus-child-and-bounds against the emulator.
2. At step task#3 (GetDomainName on the domain name created earlier in the fixture), inspect domainNameConfigurations[0].apiGatewayDomainName in the 200 response.
3. Observe it ends in '.localhost' and names a host the emulator does not serve; it must instead be a resolvable d-<id>.execute-api.<region>.amazonaws.com-form DNS name that resolves to the endpoint serving the API.
4. Cross-check the create path in apigatewayv2-domain-name-create-server-defaults#task#2/#task#3 for the same published value.
