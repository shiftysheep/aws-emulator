Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin
Issue-Key: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin|run#46|AssertionError|assert labels[0].startswith("d-") and labels[1:3] == ["execute-api", ctx.region], (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 64a3ff4fd6f675d7b140bc9ea25eb656d2c7a48d

# apigatewayv2__cloudfront: CreateDomainName/GetDomainName publish ApiGatewayDomainName as the listener's <ip>:<port> authority instead of a d-<id>.execute-api.<region>.amazonaws.com regional target name, so a CloudFront origin cannot be named by it

> _Note: this issue was identified against the code base at commit `64a3ff4fd6f675d7b140bc9ea25eb656d2c7a48d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
One net-new root cause, grounded in the single failing behavioral check of this replay that the report did not mark ALREADY FILED or OWNED.

Related OPEN issues that do NOT carry this check's replay key and therefore do not cover it (named here so a fixer can join the work): 20261115T205932Z-apigatewayv2-a-custom-domain-s-apigatewaydomainname-is-announced.md (same member, but keyed on apigatewayv2.e2e-custom-domain-mapping-invoke-flow and on the Route 53 A-record resolution leg), 20261208T202905Z-acm-apigateway-apigatewayv2-cloudformati-...-getdomainname-publishes-apigatewaydomainname-as.md and 20261222T112512Z-apigatewayv2-a-cfn-deployed-apimapping-cannot-be-exercised.md (both recorded the value as a 'd-<id>.execute-api.<region>.localhost' name, i.e. a port-free name that is merely unserved — the value observed here is a different one again: a bare host:port authority), and 20261214T185508Z-...-a-regional-4d4091.md (the apigateway v1 regionalDomainName twin). None of them holds this check id.

Cause 1 of 1: a REGIONAL custom domain's regional target name is published as a transport authority, not as a DNS hostname.
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2): CreateDomainName (POST /v2/domainnames, 201) and GetDomainName (GET /v2/domainnames/{domainName}, 200) both return DomainNameConfigurations -> list of DomainNameConfiguration; its member ApiGatewayDomainName is documented '<p>A domain name for the API.</p>' and its sibling HostedZoneId is the alias zone for exactly that name. ApiGatewayDomainName is the value a caller places in its own DNS (a CNAME, or a Route 53 A/ALIAS record with AliasTarget.DNSName = that host and AliasTarget.HostedZoneId = the reported HostedZoneId), so it is a DNS HOSTNAME: a resolvable name with no port — a DNS record cannot carry a port at all. For an EndpointType=REGIONAL domain AWS's form is 'd-<generated id>.execute-api.<region>.amazonaws.com': first label starts with 'd-', second label 'execute-api', third label the region, then the partition's DNS suffix. The <generated id> and the region are values of the request/account, not fixed text; 'd-', 'execute-api' and the suffix are the fixed template. That host is served by API Gateway with the DEFAULT execute-api certificate (which matches the name), so TLS to it succeeds and the unmapped Host is then refused by API Gateway with HTTP 404 and body {"message":"Not Found"} and Content-Type application/json — which is the second half of what this check grades.
Emulator: CreateDomainName(DomainName=<custom name>, DomainNameConfigurations=[{CertificateArn, EndpointType='REGIONAL', SecurityPolicy='TLS_1_2'}]) succeeds and GetDomainName reaches DomainNameStatus=AVAILABLE, but DomainNameConfigurations[0].ApiGatewayDomainName comes back as the emulator listener's authority — a loopback address with the listener port appended (observed '127.0.0.1:42749'; the address and port are per-run values, the DEFECT is the <host>:<port> form). It has no 'd-' label, no 'execute-api' label, no region label, and it carries a port, so it is not a name that can be put into a DNS record nor used as a CloudFront origin DomainName. The check fails at the shape assertion 'AssertionError: ApiGatewayDomainName has an unexpected shape: '127.0.0.1:42749''.
Why: ApiGatewayDomainName is the entire externally-visible contract of a custom domain — it is the only thing a customer can point DNS at, and the only thing another service can be configured with. A client that follows AWS exactly (Route 53 A/ALIAS -> ApiGatewayDomainName, then CloudFront CreateDistribution with that regional target name as an origin) cannot complete either step: an authority with a port is rejected by DNS and by CloudFront's origin DomainName validation. Everything downstream is consequently ungradable here — the ALIAS record for the custom domain, the custom-domain-origin distribution serving 'served /probe' and answering 403 'denied' without the probe token, and the regional-target-name-origin distribution receiving API Gateway's 404 {"message":"Not Found"} with Content-Type application/json for the unmapped Host. The emulator also announces an address other than the one a customer would be told to use, so the failure presents as client misconfiguration rather than an emulator gap.
Fix: the apigatewayv2 DomainName state/serializer that derives DomainNameConfigurations[].ApiGatewayDomainName on CreateDomainName and GetDomainName — it must mint a port-free, AWS-shaped regional target hostname ('d-<id>.execute-api.<region>.<dns-suffix>'), stable between the create response and every subsequent read (the check also asserts the two are equal), consistent with the reported HostedZoneId, and actually served by the emulator's execute-api front door so that a Host not covered by any ApiMapping is answered 404 {"message":"Not Found"} with Content-Type application/json rather than being unreachable.
Traces: apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin — the ACM DNS-validated certificate, CreateApi, CreateDomainName, CreateApiMapping and the AVAILABLE poll all succeed; the check dies on the regional-target-name shape assertion (check source line 279 / 2773 of the replay report) before any distribution is created, so the two CloudFront origin legs were never exercised.

## Evidence
Check apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin [mismatch]:

  File "check_apigatewayv2__cloudfront_api_regional_target_name_origin_rejected_with_not_found_beside_custom_domain_origin.py", line 279, in run
    assert labels[0].startswith("d-") and labels[1:3] == ["execute-api", ctx.region], (
  AssertionError: ApiGatewayDomainName has an unexpected shape: '127.0.0.1:42749'

The asserted value is GetDomainName(DomainName=<custom domain>)['DomainNameConfigurations'][0]['ApiGatewayDomainName'], read after the configuration reached DomainNameStatus='AVAILABLE', and separately asserted equal to the same member of the CreateDomainName response.

Expected: a port-free DNS hostname whose labels are ['d-<id>', 'execute-api', '<region>', ...] — AWS's REGIONAL form 'd-<id>.execute-api.<region>.amazonaws.com'. 'd-', 'execute-api' and the DNS suffix are fixed text; the id and the region come from the account/request. That name must be resolvable and served, and an unmapped Host on it must be answered HTTP 404 with body {"message":"Not Found"} and Content-Type application/json.
Actual: '127.0.0.1:42749' — the emulator listener's <address>:<port> authority. No 'd-' label, no 'execute-api' label, no region label, and a port, which no DNS record and no CloudFront origin DomainName can carry. (The specific address and port are per-run values; the <host>:<port> form is the divergence.)

## Steps to Reproduce
1. Boot the emulator from this checkout and point an SDK at it (region/account per the environment).
2. acm RequestCertificate(DomainName='<name>.<baseline zone>', ValidationMethod='DNS'), publish the DomainValidationOptions[0].ResourceRecord into the baseline Route 53 zone and wait for Status='ISSUED'.
3. apigatewayv2 CreateApi(Name=..., ProtocolType='HTTP', Target=<lambda arn>) to get an ApiId.
4. apigatewayv2 CreateDomainName(DomainName='<name>.<baseline zone>', DomainNameConfigurations=[{'CertificateArn': <arn>, 'EndpointType': 'REGIONAL', 'SecurityPolicy': 'TLS_1_2'}]).
5. apigatewayv2 CreateApiMapping(DomainName=<that name>, ApiId=<api id>, Stage='$default').
6. Poll GetDomainName(DomainName=<that name>) until DomainNameConfigurations[0].DomainNameStatus == 'AVAILABLE', then read DomainNameConfigurations[0].ApiGatewayDomainName.
7. Assert it equals the same member of the CreateDomainName response, contains no ':' and no port, and splits into labels whose [0] starts with 'd-' and whose [1:3] == ['execute-api', <region>]. Observed: '127.0.0.1:<listener port>'.
8. Then (currently unreachable) create a CloudFront distribution whose origin DomainName is that regional target name, wait for Status='Deployed', and GET /probe through it over HTTPS -> expect 404 with body {"message":"Not Found"} and Content-Type application/json, while a sibling distribution whose origin is the custom domain itself serves 'served /probe' (200) with the probe token and 403 'denied' without it.
9. Replay apigatewayv2__cloudfront.api-regional-target-name-origin-rejected-with-not-found-beside-custom-domain-origin to confirm.
