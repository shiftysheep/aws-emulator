Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-update-resolver-endpoint-name-pattern-mismatch
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-update-resolver-endpoint-name-pattern-mismatch
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|UpdateResolverEndpoint|4xx->4xx|$.message
Issue-Related: 20261217T122911Z-route53resolver-checks-resource-existence-and-parameter-semantics-out.md
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 41f4b68c555944b5f17811ddb091688115c9a4f1

# route53resolver UpdateResolverEndpoint skips Name pattern validation and refuses with ResourceNotFoundException instead

> _Note: this issue was identified against the code base at commit `41f4b68c555944b5f17811ddb091688115c9a4f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResolverEndpoint

## Description
Cause 1 of 1 (fixture route53resolver-update-resolver-endpoint-name-pattern-mismatch, steps task#1 and task#3): UpdateResolverEndpoint called with a Name that violates the member's modeled pattern is answered with a resource-existence refusal rather than the constraint violation, so both the error code and the message are wrong. The open issue 20261217T122911Z-route53resolver-checks-resource-existence-and-parameter-semantics-out.md covers AssociateResolverEndpointIpAddress and BatchDeleteFirewallRule precedence and does NOT carry this step's replay key; this UpdateResolverEndpoint cluster is unowned.

AWS: Smithy (route53resolver): UpdateResolverEndpoint.Name targets Name with @pattern "^(?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)$" (@length min 0 max 64); ResolverEndpointId is the required @length 1..64 ResourceId. Input-shape constraint validation runs BEFORE the resource lookup, so a Name that fails the pattern is refused with HTTP 400, __type 'ValidationException' and the standard constraint message "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)" — fixed text: "1 validation error detected: Value '", "' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts: the submitted Name value and the member's pattern as the model states it (note the recorded message carries the pattern without its ^/$ anchors). Whether the endpoint id exists is irrelevant: the refusal is the same.
Emulator: resolves ResolverEndpointId first and answers HTTP 400 with __type 'ResourceNotFoundException' and Message '[RSLVR-00501] Resolver endpoint with ID "<endpointId>" does not exist.' — the ill-formed Name is never examined, so the constraint violation is never reported.
Why: a client that submits a malformed endpoint Name gets told its endpoint is missing. Error handling keyed on __type routes a ValidationException (fix the request) and a ResourceNotFoundException (the resource is gone / re-create it) to opposite paths, so the caller retries or re-provisions instead of correcting the name; and the standard constraint message that tells the caller WHICH member and WHICH pattern failed is absent. The same wrong refusal masks the constraint even when the endpoint does exist, because the lookup is simply ordered first.
Fix: the UpdateResolverEndpoint handler's input validation — run the modeled Name @pattern (and @length) checks on the request before resolving ResolverEndpointId, and emit ValidationException with the standard "1 validation error detected: ..." message built from the submitted value and the modeled pattern. The existence check stays, but only after input validation passes.
Traces: route53resolver-update-resolver-endpoint-name-pattern-mismatch#task#1 and #task#3 (same cluster).

## Evidence
Fixture route53resolver-update-resolver-endpoint-name-pattern-mismatch, step task#1 (also task#3), operation UpdateResolverEndpoint, expected 400 / actual 400:
  $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
  $.message: expected "1 validation error detected: Value '40960' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)", got '[RSLVR-00501] Resolver endpoint with ID "rslvr-in-7c4e1a9b3d5f0e2c6" does not exist.'
  (the all-digit Name in the recording and the endpoint id in the emulator's message are per-run values filling the templates; the fixed text of each message and the modeled pattern are the requirement)
Smithy consulted: UpdateResolverEndpoint input — Name {target Name, length 0..64, pattern "^(?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)$"}, ResolverEndpointId {target ResourceId, required, length 1..64}; modeled errors include ValidationException and ResourceNotFoundException.

## Steps to Reproduce
1. route53resolver:UpdateResolverEndpoint(ResolverEndpointId=<any endpoint id>, Name='40960') — an all-digit Name, which the modeled pattern '^(?!^[0-9]+$)([a-zA-Z0-9\\-_\' \']+)$' forbids.
2. Expected: HTTP 400, __type ValidationException, message "1 validation error detected: Value '40960' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!^[0-9]+$)([a-zA-Z0-9\\-_' ']+)".
3. Actual: HTTP 400, __type ResourceNotFoundException, Message '[RSLVR-00501] Resolver endpoint with ID "<id>" does not exist.' — the Name is never validated.
4. Repeat with an endpoint id that DOES exist and the same ill-formed Name: the ValidationException must still be raised.
5. Control: a Name containing letters/digits/hyphen/underscore/space must be accepted and returned on the ResolverEndpoint.
6. Replay fixture route53resolver-update-resolver-endpoint-name-pattern-mismatch, steps task#1 and task#3.
