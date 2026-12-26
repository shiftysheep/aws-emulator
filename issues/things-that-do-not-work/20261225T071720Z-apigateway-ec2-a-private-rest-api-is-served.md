Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional
Issue-Key: apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional|run#23|AssertionError|assert outside == (None, "gaierror"), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.ec2#AmazonEC2
Issue-Commit: 628d8028b152713ca64c9e362c800141ce89d744

# apigateway__ec2: a PRIVATE REST API is served to a caller outside its VPC — the execute-api address answers 403 Forbidden instead of not being reachable at all

> _Note: this issue was identified against the code base at commit `628d8028b152713ca64c9e362c800141ce89d744`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane)

## Description
Cause 1 of 1: a REST API created with endpointConfiguration {types: [PRIVATE], vpcEndpointIds: [<vpce>]} is still addressable and answered on the public execute-api address from a caller that is not in the API's VPC.

AWS: recorded behavior only (the Smithy control-plane model describes EndpointConfiguration but not data-plane reachability; see apigateway-private-api-create). A PRIVATE REST API is published only through the VPC's execute-api interface endpoint: its {api-id}.execute-api.{region}.amazonaws.com name is not answered to a caller outside that VPC, so a signed GET to the private API's stage URL gets no HTTP response at all — the recording captures it as a transport-level name-resolution failure (no status, reason class gaierror). A REGIONAL twin created in the same account at the same time does serve (200 with the MOCK body), which is how the recording distinguishes "not reachable because PRIVATE" from "not deployed yet". Once the same API is made REGIONAL and redeployed, that URL serves 200.

Emulator: the private API's stage URL is reached and answered with HTTP 403 and the body {"message":"Forbidden"} — i.e. the emulator publishes and routes the private API's execute-api address to every caller and only applies an authorization refusal to it. The REGIONAL twin serves 200 in the same run, so the 403 is the emulator's own answer for the private API, not an environment failure: the host was resolved and an HTTP response was produced.

Why: the privacy contract of a PRIVATE API is the thing under test. A client verifying that its API is not exposed outside the VPC sees an HTTP answer where AWS gives none, so an exposure regression reads as "protected by a 403"; conversely, code that distinguishes "endpoint unreachable from here" from "reachable but denied" (fallback to a VPC endpoint, retry logic, negative security tests) takes the wrong branch. The subsequent leg of the scenario — PRIVATE->REGIONAL plus redeploy then serving the same URL — can never be told apart from the before state.

Fix: the execute-api data-plane routing/endpoint-publication component for REST APIs — an API whose endpointConfiguration.types is [PRIVATE] must be served only on its associated VPC interface endpoint(s) (vpcEndpointIds) and its public execute-api address must not be announced or routed, rather than being routed and refused by the authorizer with 403 Forbidden.

Traces: apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional.

## Evidence
Check apigateway__ec2.private-api-is-not-served-outside-its-vpc-until-made-regional:
Expected (from the recording): a SigV4-signed GET to the PRIVATE API's probe-stage URL yields no HTTP answer — (status=None, transport error class 'gaierror') — while the REGIONAL twin's URL yields (200, '{"served": "mock"}').
Actual: the PRIVATE API's URL answered (403, '{"message":"Forbidden"}'); harness raised AssertionError: "outside its VPC the PRIVATE API's host should not resolve; the request got (403, '{\"message\":\"Forbidden\"}')".
The REGIONAL twin served 200 in the same loop iteration, so the emulator did resolve and answer the private API's address.

## Steps to Reproduce
1. Create a VPC, subnet, security group and an Interface VPC endpoint for the Region's com.amazonaws.<region>.execute-api service (PrivateDnsEnabled=False); wait for state available.
2. Create a REGIONAL REST API with a root GET MOCK integration returning {"served": "mock"}, deploy it to stage 'probe'.
3. Create a second REST API with endpointConfiguration={'types': ['PRIVATE'], 'vpcEndpointIds': [<vpce-id>]} and a resource policy allowing execute-api:Invoke only from aws:SourceVpce=<vpce-id>; same MOCK integration, deployed to stage 'probe'.
4. From outside the VPC, issue a SigV4-signed GET to both stage URLs.
5. The REGIONAL URL returns 200 with the body; the PRIVATE URL returns 403 {"message":"Forbidden"} instead of being unreachable (no HTTP answer).
