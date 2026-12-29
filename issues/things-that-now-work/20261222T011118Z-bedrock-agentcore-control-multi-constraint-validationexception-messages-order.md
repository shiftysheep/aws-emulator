Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge bedrock-agentcore-control-gateway-rate-limit-update-length-edges configuration-bundle-get-branch-name-length-bound
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: fdf4de3321da7d6d8c9a7b64bf09c14530ff8069

# bedrock-agentcore-control multi-constraint ValidationException messages order length before pattern, reversing AWS's violation order (4 causes)

> _Note: this issue was identified against the code base at commit `fdf4de3321da7d6d8c9a7b64bf09c14530ff8069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGatewayRateLimit

## Description
When ONE request member violates BOTH its @pattern and its @length constraint, this crate renders the two violations into the aggregated ValidationException message in the wrong order: it emits the length violation first and the pattern violation second, where AWS emits the pattern violation first. The HTTP status (400), the error type (ValidationException) and the declared count ("2 validation errors detected") are all correct — only the order of the two clauses diverges, and the message is a requirement, so a client or test that matches on the rendered text does not match. This is one shared renderer defect reached from four operations, so it is filed once with four causes; the four causes below are the four replayed entry points.

The general rule AWS follows: the message is "<N> validation errors detected: " followed by the per-violation clauses joined by "; ". Each clause is "Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" or "Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>" (the value is elided to "Value at '<memberName>'" for members AWS does not echo, e.g. a query-bound branchName). The FIXED text is "<N> validation errors detected: ", "Value", "at", "failed to satisfy constraint: Member must satisfy regular expression pattern:", "failed to satisfy constraint: Member must have length less than or equal to" and the "; " join. The VARIABLE parts are N, the offending value (from the request), the member name, the pattern source text and the length bound (all from the model). The ORDER — pattern clause before length clause for the same member — is part of the rule, not a per-run value. No recorded value below is itself a requirement.

Cause 1 of 4: DeleteGatewayRateLimit, rateLimitId (fixture bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge, step task#1).
AWS: Smithy: DeleteGatewayRateLimit.rateLimitId -> GatewayRateLimitId, @httpLabel @required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; modeled error ValidationException @httpError 400. A 65-character id violates both, and the recorded response is 400 ValidationException whose message lists the pattern clause first, then the length clause.
Emulator: same 400 and same ValidationException type, but the message lists the length clause first and the pattern clause second.
Why: a client that asserts on, logs or parses the first reported violation sees "must have length less than or equal to 64" where AWS reports the pattern violation, so AWS-derived expectations and error-message assertions fail against the emulator.
Fix: the shared request-validation message renderer for this crate (the component that collects per-member constraint violations and formats the aggregated "N validation errors detected" text) — the collection order for a single member must put the @pattern violation before the @length violation.

Cause 2 of 4: GetGatewayRateLimit, rateLimitId (fixture bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge, step task#1).
AWS: Smithy: GetGatewayRateLimit.rateLimitId -> GatewayRateLimitId, @httpLabel @required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; ValidationException @httpError 400. Recorded: 400 with the pattern clause first.
Emulator: 400 with the length clause first.
Why: same as cause 1, on the read path.
Fix: same renderer; GetGatewayRateLimit's input validation reaches it.

Cause 3 of 4: UpdateGatewayRateLimit, rateLimitId (fixture bedrock-agentcore-control-gateway-rate-limit-update-length-edges, step task#1).
AWS: Smithy: UpdateGatewayRateLimit.rateLimitId -> GatewayRateLimitId, @httpLabel @required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; ValidationException @httpError 400. Recorded: 400 with the pattern clause first.
Emulator: 400 with the length clause first.
Why: same as cause 1, on the update path.
Fix: same renderer; UpdateGatewayRateLimit's input validation reaches it.

Cause 4 of 4: GetConfigurationBundle, branchName (fixture configuration-bundle-get-branch-name-length-bound, step task#3).
AWS: Smithy: GetConfigurationBundle.branchName -> BranchName, @httpQuery("branchName"), @length min 1 max 128, @pattern ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$; ValidationException @httpError 400. Recorded: 400 whose message is "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128" — pattern clause first, and the value elided to "Value at 'branchName'".
Emulator: the same two clauses with the value correctly elided, but in the reverse order (length first, pattern second).
Why: same as cause 1; this cause also shows the defect is not specific to the rate-limit resource or to httpLabel members — it is the shared renderer, reached from a query-bound member on a different resource.
Fix: same renderer.

Related but NOT covering this: open issue 20261217T091126Z-scheduler-4-net-new-wire-causes-validation-error.md reports the same class of ordering defect for the scheduler service; it is a different service and a different crate's validator, so it does not cover these four. No open bedrock-agentcore-control issue carries the replay key of any step below.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, four clusters, all verdict=mismatch, all with empty stub_path and empty owned_by (net-new):

1) fixture bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge step task#1, DeleteGatewayRateLimit, expected_status 400 / actual_status 400, key $.message:
   expected "2 validation errors detected: Value 'r0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeq' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_\\.]{0,62}[a-zA-Z0-9]; Value '...' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to 64"
   got      the same two clauses in reverse order (length clause first, pattern clause second).

2) fixture bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge step task#1, GetGatewayRateLimit, 400 -> 400, $.message: identical expected-vs-actual ordering inversion.

3) fixture bedrock-agentcore-control-gateway-rate-limit-update-length-edges step task#1, UpdateGatewayRateLimit, 400 -> 400, $.message: identical expected-vs-actual ordering inversion.

4) fixture configuration-bundle-get-branch-name-length-bound step task#3, GetConfigurationBundle, 400 -> 400, $.message:
   expected "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128"
   got      "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128; Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}"

Status and x-amzn-errortype matched in all four; only $.message diverged. Model grounding (smithy_query on com-amazonaws-bedrockagentcorecontrol): GatewayRateLimitId @length{2,64} + @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; BranchName @length{1,128} + @pattern ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$; ValidationException @httpError 400 on all four operations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: DELETE /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId} with a 65-character rateLimitId that also breaks the pattern (e.g. a trailing-plus-length violator) — fixture bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge, step task#1. Inspect $.message clause order.
3. Cause 2: GET /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId} with the same id — fixture bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge, step task#1.
4. Cause 3: PATCH /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId} with the same id — fixture bedrock-agentcore-control-gateway-rate-limit-update-length-edges, step task#1.
5. Cause 4: GET /configuration-bundles/{bundleId}?branchName=<129-char value that also breaks ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$> — fixture configuration-bundle-get-branch-name-length-bound, step task#3.
6. In each 400 body, the pattern clause must precede the length clause; today the length clause is first. Re-replay all four fixtures/steps to confirm a fix.
