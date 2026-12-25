Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__ec2.regional-api-naming-own-vpc-endpoint-rejected apigateway__ec2.vpc-endpoint-ids-on-a-regional-api-rejected-and-associated-on-a-private-one apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional
Issue-Key: apigateway__ec2.regional-api-naming-own-vpc-endpoint-rejected|_refusal#5|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {result!r}")
Issue-Key: apigateway__ec2.vpc-endpoint-ids-on-a-regional-api-rejected-and-associated-on-a-private-one|_create_refusal#1|AssertionError|raise AssertionError(f"expected CreateRestApi to be refused, but it created {made['endpointConfiguration']!r}")
Issue-Key: apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional|run#23|AssertionError|assert outside == (None, "gaierror"), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.ec2#AmazonEC2
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__ec2: 2 causes — vpcEndpointIds accepted on a REGIONAL API, and a PRIVATE API's host is served outside its VPC

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRestApi

## Description
Two distinct root causes. A fixer must close both.

Cause 1 of 2: CreateRestApi accepts vpcEndpointIds together with endpoint type REGIONAL.
AWS: endpointConfiguration.vpcEndpointIds may only be given when types is ['PRIVATE']; naming one on a REGIONAL (or EDGE) API is refused 400 BadRequestException with the message 'VPCEndpoints can only be specified with PRIVATE apis.' and no REST API is created under that name. The entire message is fixed text — it carries no value from the request.
Emulator: the call answers 201 and stores endpointConfiguration {'types': ['REGIONAL'], 'ipAddressType': 'ipv4', 'vpcEndpointIds': ['vpce-...']}, leaving an API in a combination AWS does not allow.
Why: a client gets an API whose endpoint configuration is impossible in AWS — the same template or script then fails against real AWS, and the private-DNS behaviour implied by the endpoint ids never materialises.
Fix: endpointConfiguration validation in the CreateRestApi (and UpdateRestApi) handler.
Traces: apigateway__ec2.regional-api-naming-own-vpc-endpoint-rejected, apigateway__ec2.vpc-endpoint-ids-on-a-regional-api-rejected-and-associated-on-a-private-one.

Cause 2 of 2: a PRIVATE API's execute-api host answers to a caller outside its VPC.
AWS: the execute-api name of an API whose endpoint type is PRIVATE is only resolvable through the VPC's interface endpoint — a caller outside that VPC cannot even resolve the host (the SigV4-signed GET fails with a name-resolution error and gets no HTTP answer), while the REGIONAL twin serves 200. Once the API is switched to REGIONAL the same URL serves.
Emulator: the request from outside the VPC resolves and is answered 403 {"message":"Forbidden"} — the name exists and the gateway answers it.
Why: the isolation guarantee of a private API is not reproduced: a test that proves 'this API is unreachable from outside the VPC' passes against AWS and fails here, and the 403 misleads a client into thinking the problem is authorization rather than reachability.
Fix: the emulator's DNS/front door for execute-api names of PRIVATE APIs — the name must not resolve outside the associated VPC endpoint.
Traces: apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional.

## Evidence
Cause 1: AssertionError: the request was expected to be refused, but it returned HTTPStatusCode 201 ... 'endpointConfiguration': {'types': ['REGIONAL'], 'ipAddressType': 'ipv4', 'vpcEndpointIds': ['vpce-0000000000000009d']}; expected ('BadRequestException', 'VPCEndpoints can only be specified with PRIVATE apis.'). Second check: AssertionError: expected CreateRestApi to be refused, but it created {'types': ['REGIONAL'], 'ipAddressType': 'ipv4', 'vpcEndpointIds': ['vpce-000000000000000ae']}.
Cause 2: AssertionError: outside its VPC the PRIVATE API's host should not resolve; the request got (403, '{"message":"Forbidden"}') — the check records (None, 'gaierror') for a name that does not resolve.

## Steps to Reproduce
Cause 1: create a VPC interface endpoint for the com.amazonaws.<region>.execute-api service, then CreateRestApi with endpointConfiguration={'types': ['REGIONAL'], 'vpcEndpointIds': ['<vpce-id>']}.
Cause 2: create a PRIVATE REST API bound to that endpoint with a resource policy keyed on aws:SourceVpce, deploy a stage, and send a SigV4-signed GET to its execute-api URL from outside the VPC; observe 403 rather than a name-resolution failure.
