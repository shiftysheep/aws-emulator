Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-license-endpoint-get-and-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-license-endpoint-get-and-delete deadline-license-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetLicenseEndpoint|2xx->2xx|$.dnsName
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 27c770089797030b077d4ef32b61dbd457c80ccc

# deadline license endpoint replies advertise an amazonaws.com VPC-endpoint dnsName the emulator does not serve

> _Note: this issue was identified against the code base at commit `27c770089797030b077d4ef32b61dbd457c80ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicenseEndpoint

## Description
Cause 1 of 1: GetLicenseEndpoint returns a dnsName that points at a real AWS VPC-endpoint hostname instead of the address the emulator is actually reached on.

AWS: Smithy (com-amazonaws-deadline-deadline): GetLicenseEndpoint, GET /2023-10-12/license-endpoints/{licenseEndpointId}, success code 200, endpoint hostPrefix "management."; output member `dnsName` (target DnsName), alongside required `licenseEndpointId`/`status`/`statusMessage` and optional `vpcId`/`subnetIds`/`securityGroupIds`. `dnsName` is the resolvable address of the interface endpoint created for the license endpoint — the host a licensed renderer/worker is expected to connect to in order to reach the license service for that endpoint. The model places no pattern or length constraint on it, so the required shape is recorded behavior only: the recorded expectation for this member is `<shaped-not-asserted>` — the fixture asserts no literal string, only that the advertised host is one the serving environment itself answers on. The recorded status for both steps is 200 with no error code and no error message, so nothing about the status line or error wording is in question here; only the value of `dnsName` is.

Emulator: the reply is a 200 whose `dnsName` is `vpce-02323686235e566a2-27529dbb.vpce-svc-0b3f714ffa5b82f2e.us-west-2.vpce.amazonaws.com` — a host in the real `vpce.amazonaws.com` zone that the emulator does not own and does not serve. Replay classifies this as `host_not_own`: the emulator announced an address other than the one it is reached on. The fixed part of the template (the `vpce-<id>-<suffix>.vpce-svc-<id>.<region>.vpce.amazonaws.com` form) is what makes it unreachable; the particular ids/region in the recording are per-run values and are not themselves the requirement. The same defect is served on both the get-and-delete path and the full create/describe/delete lifecycle path, so it is the response construction, not one scenario's state.

Why: a client that does what the field exists for — resolve the returned dnsName and connect to it to consume licenses — is sent off the emulator entirely. In a sandboxed or offline environment the name does not resolve (or resolves to a real AWS VPC-endpoint service the caller has no access to), so the connection fails or egresses; against a recorded run it silently leaves the emulator. Any test that drives a licensed render workflow end-to-end through the license endpoint cannot complete, and the failure surfaces as an opaque DNS/connect error far from this operation rather than as an API-level divergence.

Fix: belongs in the deadline license-endpoint response construction — the handler/serializer for GetLicenseEndpoint (and whatever stores the license endpoint's dnsName at CreateLicenseEndpoint time, since GetLicenseEndpoint should echo stored state). It must synthesize the dnsName from the host and port the emulator is actually listening on for this service, the same way other endpoint-bearing replies derive their advertised address, rather than formatting a literal `*.vpce.amazonaws.com` name. The value must stay stable across the endpoint's lifecycle so repeated reads before deletion return the same host.

Traces: deadline-license-endpoint-get-and-delete#task#5 (GetLicenseEndpoint, 200, $.dnsName host_not_own) and deadline-license-endpoint-lifecycle#task#8 — the two members of the same cluster. No open issue covers this: the closest deadline issues (20261212T082448Z-deadline-list-replies-omit-modeled-members-and-serve.md, 20261211T143827Z-deadline-getjob-replies-omit-modeled-members-and-never.md) concern omitted members and wrong list/catalog content on other operations, not an advertised host.

## Evidence
Fixture deadline-license-endpoint-get-and-delete, step task#5, operation GetLicenseEndpoint, verdict mismatch.
Expected status 200 / actual status 200 — the status matches; the body member does not.
  $.dnsName: host_not_own
    expected: <shaped-not-asserted> (a host the serving environment answers on; no literal asserted)
    actual:   'vpce-02323686235e566a2-27529dbb.vpce-svc-0b3f714ffa5b82f2e.us-west-2.vpce.amazonaws.com'
Also affected (same cluster, same cause): deadline-license-endpoint-lifecycle#task#8.
Model cited: GetLicenseEndpoint output member dnsName -> DnsName (no pattern/length constraint); GET /2023-10-12/license-endpoints/{licenseEndpointId}; errors AccessDeniedException 403, InternalServerErrorException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400 (none applicable — the recorded reply is a success).
The advertised name is in the real vpce.amazonaws.com zone, which the emulator neither owns nor serves; the emulator's own data listener is reachable elsewhere.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture deadline-license-endpoint-get-and-delete, step task#5: create a license endpoint in a farm's VPC, then GET /2023-10-12/license-endpoints/{licenseEndpointId}.
4. Read $.dnsName from the 200 response: it is a 'vpce-<id>-<suffix>.vpce-svc-<id>.<region>.vpce.amazonaws.com' name rather than the host:port the emulator is being reached on.
5. Attempt to resolve/connect to that name — it does not lead back to the emulator.
6. The same value is served at deadline-license-endpoint-lifecycle#task#8 after a create in the full lifecycle path.
